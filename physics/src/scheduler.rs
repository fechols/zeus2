use super::*;
use abi::call;
use arc_swap::ArcSwap;
use std::collections::BTreeMap;
use std::sync::Condvar;
use std::thread::JoinHandle;
use std::time::Duration;

const QUEUE_BYTES: usize = 32 << 20;
const SNAPSHOT_BYTES: usize = 64 << 20;
const MAX_CATCHUP: u8 = 2;

pub trait Memory {
    fn owner(&self) -> usize;
    fn read(&self, address: u64, bytes: usize) -> Option<Vec<u8>>;
    fn write(&self, address: u64, data: &[u8]) -> bool;
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    Two,
    Three,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner {
    dimension: Dimension,
    memory: usize,
}

struct Snapshot {
    _charge: Charge,
    saved: Box<dyn Saved>,
    tick: u64,
    dt: f32,
}
#[derive(Default)]
struct Output {
    _charge: Option<Charge>,
    results: Vec<ResultRecord>,
    snapshot: Option<Arc<Snapshot>>,
}
struct Ticket {
    owner: Owner,
    world: u32,
    result: Option<Result<Output, u32>>,
}
enum Work {
    Batch {
        charge: Charge,
        commands: Vec<Command>,
        blob: Vec<f32>,
    },
    Capture,
    Restore(Arc<Snapshot>),
    SetHook(Option<Hook>),
    Continue(Output),
}
struct Job {
    ticket: u32,
    work: Work,
    steps: u32,
    bytes: usize,
}
struct World {
    // Never acquired by cartridge calls. Readers see only completed frames.
    worker: Mutex<Running>,
    published: ArcSwap<Published>,
    events: Mutex<Events>,
}
struct Slot {
    owner: Owner,
    world: Arc<World>,
    queue: VecDeque<Job>,
    deadline: Option<u64>,
    failed: bool,
}
#[derive(Default)]
struct Registry {
    worlds: BTreeMap<u32, Slot>,
    tickets: BTreeMap<u32, Ticket>,
    next: u32,
    last: u32,
    bytes: usize,
    shutdown: bool,
}
impl Registry {
    fn key(&mut self) -> Result<u32, u32> {
        self.next = self.next.checked_add(1).ok_or(status::FULL)?;
        Ok(self.next)
    }
    fn world(&self, owner: Owner, id: u32) -> Result<&Slot, u32> {
        self.worlds
            .get(&id)
            .filter(|s| s.owner == owner)
            .ok_or(status::STALE)
    }
    fn ticket(&self, owner: Owner, id: u32) -> Result<&Ticket, u32> {
        self.tickets
            .get(&id)
            .filter(|t| t.owner == owner)
            .ok_or(status::STALE)
    }
}

struct Service {
    host: Arc<dyn Host>,
    registry: Mutex<Registry>,
    wake: Condvar,
    lockstep: bool,
}
pub struct Engine {
    service: Arc<Service>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

fn read<T: bytemuck::Pod>(
    mem: &dyn Memory,
    addr: u64,
    count: u64,
    max: usize,
) -> Result<Vec<T>, u32> {
    if count == 0 {
        return Ok(Vec::new());
    }
    if count > max as u64 {
        return Err(status::FULL);
    }
    let n = count as usize * size_of::<T>();
    let bytes = mem.read(addr, n).ok_or(status::MEMORY)?;
    if bytes.len() != n {
        return Err(status::MEMORY);
    }
    Ok(bytes
        .chunks_exact(size_of::<T>())
        .map(bytemuck::pod_read_unaligned)
        .collect())
}
fn write<T: bytemuck::Pod>(
    mem: &dyn Memory,
    addr: u64,
    items: &[T],
    room: u64,
) -> Result<u32, u32> {
    let n = items.len().min(room as usize);
    if n > 0 && !mem.write(addr, bytemuck::cast_slice(&items[..n])) {
        return Err(status::MEMORY);
    }
    Ok(n as u32)
}
fn valid(c: &Command, len: usize) -> bool {
    c.offset as usize + c.len as usize <= len
        && c.p
            .iter()
            .chain(&c.q)
            .chain(&c.v)
            .chain(&c.w)
            .chain(&c.params)
            .all(|x| x.abs() <= 1e12)
}
fn num(v: u64) -> Result<u32, u32> {
    u32::try_from(v).map_err(|_| status::INVALID)
}

impl Engine {
    pub fn new(host: Arc<dyn Host>, lockstep: bool) -> Self {
        Self {
            service: Arc::new(Service {
                host,
                registry: Mutex::default(),
                wake: Condvar::new(),
                lockstep,
            }),
            worker: Mutex::default(),
        }
    }
    fn start(&self) -> Result<(), u32> {
        if self.service.lockstep {
            return Ok(());
        }
        let mut worker = lock(&self.worker);
        if lock(&self.service.registry).shutdown {
            return Err(status::CLOSED);
        }
        if worker.is_none() {
            let s = self.service.clone();
            *worker = Some(
                std::thread::Builder::new()
                    .name("zeus-physics".into())
                    .stack_size(8 << 20)
                    .spawn(move || {
                        s.host.start();
                        while s.run_one(true) {}
                    })
                    .map_err(|_| status::FAILED)?,
            );
        }
        Ok(())
    }
    /// Reclaim all addresses belonging to a terminated isolate.
    pub fn close_owner(&self, owner: usize) {
        let mut reg = lock(&self.service.registry);
        let worlds: Vec<_> = reg
            .worlds
            .extract_if(.., |_, s| s.owner.memory == owner)
            .collect();
        let tickets: Vec<_> = reg
            .tickets
            .extract_if(.., |_, t| t.owner.memory == owner)
            .collect();
        reg.bytes -= worlds
            .iter()
            .flat_map(|(_, s)| &s.queue)
            .map(|j| j.bytes)
            .sum::<usize>();
        drop(reg);
        // Destructors can free large worlds. Keep the registry accessible.
        drop((worlds, tickets));
        self.service.wake.notify_one();
    }
    pub fn wake(&self) {
        self.service.wake.notify_one();
    }
    /// One deterministic scheduler turn for tests.
    pub fn advance(&self) {
        if self.service.lockstep {
            self.service.run_one(false);
        }
    }
    pub fn stop(&self) {
        let mut registry = lock(&self.service.registry);
        registry.shutdown = true;
        for t in registry.tickets.values_mut() {
            if t.result.is_none() {
                t.result = Some(Err(status::CLOSED));
            }
        }
        self.service.wake.notify_all();
        drop(registry);
        if let Some(t) = lock(&self.worker).take() {
            let _ = t.join();
        }
    }
    fn create(&self, owner: Owner, image: Option<Arc<Snapshot>>) -> Result<u32, u32> {
        self.start()?;
        let mut reg = lock(&self.service.registry);
        if reg.shutdown {
            return Err(status::CLOSED);
        }
        if reg.worlds.len() >= abi::MAX_WORLDS {
            return Err(status::FULL);
        }
        let id = reg.key()?;
        let charge = Charge::new(
            &self.service.host,
            image.as_ref().map_or(512 << 10, |s| s.saved.world_bytes()),
        )?;
        let mut queue = VecDeque::new();
        if let Some(snapshot) = image {
            queue.push_back(Job {
                ticket: 0,
                work: Work::Restore(snapshot),
                steps: 0,
                bytes: 0,
            });
        }
        reg.worlds.insert(
            id,
            Slot {
                owner,
                queue,
                deadline: None,
                failed: false,
                world: Arc::new(World {
                    worker: Mutex::new(Running::new(owner.dimension, charge)),
                    published: ArcSwap::from_pointee(Published::default()),
                    events: Mutex::default(),
                }),
            },
        );
        self.service.wake.notify_one();
        Ok(id)
    }
    fn submit(
        &self,
        owner: Owner,
        id: u32,
        work: Work,
        steps: u32,
        bytes: usize,
    ) -> Result<u32, u32> {
        let mut reg = lock(&self.service.registry);
        if reg.shutdown {
            return Err(status::CLOSED);
        }
        if reg.world(owner, id)?.failed {
            return Err(status::FAILED);
        }
        if reg.tickets.len() >= abi::MAX_TICKETS
            || reg.bytes + bytes > QUEUE_BYTES
            || reg.worlds[&id].queue.len() >= abi::MAX_TICKETS
        {
            return Err(status::FULL);
        }
        let ticket = reg.key()?;
        reg.tickets.insert(
            ticket,
            Ticket {
                owner,
                world: id,
                result: None,
            },
        );
        reg.bytes += bytes;
        reg.worlds.get_mut(&id).unwrap().queue.push_back(Job {
            ticket,
            work,
            steps,
            bytes,
        });
        self.service.wake.notify_one();
        Ok(ticket)
    }

