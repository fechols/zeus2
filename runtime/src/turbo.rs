//! Turbo point-to-point mailboxes. Exactly one guest thread per rank can
//! call these imports. Worklet helpers cannot issue messages.
//! A directed pair publishes one pending request with a single CAS. The
//! second endpoint claims it and copies directly, with no broker or lock.
//! Backlogs and buffered copies use the same pair's short FIFO lock.
use std::{
    collections::VecDeque,
    sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering::*},
    },
    time::Duration,
};
use zap::SharedMemory;

trait Words {
    fn u32_at(&self, at: u64) -> Option<u32>;
    fn put_u32(&self, at: u64, value: u32) -> bool;
}
impl Words for SharedMemory {
    fn u32_at(&self, at: u64) -> Option<u32> {
        let mut word = [0; 4];
        self.read(at, &mut word).ok().map(|()| u32::from_le_bytes(word))
    }
    fn put_u32(&self, at: u64, value: u32) -> bool {
        self.write(at, &value.to_le_bytes()).is_ok()
    }
}

const TRY_SEND: u32 = 1;
const TRY_RECV: u32 = 2;
const PROBE: u32 = 3;
const ISEND: u32 = 4;
const IRECV: u32 = 5;
const TEST: u32 = 6;
const WAIT: u32 = 7;
const SELECT: u32 = 8;
const BARRIER: u32 = 9;
const SEND: u32 = 10;
const CANCEL: u32 = 11;
const POST_SEND_WAIT: u32 = 12;
const AGAIN: i32 = -1;
const INVALID: i32 = -2;
const SIZE: i32 = -3;
const CLOSED: i32 = -4;
const LIMIT: i32 = -5;
const FAULT: i32 = -6;
const MAX_SMALL: u32 = 4096;
const SLOTS: usize = 256;

#[derive(Clone, Copy)]
struct Buffer {
    addr: u32,
    size: u32,
}
impl Buffer {
    fn valid(self, mem: &SharedMemory) -> bool {
        self.addr as u64 + self.size as u64 <= mem.len() as u64
    }
}

// Only the owner allocates or frees a ticket. The lane publishes its
// fields. The matching peer publishes data and actual length via result.
// Atomic fields allow speculative reads before a claim races cancellation.
const PENDING: i32 = 1;
#[derive(Default)]
struct Request {
    ticket: AtomicI32,
    sending: AtomicBool,
    peer: AtomicUsize,
    port: AtomicU32,
    addr: AtomicU32,
    size: AtomicU32,
    result: AtomicI32,
}
impl Request {
    fn buffer(&self) -> Buffer {
        Buffer {
            addr: self.addr.load(Relaxed),
            size: self.size.load(Relaxed),
        }
    }
    fn finish(&self, result: i32, size: u32) {
        self.size.store(size, Relaxed);
        self.result.store(result, Release);
    }
    fn release(&self) {
        self.ticket.store(0, Relaxed);
    }
}

// Positive is a send ticket, negative is a receive ticket. Zero means
// empty. While SLOW is installed, the mutex owns the whole FIFO.
const SLOW: i32 = i32::MIN;
// Reserved above the largest ticket. A small control packet fits in
// the lane itself, including when the receiver has not posted yet.
const INLINE: i32 = i32::MAX;
const INLINE_BYTES: usize = 32;
#[derive(Default)]
struct Packet {
    port: AtomicU32,
    size: AtomicU32,
    words: [AtomicU64; INLINE_BYTES / 8],
}
impl Packet {
    fn put(&self, port: u32, size: u32, bytes: [u8; INLINE_BYTES]) {
        self.port.store(port, Relaxed);
        self.size.store(size, Relaxed);
        for (word, b) in self
            .words
            .iter()
            .zip(bytes.chunks_exact(8))
            .take((size as usize).div_ceil(8))
        {
            word.store(u64::from_le_bytes(b.try_into().unwrap()), Relaxed);
        }
    }
    fn snapshot(&self, size: u32) -> [u8; INLINE_BYTES] {
        let mut bytes = [0; INLINE_BYTES];
        for (word, b) in self
            .words
            .iter()
            .zip(bytes.chunks_exact_mut(8))
            .take((size as usize).div_ceil(8))
        {
            b.copy_from_slice(&word.load(Relaxed).to_le_bytes());
        }
        bytes
    }
}
enum Item {
    Posted(i32),
    Copy { port: u32, bytes: Box<[u8]> },
}
#[derive(Default)]
#[repr(align(64))]
struct Lane {
    head: AtomicI32,
    packet: Packet,
    queue: Mutex<VecDeque<Item>>,
}
impl Lane {
    fn locked<T>(&self, src: &Rank, dst: &Rank, f: impl FnOnce(&mut VecDeque<Item>) -> T) -> T {
        let mut q = self.queue.lock().unwrap();
        match self.head.swap(SLOW, AcqRel) {
            0 | SLOW => {}
            INLINE => {
                let size = self.packet.size.load(Relaxed);
                q.push_back(Item::Copy {
                    port: self.packet.port.load(Relaxed),
                    bytes: self.packet.snapshot(size)[..size as usize].into(),
                });
            }
            key => q.push_back(Item::Posted(key)),
        }
        let result = f(&mut q);
        // Retirement leaves SLOW installed to exclude a late publication.
        if !src.closed.load(Acquire) && !dst.closed.load(Acquire) {
            if q.is_empty() {
                self.head.store(0, Release);
            } else if q.len() == 1
                && let Some(Item::Posted(key)) = q.front()
            {
                self.head.store(*key, Release);
                q.pop_front();
            }
        }
        result
    }
}

// Registering a sleeper and checking the epoch must be ordered against
// incrementing the epoch and checking sleepers. No syscall or mutex for
// a notification without sleepers. Several producers may await space.
#[derive(Default)]
#[repr(align(64))]
struct Signal {
    epoch: AtomicUsize,
    sleepers: AtomicUsize,
    sleeping: Mutex<()>,
    wake: Condvar,
}
impl Signal {
    fn notify(&self) {
        self.epoch.fetch_add(1, SeqCst);
        if self.sleepers.load(SeqCst) != 0 {
            let _guard = self.sleeping.lock().unwrap();
            self.wake.notify_all();
        }
    }
    fn park(&self, before: usize) {
        for _ in 0..64 {
            if self.epoch.load(Acquire) != before {
                return;
            }
            std::hint::spin_loop();
        }
        let guard = self.sleeping.lock().unwrap();
        self.sleepers.fetch_add(1, SeqCst);
        if self.epoch.load(SeqCst) == before {
            let _ = self.wake.wait_timeout(guard, Duration::from_millis(10)).unwrap();
        }
        self.sleepers.fetch_sub(1, SeqCst);
    }
}

#[derive(Default)]
struct Rank {
    closed: AtomicBool,
    queued: AtomicUsize,
    next: AtomicI32,
    requests: Vec<Request>,
    signal: Signal,
}
impl Rank {
    fn add(&self, peer: usize, sending: bool, port: u32, buffer: Buffer) -> Result<i32, i32> {
        let Some(slot) = self.requests.iter().position(|r| r.ticket.load(Relaxed) == 0) else {
            return Err(LIMIT);
        };
        let generation = self.next.load(Relaxed) % (i32::MAX / SLOTS as i32 - 1) + 1;
        self.next.store(generation, Relaxed);
        let ticket = generation * SLOTS as i32 + slot as i32;
        let r = &self.requests[slot];
        r.ticket.store(ticket, Relaxed);
        r.sending.store(sending, Relaxed);
        r.peer.store(peer, Relaxed);
        r.port.store(port, Relaxed);
        r.addr.store(buffer.addr, Relaxed);
        r.size.store(buffer.size, Relaxed);
        r.result.store(PENDING, Relaxed);
        Ok(ticket)
    }
    fn slot(&self, ticket: i32) -> &Request {
        &self.requests[ticket as usize % SLOTS]
    }
    fn get(&self, ticket: i32) -> Option<&Request> {
        let r = self.slot(ticket);
        (ticket > 0 && r.ticket.load(Relaxed) == ticket).then_some(r)
    }
    fn complete(&self, ticket: i32, result: i32, size: u32) {
        self.slot(ticket).finish(result, size);
        self.signal.notify();
    }
    fn reserve(&self) -> bool {
        self.queued
            .try_update(AcqRel, Acquire, |n| (n < SLOTS).then_some(n + 1))
            .is_ok()
    }
    fn unqueue(&self) {
        if self.queued.fetch_sub(1, AcqRel) == SLOTS {
            self.signal.notify();
        }
    }
}