    /// The high word is a status code. No guest pointer survives submission.
    /// A hook's function and userdata are opaque guest values returned only to its worklet.
    pub fn call(&self, dim: Dimension, mem: &dyn Memory, f: u32, args: &[u64]) -> Result<u32, u32> {
        let owner = Owner {
            dimension: dim,
            memory: mem.owner(),
        };
        let s = &self.service;
        match (f, args) {
            (call::NEW, []) => self.create(owner, None),
            (call::FREE, [world]) => {
                let id = num(*world)?;
                let mut reg = lock(&s.registry);
                reg.world(owner, id)?;
                let slot = reg.worlds.remove(&id).unwrap();
                for j in &slot.queue {
                    reg.bytes -= j.bytes;
                }
                for t in reg
                    .tickets
                    .values_mut()
                    .filter(|t| t.world == id && t.result.is_none())
                {
                    t.result = Some(Err(status::CLOSED));
                }
                drop(reg);
                drop(slot);
                s.wake.notify_one();
                Ok(1)
            }
            (call::SUBMIT, [world, cmd, count, blob, len, ticks]) => {
                if *ticks > abi::MAX_STEPS as u64 {
                    return Err(status::INVALID);
                }
                if *count > abi::MAX_COMMANDS as u64 || *len > abi::MAX_FLOATS as u64 {
                    return Err(status::FULL);
                }
                let charge = Charge::new(
                    &s.host,
                    *count as usize * (size_of::<Command>() + size_of::<ResultRecord>())
                        + *len as usize * 4,
                )?;
                let commands = read::<Command>(mem, *cmd, *count, abi::MAX_COMMANDS)?;
                let blob = read::<f32>(mem, *blob, *len, abi::MAX_FLOATS)?;
                if !commands.iter().all(|c| valid(c, blob.len()))
                    || !blob.iter().all(|x| x.abs() <= 1e12)
                {
                    return Err(status::INVALID);
                }
                let bytes = commands.len() * size_of::<Command>() + blob.len() * 4;
                self.submit(
                    owner,
                    num(*world)?,
                    Work::Batch {
                        charge,
                        commands,
                        blob,
                    },
                    *ticks as u32,
                    bytes,
                )
            }
            (call::HOOK, [world, function, userdata, scratch]) => self.submit(
                owner,
                num(*world)?,
                Work::SetHook((*function != 0).then_some(Hook {
                    owner: owner.memory,
                    function: *function,
                    userdata: *userdata,
                    scratch: *scratch,
                })),
                0,
                0,
            ),
            (call::CAPTURE, [world]) => self.submit(owner, num(*world)?, Work::Capture, 0, 0),
            (call::RESTORE, [ticket]) => {
                let image = {
                    let reg = lock(&s.registry);
                    let t = reg.ticket(owner, num(*ticket)?)?;
                    t.result
                        .as_ref()
                        .ok_or(status::PENDING)?
                        .as_ref()
                        .map_err(|e| *e)?
                        .snapshot
                        .clone()
                        .ok_or(status::INVALID)?
                };
                self.create(owner, Some(image))
            }
            (call::POLL, [ticket]) => {
                let reg = lock(&s.registry);
                if reg.shutdown {
                    return Ok(status::CLOSED);
                }
                Ok(match &reg.ticket(owner, num(*ticket)?)?.result {
                    None => status::PENDING,
                    Some(Ok(_)) => status::OK,
                    Some(Err(e)) => *e,
                })
            }
            (call::RESULTS, [ticket, to, room]) => {
                let reg = lock(&s.registry);
                let t = reg.ticket(owner, num(*ticket)?)?;
                let out = t
                    .result
                    .as_ref()
                    .ok_or(status::PENDING)?
                    .as_ref()
                    .map_err(|e| *e)?;
                write(mem, *to, &out.results, *room)
            }
            (call::RELEASE, [ticket]) => {
                let mut reg = lock(&s.registry);
                let id = num(*ticket)?;
                reg.ticket(owner, id)?;
                let old = reg.tickets.remove(&id);
                drop(reg);
                drop(old);
                Ok(1)
            }
            (call::READ | call::PARTICLES | call::LINES, [world, header, to, room]) => {
                let (w, queued) = {
                    let reg = lock(&s.registry);
                    let slot = reg.world(owner, num(*world)?)?;
                    (slot.world.clone(), slot.queue.len() as u32)
                };
                let sample = w.published.load();
                let info = Frame {
                    queue: queued,
                    ..sample.info
                };
                write(mem, *header, &[info], 1)?;
                match f {
                    call::READ => write(mem, *to, &sample.bodies, *room),
                    call::PARTICLES => write(mem, *to, &sample.particles, *room),
                    _ => write(mem, *to, &sample.lines, *room),
                }
            }
            (call::EVENTS, [world, to, room]) => {
                let world = lock(&s.registry).world(owner, num(*world)?)?.world.clone();
                let mut e = lock(&world.events);
                let n = write(mem, *to, e.queue.make_contiguous(), *room)?;
                e.queue.drain(..n as usize);
                Ok(n)
            }
            _ => Err(status::INVALID),
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Service {
    fn run_one(&self, wait: bool) -> bool {
        let mut reg = lock(&self.registry);
        // The registry lock covers selection and publication of tickets only.
        let (id, world, job, now) = loop {
            if reg.shutdown {
                return false;
            }
            let now = self.host.clock();
            let mut delay = 1_000_000;
            let mut selected = None;
            if !self.host.paused() {
                for (&id, slot) in reg
                    .worlds
                    .range((reg.last.saturating_add(1))..)
                    .chain(reg.worlds.range(..=reg.last))
                {
                    if slot.failed {
                        continue;
                    }
                    if !slot.queue.is_empty() || slot.deadline.is_some_and(|d| d <= now) {
                        selected = Some(id);
                        break;
                    }
                    if let Some(d) = slot.deadline {
                        delay = delay.min(d.saturating_sub(now));
                    }
                }
            } else {
                delay = 2000;
            }
            if let Some(id) = selected {
                reg.last = id;
                let slot = reg.worlds.get_mut(&id).unwrap();
                break (id, slot.world.clone(), slot.queue.pop_front(), now);
            }
            if !wait {
                return false;
            }
            reg = self
                .wake
                .wait_timeout(reg, Duration::from_micros(delay))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        };
        let (ticket, bytes) = job.as_ref().map_or((0, 0), |j| (j.ticket, j.bytes));
        drop(reg);
        let mut run = lock(&world.worker);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run.execute(self, &world, job, now)
        }));
        let mut result = result.unwrap_or(Err(status::FAILED));
        let deadline = run.deadline();
        drop(run);
        let mut reg = lock(&self.registry);
        reg.bytes -= bytes;
        let Some(slot) = reg.worlds.get_mut(&id) else {
            return true;
        };
        slot.deadline = deadline;
        match result {
            Ok((output, remaining)) if remaining > 0 => {
                slot.queue.push_front(Job {
                    ticket,
                    steps: remaining,
                    bytes: 0,
                    work: Work::Continue(output),
                });
                return true;
            }
            Err(e @ (status::FAILED | status::HOOK_FAILED)) => {
                slot.failed = true;
                let removed = std::mem::take(&mut slot.queue);
                let mut published = Published::default();
                published.info.error = e;
                world.published.store(Arc::new(published));
                for j in removed {
                    reg.bytes -= j.bytes;
                }
                for t in reg
                    .tickets
                    .values_mut()
                    .filter(|t| t.world == id && t.result.is_none())
                {
                    t.result = Some(Err(e));
                }
            }
            Ok((ref out, _)) if out.snapshot.is_some() => {
                let held: usize = reg
                    .tickets
                    .values()
                    .filter_map(|t| t.result.as_ref()?.as_ref().ok()?.snapshot.as_ref())
                    .map(|s| s.saved.bytes())
                    .sum();
                if held + out.snapshot.as_ref().unwrap().saved.bytes() > SNAPSHOT_BYTES {
                    result = Err(status::FULL);
                }
            }
            _ => {}
        }
        if let Some(t) = reg.tickets.get_mut(&ticket) {
            t.result = Some(result.map(|r| r.0));
        }
        true
    }
}

struct Running {
    budget: Charge,
    scene: Box<dyn Simulation>,
    tick: u64,
    dt: f32,
    hz: u32,
    // Microseconds multiplied by Hz, so 60Hz does not drift by a third
    // of a microsecond per tick. Only wall time debt may be discarded.
    due: u128,
    catchup: u8,
    dropped: u64,
    hook: Option<Hook>,
    frames: [Arc<Published>; 3],
    index: usize,
}
impl Running {
    fn new(d: Dimension, budget: Charge) -> Self {
        let scene: Box<dyn Simulation> = match d {
            Dimension::Two => Box::<d2::Scene>::default(),
            Dimension::Three => Box::<d3::Scene>::default(),
        };
        Self {
            scene,
            budget,
            tick: 0,
            dt: 1. / 60.,
            hz: 0,
            due: 0,
            catchup: 0,
            dropped: 0,
            hook: None,
            frames: Default::default(),
            index: 0,
        }
    }
    fn deadline(&self) -> Option<u64> {
        (self.hz != 0).then(|| self.due.div_ceil(self.hz as u128) as u64)
    }
    fn execute(
        &mut self,
        svc: &Service,
        world: &World,
        job: Option<Job>,
        now: u64,
    ) -> Result<(Output, u32), u32> {
        let mut out = Output::default();
        let mut steps = 0;
        let events = Mutex::default();
        let mut recorder = Recorder {
            tick: self.tick,
            events: &events,
        };
        if let Some(job) = job {
            steps = job.steps;
            if steps > 0 && self.hz != 0 {
                return Err(status::BUSY);
            }
            match job.work {
                Work::Continue(previous) => out = previous,
                Work::Capture => {
                    let saved = self.scene.save()?;
                    out.snapshot = Some(Arc::new(Snapshot {
                        _charge: Charge::new(&svc.host, saved.bytes())?,
                        saved,
                        tick: self.tick,
                        dt: self.dt,
                    }));
                    return Ok((out, 0));
                }
                Work::Restore(image) => {
                    self.scene = image.saved.load()?;
                    self.tick = image.tick;
                    self.dt = image.dt;
                }
                Work::SetHook(h) => self.hook = h,
                Work::Batch {
                    mut charge,
                    commands,
                    blob,
                } => {
                    out.results.reserve_exact(commands.len());
                    for c in commands {
                        let ok = Ok(ResultRecord::default());
                        let r = match c.op {
                            op::RUN if (1..=1000).contains(&c.a) && steps == 0 => {
                                self.hz = c.a;
                                self.dt = 1. / self.hz as f32;
                                self.due = now as u128 * self.hz as u128 + 1_000_000;
                                self.catchup = 0;
                                ok
                            }
                            op::TIMESTEP if self.hz == 0 && (1e-6..=1.).contains(&c.params[0]) => {
                                self.dt = c.params[0];
                                ok
                            }
                            op::RUN | op::TIMESTEP => Err(status::INVALID),
                            op::PAUSE => {
                                self.hz = 0;
                                ok
                            }
                            op::DETECT => {
                                self.step(svc, true, &recorder)?;
                                ok
                            }
                            _ => self.scene.command(
                                &c,
                                &blob[c.offset as usize..c.offset as usize + c.len as usize],
                                &recorder,
                                self.dt,
                                &mut self.budget,
                            ),
                        };
                        out.results.push(r.unwrap_or_else(|status| ResultRecord {
                            status,
                            id: c.id,
                            ..Default::default()
                        }));
                    }
                    drop(blob);
                    charge.shrink(out.results.capacity() * size_of::<ResultRecord>());
                    out._charge = Some(charge);
                }
            }
        }
        let auto = self.deadline().is_some_and(|d| d <= now);
        let old = world.published.load_full();
        let mut stamp = old.info.time_us;
        let mut cost = old.info.step_us;
        if auto || steps > 0 {
            self.tick += 1;
            recorder.tick = self.tick;
            let begin = svc.host.clock();
            self.step(svc, false, &recorder)?;
            cost = svc.host.clock().saturating_sub(begin);
            stamp = now;
            if auto {
                stamp = self.deadline().unwrap();
                self.due += 1_000_000;
                self.catchup = if self.deadline().unwrap() <= now {
                    self.catchup + 1
                } else {
                    0
                };
                if self.catchup >= MAX_CATCHUP - 1 {
                    let debt = (now as u128 * self.hz as u128).saturating_sub(self.due);
                    if debt >= 1_000_000 {
                        let trim = debt / 1_000_000 * 1_000_000;
                        self.due += trim;
                        self.dropped += (trim / self.hz as u128) as u64;
                    }
                    self.catchup = 0;
                }
            }
        }
        let mut incoming = events.into_inner().unwrap_or_default();
        let lost = {
            let mut e = lock(&world.events);
            let available = abi::MAX_EVENTS - e.queue.len();
            e.lost = e
                .lost
                .saturating_add(incoming.lost)
                .saturating_add(incoming.queue.len().saturating_sub(available) as u32);
            incoming.queue.truncate(available);
            e.queue.append(&mut incoming.queue);
            e.lost
        };
        self.index = (self.index + 1) % 3;
        let next = &mut self.frames[self.index];
        // Readers can be suspended between loading and copying a sample.
        // Give them their Arc and replace that slot instead of waiting.
        if Arc::get_mut(next).is_none() {
            *next = Arc::default();
        }
        let buffer = Arc::get_mut(next).unwrap();
        buffer.info = Frame {
            tick: self.tick,
            time_us: stamp,
            hz: self.hz,
            dropped_us: self.dropped,
            step_us: cost,
            lost_events: lost,
            ..Frame::default()
        };
        buffer.bodies.clear();
        buffer.lines.clear();
        buffer.particles.clear();
        self.scene.publish(buffer, &old);
        buffer.info.count = buffer.bodies.len() as u32;
        buffer.info.lines = buffer.lines.len() as u32;
        buffer.info.particles = buffer.particles.len() as u32;
        world.published.store(next.clone());
        Ok((out, steps.saturating_sub(1)))
    }

    fn step(&mut self, svc: &Service, detect: bool, events: &Recorder) -> Result<(), u32> {
        let hooks = Hooks {
            host: svc.host.as_ref(),
            hook: self.hook,
            failed: AtomicBool::new(false),
        };
        self.scene.step(self.dt, detect, events, &hooks);
        if hooks.failed.load(Ordering::Relaxed) {
            Err(status::HOOK_FAILED)
        } else {
            Ok(())
        }
    }
}