pub(crate) struct Bus {
    pub memories: Vec<SharedMemory>,
    ranks: Vec<Rank>,
    lanes: Vec<Lane>,
    arrivals: AtomicU64,
    retired: AtomicUsize,
}

impl Bus {
    #[cfg(test)]
    fn new(n: usize, initial: u64) -> Result<Self, String> {
        Self::allocate(n, || zap::SharedMemory::sparse32(initial))
    }
    pub fn within(n: usize, initial: u64, budget: std::sync::Arc<zap::Budget>) -> Result<Self, String> {
        if !(1..=64).contains(&n) || initial.saturating_mul(n as u64) > budget.left() {
            return Err(format!(
                "Turbo: {n} ranks need {initial} initial pages each, {} available",
                budget.left()
            ));
        }
        Self::allocate(n, || SharedMemory::sparse32_within(initial, Some(budget.clone())))
    }
    fn allocate(n: usize, memory: impl Fn() -> zap::Result<zap::SharedMemory>) -> Result<Self, String> {
        let memories = (0..n)
            .map(|id| memory().map_err(|e| format!("Turbo CPU {id} RAM reservation failed: {e}")))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            memories,
            ranks: (0..n)
                .map(|_| Rank {
                    requests: (0..SLOTS).map(|_| Request::default()).collect(),
                    ..Rank::default()
                })
                .collect(),
            lanes: (0..n * n).map(|_| Lane::default()).collect(),
            arrivals: AtomicU64::new(0),
            retired: AtomicUsize::new(0),
        })
    }
    fn lane(&self, src: usize, dst: usize) -> &Lane {
        &self.lanes[src * self.ranks.len() + dst]
    }
    pub fn interrupt(&self) {
        for r in &self.ranks {
            r.signal.notify();
        }
    }
    pub fn retire(&self, id: usize) -> bool {
        let rank = &self.ranks[id];
        rank.closed.store(true, Release);
        for (peer, other) in self.ranks.iter().enumerate() {
            if peer == id {
                continue;
            }
            // Copied sends can be drained after their sender returns.
            self.lane(id, peer).locked(rank, other, |q| {
                q.retain(|item| match item {
                    Item::Copy { .. } => true,
                    Item::Posted(key) => {
                        if *key < 0 {
                            other.complete(-*key, CLOSED, 0);
                        } else {
                            other.unqueue();
                        }
                        false
                    }
                })
            });
            self.lane(peer, id).locked(other, rank, |q| {
                for item in q.drain(..) {
                    match item {
                        Item::Posted(key) if key < 0 => {}
                        Item::Posted(key) => {
                            rank.unqueue();
                            other.complete(key, CLOSED, 0);
                        }
                        Item::Copy { .. } => rank.unqueue(),
                    }
                }
            });
        }
        let last = self.retired.fetch_add(1, AcqRel) + 1 == self.ranks.len();
        self.interrupt();
        last
    }
    fn transfer(&self, src: usize, from: Buffer, dst: usize, to: Buffer) -> i32 {
        if from.size > to.size {
            return SIZE;
        }
        if self.memories[src]
            .transfer(
                from.addr as usize,
                &self.memories[dst],
                to.addr as usize,
                from.size as usize,
            )
            .is_ok()
        {
            0
        } else {
            FAULT
        }
    }
    fn send(&self, src: usize, dst: usize, port: u32, from: Buffer, ticket: Option<i32>) -> i32 {
        let lane = self.lane(src, dst);
        let (sender, target) = (&self.ranks[src], &self.ranks[dst]);
        loop {
            let key = lane.head.load(Acquire);
            let rx = if key == 0 && (ticket.is_some() || from.size as usize <= INLINE_BYTES) {
                if !target.reserve() {
                    return AGAIN;
                }
                let offer = if let Some(t) = ticket {
                    t
                } else {
                    let mut bytes = [0; INLINE_BYTES];
                    if self.memories[src]
                        .read(from.addr as u64, &mut bytes[..from.size as usize])
                        .is_err()
                    {
                        target.unqueue();
                        return FAULT;
                    }
                    // Only the source writes this packet. Publish after
                    // filling it, and only reuse after the peer clears head.
                    lane.packet.put(port, from.size, bytes);
                    INLINE
                };
                if lane.head.compare_exchange(0, offer, AcqRel, Acquire).is_ok() {
                    return 0;
                }
                target.unqueue();
                continue;
            } else if key < 0 && key != SLOW && target.slot(-key).port.load(Relaxed) == port {
                if lane.head.compare_exchange(key, 0, AcqRel, Acquire).is_err() {
                    continue;
                }
                -key
            } else {
                // Buffered sends own a snapshot on return. Keep guest page
                // faults and potentially large direct copies out of the lock.
                let bytes = if ticket.is_none() {
                    let mut bytes = vec![0; from.size as usize];
                    if self.memories[src].read(from.addr as u64, &mut bytes).is_err() {
                        return FAULT;
                    };
                    Some(bytes.into_boxed_slice())
                } else {
                    None
                };
                let result = lane.locked(sender, target, |q| {
                    if target.closed.load(Acquire) {
                        return CLOSED;
                    }
                    if let Some(i) = q
                        .iter()
                        .position(|m| matches!(m, Item::Posted(k) if *k<0 && target.slot(-*k).port.load(Relaxed)==port))
                    {
                        let Item::Posted(k) = q.remove(i).unwrap() else {
                            unreachable!()
                        };
                        return -k;
                    }
                    if !target.reserve() {
                        return AGAIN;
                    }
                    q.push_back(match bytes {
                        Some(bytes) => Item::Copy { port, bytes },
                        None => Item::Posted(ticket.unwrap()),
                    });
                    0
                });
                if result <= 0 {
                    return result;
                }
                result
            };
            let result = self.transfer(src, from, dst, target.slot(rx).buffer());
            target.complete(rx, result, from.size);
            // A short receive reports the required size without dropping
            // the message. The next posted receive may already be large enough.
            if result == SIZE {
                continue;
            }
            if let Some(t) = ticket {
                sender.slot(t).finish(result, from.size);
                return 0;
            }
            return result;
        }
    }

    fn receive(&self, dst: usize, src: usize, port: u32, to: Buffer, op: u32, ticket: Option<i32>) -> (i32, u32) {
        let lane = self.lane(src, dst);
        let (sender, target) = (&self.ranks[src], &self.ranks[dst]);
        let (item, size) = loop {
            let key = lane.head.load(Acquire);
            if key == 0 {
                let Some(t) = ticket else { return (AGAIN, 0) };
                if lane.head.compare_exchange(0, -t, AcqRel, Acquire).is_err() {
                    continue;
                }
                if target.queued.load(Acquire) == SLOTS {
                    target.signal.notify();
                }
                return (0, 0);
            }
            if key == INLINE {
                if lane.packet.port.load(Relaxed) == port {
                    let size = lane.packet.size.load(Relaxed);
                    if op == PROBE || size > to.size {
                        break (None, size);
                    }
                    // Snapshot before releasing the lane back to the writer.
                    let bytes = lane.packet.snapshot(size);
                    if lane.head.compare_exchange(key, 0, AcqRel, Acquire).is_err() {
                        continue;
                    }
                    target.unqueue();
                    let result = if self.memories[dst]
                        .write(to.addr as u64, &bytes[..size as usize])
                        .is_ok()
                    {
                        0
                    } else {
                        FAULT
                    };
                    if let Some(t) = ticket {
                        target.slot(t).finish(result, size);
                        return (0, size);
                    }
                    return (result, size);
                }
            } else if key > 0 {
                let tx = sender.slot(key);
                let size = tx.size.load(Relaxed);
                if tx.port.load(Relaxed) == port {
                    if op == PROBE || size > to.size {
                        if lane.head.load(Acquire) != key {
                            continue;
                        }
                        break (None, size);
                    }
                    if lane.head.compare_exchange(key, 0, AcqRel, Acquire).is_err() {
                        continue;
                    }
                    break (Some(Item::Posted(key)), size);
                }
            }
            let result = lane.locked(sender, target, |q| {
                let found = q.iter().enumerate().find_map(|(i, m)| match m {
                    Item::Copy { port: p, bytes } if *p == port => Some((i, bytes.len() as u32)),
                    Item::Posted(k) if *k > 0 && sender.slot(*k).port.load(Relaxed) == port => {
                        Some((i, sender.slot(*k).size.load(Relaxed)))
                    }
                    _ => None,
                });
                if let Some((i, size)) = found {
                    return Ok((
                        if op == PROBE || size > to.size {
                            None
                        } else {
                            q.remove(i)
                        },
                        size,
                    ));
                }
                if sender.closed.load(Acquire) {
                    return Err(CLOSED);
                }
                if let Some(t) = ticket {
                    q.push_back(Item::Posted(-t));
                    if target.queued.load(Acquire) == SLOTS {
                        target.signal.notify();
                    }
                    Err(0)
                } else {
                    Err(AGAIN)
                }
            });
            match result {
                Ok(found) => break found,
                Err(code) => return (code, 0),
            }
        };
        if op == PROBE {
            return (0, size);
        }
        if item.is_some() {
            target.unqueue();
        }
        let result = match item {
            None => SIZE,
            Some(Item::Copy { bytes, .. }) => {
                if self.memories[dst].write(to.addr as u64, &bytes).is_ok() {
                    0
                } else {
                    FAULT
                }
            }
            Some(Item::Posted(key)) => {
                let result = self.transfer(src, sender.slot(key).buffer(), dst, to);
                sender.complete(key, result, size);
                result
            }
        };
        if let Some(t) = ticket {
            target.slot(t).finish(result, size);
            return (0, size);
        }
        (result, size)
    }
    fn cancel(&self, id: usize, ticket: i32) -> i32 {
        let rank = &self.ranks[id];
        let Some(r) = rank.get(ticket) else { return INVALID };
        let peer = r.peer.load(Relaxed);
        let (src, dst, key) = if r.sending.load(Relaxed) {
            (id, peer, ticket)
        } else {
            (peer, id, -ticket)
        };
        let lane = self.lane(src, dst);
        let removed = lane.head.compare_exchange(key, 0, AcqRel, Acquire).is_ok()
            || lane.locked(&self.ranks[src], &self.ranks[dst], |q| {
                if let Some(i) = q.iter().position(|m| matches!(m,Item::Posted(k) if *k==key)) {
                    q.remove(i);
                    true
                } else {
                    false
                }
            });
        // The peer may already own the transfer. The SDK waits for its
        // completion before allowing the caller to reuse the buffer.
        if !removed {
            return AGAIN;
        }
        if key > 0 {
            self.ranks[dst].unqueue();
        }
        r.release();
        0
    }

    fn poll(&self, id: usize, call: &mut Call) -> Option<i32> {
        let rank = &self.ranks[id];
        let mem = &self.memories[id];
        let Call {
            op,
            peer,
            port,
            buffer,
            status,
            ..
        } = *call;
        let info = |peer: usize, port: u32, size: u32| {
            status == 0
                || (mem.put_u32(status, peer as u32) && mem.put_u32(status + 4, port) && mem.put_u32(status + 8, size))
        };
        if status != 0 && status.checked_add(12).is_none_or(|end| end > mem.len() as u64) {
            return Some(FAULT);
        }
        match op {
            BARRIER => {
                let count = self.ranks.len() as u64;
                let finished = |end| self.arrivals.load(Acquire) >= end;
                if let Some(end) = call.generation {
                    if finished(end) {
                        return Some(0);
                    }
                    if self.retired.load(Acquire) != 0 {
                        return Some(if finished(end) { 0 } else { CLOSED });
                    }
                    return None;
                }
                if self.retired.load(Acquire) != 0 {
                    return Some(CLOSED);
                }
                let n = self.arrivals.fetch_add(1, AcqRel) + 1;
                if n.is_multiple_of(count) {
                    self.interrupt();
                    return Some(0);
                }
                call.generation = Some(n.next_multiple_of(count));
                return None;
            }
            CANCEL => return Some(self.cancel(id, peer as i32)),
            TEST | WAIT => {
                let Some(r) = rank.get(peer as i32) else {
                    return Some(INVALID);
                };
                let result = r.result.load(Acquire);
                if result == PENDING {
                    return (op == TEST).then_some(AGAIN);
                }
                if !info(r.peer.load(Relaxed), r.port.load(Relaxed), r.size.load(Relaxed)) {
                    return Some(FAULT);
                }
                r.release();
                return Some(result);
            }
            SELECT => {
                if buffer.size == 0 || buffer.size as usize > SLOTS {
                    return Some(INVALID);
                }
                for i in 0..buffer.size {
                    let Some(t) = mem.u32_at(buffer.addr as u64 + 4 * i as u64) else {
                        return Some(FAULT);
                    };
                    let Some(r) = rank.get(t as i32) else {
                        return Some(INVALID);
                    };
                    if r.result.load(Acquire) != PENDING {
                        return Some(i as i32);
                    }
                }
                return None;
            }
            TRY_SEND | TRY_RECV | PROBE | ISEND | IRECV | SEND | POST_SEND_WAIT => {}
            _ => return Some(INVALID),
        }
        if peer >= self.ranks.len() || peer == id {
            return Some(INVALID);
        }
        let send = matches!(op, TRY_SEND | ISEND | SEND | POST_SEND_WAIT);
        if !buffer.valid(mem) {
            return Some(FAULT);
        }
        if matches!(op, TRY_SEND | SEND) && buffer.size > MAX_SMALL {
            return Some(SIZE);
        }
        let ticket = if matches!(op, ISEND | IRECV | POST_SEND_WAIT) {
            match rank.add(peer, send, port, buffer) {
                Ok(t) => Some(t),
                Err(e) => return Some(e),
            }
        } else {
            None
        };
        let (result, size) = if send {
            (self.send(id, peer, port, buffer, ticket), buffer.size)
        } else {
            self.receive(id, peer, port, buffer, op, ticket)
        };
        if let Some(t) = ticket {
            if result == 0 {
                return Some(t);
            }
            rank.slot(t).release();
        }
        if result == AGAIN && matches!(op, SEND | POST_SEND_WAIT) {
            return None;
        }
        if !send && matches!(result, 0 | SIZE) && !info(peer, port, size) {
            return Some(FAULT);
        }
        Some(result)
    }
}

struct Call {
    op: u32,
    peer: usize,
    port: u32,
    buffer: Buffer,
    status: u64,
    generation: Option<u64>,
}

pub(crate) fn message(c: &mut super::Call<'_>, a: &[u64]) -> anyhow::Result<u64> {
    let cpu = c.data();
    let Some(team) = &cpu.team else {
        return Ok(INVALID as u64);
    };
    if cpu.helper {
        return Ok(INVALID as u64);
    }
    let bus = &team.bus;
    let mut call = Call {
        op: a[0] as u32,
        peer: a[1] as usize,
        port: a[2] as u32,
        buffer: Buffer {
            addr: a[3] as u32,
            size: a[4] as u32,
        },
        status: a[5],
        generation: None,
    };
    let waiting_on = if matches!(call.op, SEND | POST_SEND_WAIT) && call.peer < bus.ranks.len() {
        call.peer
    } else {
        cpu.rank
    };
    let signal = &bus.ranks[waiting_on].signal;
    loop {
        let before = signal.epoch.load(Acquire);
        if cpu.done.load(Acquire) || team.stopping.load(Acquire) {
            return Ok(CLOSED as u64);
        }
        if let Some(result) = bus.poll(cpu.rank, &mut call) {
            return Ok(result as u64);
        }
        signal.park(before);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(bus: &Bus, id: usize, op: u32, peer: usize, port: u32, addr: u32, size: u32) -> Option<i32> {
        bus.poll(
            id,
            &mut Call {
                op,
                peer,
                port,
                buffer: Buffer { addr, size },
                status: 16,
                generation: None,
            },
        )
    }

    #[test]
    fn initial_and_growth_share_one_budget() {
        let budget = zap::Budget::new(12);
        assert!(Bus::within(4, 4, budget.clone()).is_err());
        let b = Bus::within(4, 2, budget.clone()).unwrap();
        assert_eq!(budget.left(), 4);
        assert_eq!(b.memories[1].grow(3), Some(2));
        assert_eq!(b.memories[2].grow(2), None);
        assert_eq!(b.memories[0].grow(1), Some(2));
        assert_eq!(budget.left(), 0);
        drop(b);
        assert_eq!(budget.left(), 12);
    }

    #[test]
    fn queue_bound_snapshot_probe_and_fifo() {
        let b = Bus::new(3, 1).unwrap();
        let send = |port, n| call(&b, 0, TRY_SEND, 1, port, 32, n);
        let recv = |port, n| call(&b, 1, TRY_RECV, 0, port, 32, n);
        assert_eq!(send(0, MAX_SMALL + 1), Some(SIZE));
        assert_eq!(call(&b, 0, TRY_SEND, 1, 0, 65535, 2), Some(FAULT));
        assert_eq!(call(&b, 0, TRY_SEND, 0, 0, 0, 0), Some(INVALID));
        assert_eq!(recv(0, 0), Some(AGAIN));
        for i in 0..SLOTS {
            assert!(b.memories[0].put_u32(32, i as u32));
            assert_eq!(send((i % 2) as u32, if i == 0 { 4 } else { MAX_SMALL }), Some(0));
        }
        assert_eq!(call(&b, 2, TRY_SEND, 1, 0, 32, 4), Some(AGAIN));
        assert_eq!(call(&b, 2, SEND, 1, 0, 32, 4), None);
        assert_eq!(call(&b, 2, POST_SEND_WAIT, 1, 0, 32, 8000), None);
        assert_eq!(call(&b, 1, PROBE, 0, 0, 0, 0), Some(0));
        assert_eq!(b.memories[1].u32_at(24), Some(4));
        assert_eq!(recv(0, 3), Some(SIZE));
        for port in [1, 0] {
            for i in (port..SLOTS).step_by(2) {
                assert_eq!(recv(port as u32, MAX_SMALL), Some(0));
                assert_eq!(b.memories[1].u32_at(32), Some(i as u32));
            }
        }
        assert_eq!(send(7, 4), Some(0));
        assert_eq!(recv(7, 4), Some(0));
        assert_eq!(send(7, 0), Some(0));
        assert!(!b.retire(0));
        assert_eq!(recv(7, 0), Some(0));
        assert_eq!(recv(7, 0), Some(CLOSED));
        assert_eq!(call(&b, 2, TRY_SEND, 0, 0, 32, 4), Some(CLOSED));
    }

    #[test]
    fn requests_select_short_receive_cancellation_and_retirement() {
        let b = Bus::new(2, 1).unwrap();
        let post = |n| call(&b, 1, IRECV, 0, 17, 32, n).unwrap();
        let test = |t| call(&b, 1, TEST, t as usize, 0, 0, 0).unwrap();
        let first = post(2);
        let second = post(8192);
        assert_eq!(test(first), AGAIN);
        let tx = call(&b, 0, ISEND, 1, 17, 32, 8192).unwrap();
        assert!(tx > 0);
        assert!(b.memories[1].put_u32(256, second as u32));
        assert_eq!(call(&b, 1, SELECT, 0, 0, 256, 1), Some(0));
        assert_eq!(test(first), SIZE);
        assert_eq!(b.memories[1].u32_at(24), Some(8192));
        assert_eq!(test(second), 0);
        assert_eq!(test(first), INVALID);
        let handles = (0..SLOTS).map(|_| post(4)).collect::<Vec<_>>();
        assert_eq!(post(4), LIMIT);
        for h in handles {
            assert_eq!(b.cancel(1, h), 0);
            assert_eq!(test(h), INVALID);
        }
        let rx = post(4);
        let tx2 = call(&b, 0, ISEND, 1, 19, 32, 8192).unwrap();
        assert_eq!(b.cancel(0, tx2), 0);
        assert_eq!(call(&b, 1, PROBE, 0, 19, 0, 0), Some(AGAIN));
        assert!(!b.retire(0));
        assert_eq!(test(rx), CLOSED);
        assert_eq!(call(&b, 1, BARRIER, 0, 0, 0, 0), Some(CLOSED));
        assert!(b.retire(1));
    }

    #[test]
    fn simultaneous_backlogs_and_repeated_barriers() {
        let b = Bus::new(4, 1).unwrap();
        std::thread::scope(|scope| {
            for id in 0..4 {
                let b = &b;
                scope.spawn(move || {
                    let next = (id + 1) % 4;
                    let prev = (id + 3) % 4;
                    let wait = |op, peer| {
                        let mut c = Call {
                            op,
                            peer,
                            port: 0,
                            buffer: Buffer { addr: 0, size: 0 },
                            status: 0,
                            generation: None,
                        };
                        let time = std::time::Instant::now();
                        loop {
                            let s = &b.ranks[id].signal;
                            let before = s.epoch.load(Acquire);
                            if let Some(rc) = b.poll(id, &mut c) {
                                assert_eq!(rc, 0);
                                break;
                            }
                            assert!(time.elapsed() < Duration::from_secs(5));
                            s.park(before);
                        }
                    };
                    for i in 0..2000u32 {
                        assert!(b.memories[id].put_u32(32, i + id as u32));
                        let rx = call(b, id, IRECV, prev, 0, 48, 4).unwrap();
                        let tx = call(b, id, ISEND, next, 0, 32, 4).unwrap();
                        assert_eq!(call(b, id, TRY_SEND, next, 1, 32, 4), Some(0));
                        let rx2 = call(b, id, IRECV, prev, 1, 56, 4).unwrap();
                        for t in [rx2, rx, tx] {
                            wait(WAIT, t as usize);
                        }
                        for at in [48, 56] {
                            assert_eq!(b.memories[id].u32_at(at), Some(i + prev as u32));
                        }
                        if i % 19 == 0 {
                            wait(BARRIER, 0);
                        }
                    }
                    b.retire(id);
                });
            }
        });
    }
}
