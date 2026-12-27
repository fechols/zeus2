//! A decoder has one sleeping worker. Only owned packets cross the boundary.
//! Cancellation swaps the stop token, so an old job cannot publish after reset.
use super::{
    av1::{self, Config, Sequence},
    frame::Picture,
    *,
};
use rav1d_safe::{Decoder, Packet, ReceiveStatus, SendStatus, Settings};
use std::collections::VecDeque;
use std::sync::Condvar;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

/// rav1d creates its entire native pool at open and joins it at drop.
/// Bound that cost across the cartridge, including all Turbo ranks. An
/// additional stream can always decode on its existing queue thread.
const MAX_WORKERS: usize = 4;
#[derive(Default)]
pub(super) struct Threads(AtomicUsize);
struct Lease {
    shared: Arc<Threads>,
    count: usize,
    _stacks: Option<Charge>,
}
impl Threads {
    fn lease(self: &Arc<Self>, budget: &Arc<dyn Budget>, limit: usize) -> Lease {
        let mut lease = Lease {
            shared: self.clone(),
            count: 0,
            _stacks: None,
        };
        let mut busy = self.0.load(Ordering::Acquire);
        loop {
            let count = limit.min(MAX_WORKERS - busy);
            if count < 2 {
                break;
            }
            match self
                .0
                .compare_exchange_weak(busy, busy + count, AcqRel, Ordering::Acquire)
            {
                Ok(_) => {
                    if let Ok(stacks) = Charge::take(budget, count * (4 << 20)) {
                        lease.count = count;
                        lease._stacks = Some(stacks);
                    } else {
                        self.0.fetch_sub(count, AcqRel);
                    }
                    break;
                }
                Err(current) => busy = current,
            }
        }
        lease
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.shared.0.fetch_sub(self.count, AcqRel);
    }
}

struct Cancel(AtomicBool);
impl enough::Stop for Cancel {
    fn check(&self) -> Result<(), enough::StopReason> {
        if self.0.load(Ordering::Acquire) {
            Err(enough::StopReason::Cancelled)
        } else {
            Ok(())
        }
    }
}

pub struct Input {
    pub data: Vec<u8>,
    pub key: bool,
    pub time: i64,
    pub duration: i64,
    pub permit: InputPermit,
}
enum Job {
    Configure(Config),
    Reset,
    Decode(Input),
    Flush,
}
pub enum Event {
    Output(Arc<Picture>),
    Flushed,
    Dequeue,
    Failure(Error),
}

struct State {
    token: Arc<Cancel>,
    configured: bool,
    closed: bool,
    key_required: bool,
    pending: usize,
    jobs: VecDeque<Job>,
    events: VecDeque<Event>,
    dequeue: bool,
}
struct Queue {
    state: Mutex<State>,
    wake: Condvar,
    budget: Arc<dyn Budget>,
    workers: Arc<Threads>,
}
pub struct Worker {
    queue: Arc<Queue>,
    thread: Option<JoinHandle<()>>,
    _stack: Charge,
}

impl Worker {
    pub fn new(
        budget: &Arc<dyn Budget>,
        workers: Arc<Threads>,
        init: Arc<dyn Fn() + Send + Sync>,
    ) -> R<Self> {
        let stack = Charge::take(budget, 4 << 20)?;
        let queue = Arc::new(Queue {
            state: Mutex::new(State {
                token: Arc::new(Cancel(false.into())),
                configured: false,
                closed: false,
                key_required: true,
                pending: 0,
                jobs: VecDeque::new(),
                events: VecDeque::new(),
                dequeue: false,
            }),
            wake: Condvar::new(),
            budget: budget.clone(),
            workers,
        });
        let q = queue.clone();
        let thread = std::thread::Builder::new()
            .name("AV1".into())
            .stack_size(4 << 20)
            .spawn(move || {
                init();
                q.run()
            })
            .map_err(|_| Quota)?;
        Ok(Self {
            queue,
            thread: Some(thread),
            _stack: stack,
        })
    }
    pub fn status(&self) -> u64 {
        let s = lock(&self.queue.state);
        if s.closed { 2 } else { u64::from(s.configured) }
    }
    pub fn pending(&self) -> usize {
        lock(&self.queue.state).pending
    }

    fn enqueue(&self, job: Job) -> R<()> {
        let mut s = lock(&self.queue.state);
        if s.closed {
            return Err(InvalidState);
        }
        if s.jobs.len() >= 16 {
            return Err(Busy);
        }
        match &job {
            Job::Configure(_) => {
                s.configured = true;
                s.key_required = true;
            }
            _ if !s.configured => return Err(InvalidState),
            Job::Decode(input) => {
                if s.key_required && !input.key {
                    return Err(Data);
                }
                if s.pending >= 8 {
                    return Err(Busy);
                }
                s.key_required = false;
                s.pending += 1;
            }
            Job::Flush => s.key_required = true,
            Job::Reset => unreachable!(),
        }
        s.jobs.push_back(job);
        self.queue.wake.notify_one();
        Ok(())
    }
    pub fn configure(&self, config: Config) -> R<()> {
        self.enqueue(Job::Configure(config))
    }
    pub fn decode(&self, input: Input) -> R<()> {
        self.enqueue(Job::Decode(input))
    }
    pub fn flush(&self) -> R<()> {
        self.enqueue(Job::Flush)
    }
    pub fn reset(&self) -> R<()> {
        let mut s = lock(&self.queue.state);
        if s.closed {
            return Err(InvalidState);
        }
        s.token.0.store(true, Ordering::Release);
        s.token = Arc::new(Cancel(false.into()));
        s.configured = false;
        s.pending = 0;
        s.dequeue = false;
        s.events.clear();
        s.jobs.clear();
        s.jobs.push_back(Job::Reset);
        self.queue.wake.notify_one();
        Ok(())
    }
    pub fn poll(&self, room: bool) -> Option<Event> {
        let mut s = lock(&self.queue.state);
        if std::mem::take(&mut s.dequeue) {
            return Some(Event::Dequeue);
        }
        if !room && matches!(s.events.front(), Some(Event::Output(_))) {
            return None;
        }
        let event = s.events.pop_front();
        self.queue.wake.notify_one();
        event
    }
}

#[test]
fn native_workers_are_shared_and_released() {
    let threads = Arc::new(Threads::default());
    let budget: Arc<dyn Budget> = Arc::new(crate::tests::Pages::new(256));
    let a = threads.lease(&budget, 2);
    let b = threads.lease(&budget, 32);
    assert_eq!((a.count, b.count), (2, 2));
    assert_eq!(threads.lease(&budget, 4).count, 0);
    drop((a, b));
    assert_eq!(threads.lease(&budget, 32).count, MAX_WORKERS);
    assert_eq!(threads.lease(&budget, 1).count, 0);
    let limited: Arc<dyn Budget> = Arc::new(crate::tests::Pages::new(1));
    assert_eq!(threads.lease(&limited, 4).count, 0);
    assert_eq!(threads.0.load(Ordering::Acquire), 0);
}

impl Drop for Worker {
    fn drop(&mut self) {
        {
            let mut s = lock(&self.queue.state);
            s.closed = true;
            s.token.0.store(true, Ordering::Release);
            self.queue.wake.notify_one();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Queue {
    fn emit(&self, token: &Arc<Cancel>, event: Event) -> R<()> {
        let mut s = lock(&self.state);
        while s.events.len() >= 6 && !token.0.load(Ordering::Acquire) {
            s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
        }
        if token.0.load(Ordering::Acquire) {
            return Err(InvalidState);
        }
        s.events.push_back(event);
        Ok(())
    }

    fn run(&self) {
        let limit = std::thread::available_parallelism().map_or(1, usize::from);
        let mut codec: Option<Stream> = None;
        let mut headers = av1::Inspector::default();
        let mut cfg = Config::default();
        loop {
            let (job, token) = {
                let mut s = lock(&self.state);
                while s.jobs.is_empty() && !s.closed {
                    s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
                }
                if s.closed {
                    return;
                }
                let job = s.jobs.pop_front().unwrap();
                if matches!(job, Job::Decode(_)) {
                    s.pending -= 1;
                    s.dequeue = true
                }
                (job, s.token.clone())
            };
            let output = |e| self.emit(&token, e);
            let result = catch_unwind(AssertUnwindSafe(|| -> R<()> {
                match job {
                    Job::Reset => {
                        headers = av1::Inspector::default();
                        codec = None;
                    }
                    Job::Flush | Job::Configure(_) => {
                        headers = av1::Inspector::default();
                        if let Job::Configure(c) = job {
                            if let Some(mut old) = codec.take() {
                                old.drain(&output)?
                            }
                            cfg = c
                        } else {
                            // Keep the stream, its workers and its picture
                            // reservation for the key chunk that follows.
                            if let Some(stream) = codec.as_mut() {
                                stream.drain(&output)?;
                                stream.decoder.reset();
                            }
                            output(Event::Flushed)?
                        }
                    }
                    Job::Decode(input) => {
                        let (seq, key) = headers.inspect(&input.data)?;
                        if input.key && !key {
                            return Err(Data);
                        }
                        if let Some(seq) = seq {
                            if cfg.profile != seq.profile {
                                return Err(Unsupported);
                            }
                            if codec.as_ref().is_none_or(|s: &Stream| !s.fits(seq)) {
                                if !key {
                                    return Err(Data);
                                }
                                if let Some(mut old) = codec.take() {
                                    old.drain(&output)?
                                }
                                codec = Some(Stream::new(seq, cfg, self, limit, token.clone())?);
                            }
                        }
                        let stream = codec.as_mut().ok_or(Data)?;
                        stream.send(input, &output)?;
                        // A single submitted keyframe must produce output
                        // even when the game waits for it before submitting
                        // anything else. A second receive after NeedInput
                        // waits for delayed pictures without ending input.
                        if stream.parallel && lock(&self.state).jobs.is_empty() {
                            stream.receive(&output, false)?;
                            stream.receive(&output, false)?;
                        }
                    }
                }
                Ok(())
            }))
            .unwrap_or(Err(Encoding));
            if let Err(err) = result {
                let mut s = lock(&self.state);
                if !Arc::ptr_eq(&token, &s.token) {
                    continue;
                }
                s.jobs.clear();
                s.pending = 0;
                s.closed = true;
                s.events.push_back(Event::Failure(err));
                return;
            }
        }
    }
}

/// Frames the game still holds count against the picture reservation.
fn native(e: &rav1d_safe::Error) -> Error {
    match e {
        rav1d_safe::Error::OutOfMemory => Quota,
        rav1d_safe::Error::Other(why) if why == "native picture storage limit exceeded" => Quota,
        _ => Encoding,
    }
}

struct Stream {
    decoder: Decoder,
    // Drop the lease only after Decoder has joined its native workers.
    _lease: Lease,
    parallel: bool,
    pool: Arc<Charge>,
    seq: Sequence,
    cfg: Config,
}
impl Stream {
    fn fits(&self, s: Sequence) -> bool {
        self.seq.width >= s.width && self.seq.height >= s.height && self.seq.mono == s.mono
    }
    fn new(seq: Sequence, cfg: Config, queue: &Queue, limit: usize, stop: Arc<Cancel>) -> R<Self> {
        let budget = &queue.budget;
        // Padded reconstruction + eight references, film grain and pending
        // outputs. Reserve space for workspace separately from picture storage.
        let w = seq.width.next_multiple_of(128) as usize + 64;
        let h = seq.height.next_multiple_of(128) as usize;
        let planes = if seq.mono { 1 } else { 3 };
        let picture_bytes = (w * h * planes + 192) * 20;
        let pool = Arc::new(Charge::take(budget, picture_bytes + 8 * w * h + (8 << 20))?);
        let requested = match cfg.max_threads {
            0 => MAX_WORKERS,
            hint => hint as usize,
        };
        let lease = queue.workers.lease(budget, limit.min(requested));
        let parallel = lease.count > 1 && !cfg.low_latency;
        let mut settings = Settings::default();
        settings.threads = lease.count.max(1) as u32;
        settings.max_frame_delay = if parallel { 2 } else { 1 };
        settings.all_layers = false;
        settings.frame_size_limit = av1::PIXELS;
        settings.max_picture_bytes = Some(picture_bytes);
        let mut decoder = Decoder::with_settings(settings).map_err(|_| Encoding)?;
        decoder.set_stop(Some(stop));
        Ok(Self {
            decoder,
            _lease: lease,
            parallel,
            pool,
            seq,
            cfg,
        })
    }
    fn send(&mut self, input: Input, output: &impl Fn(Event) -> R<()>) -> R<()> {
        let _permit = input.permit;
        let mut packet = Packet::new(input.data)
            .map_err(|_| Data)?
            .with_timestamp(input.time)
            .with_duration(input.duration);
        loop {
            match self
                .decoder
                .send_packet(&mut packet)
                .map_err(|e| native(e.error()))?
            {
                SendStatus::Accepted => break,
                SendStatus::ReceivePending => {
                    self.receive(output, true)?;
                }
                _ => return Err(Encoding),
            }
        }
        self.receive(output, self.parallel)?;
        Ok(())
    }
    fn drain(&mut self, output: &impl Fn(Event) -> R<()>) -> R<()> {
        self.decoder.end_input();
        if !self.receive(output, false)? {
            return Err(Encoding);
        }
        Ok(())
    }
    fn receive(&mut self, output: &impl Fn(Event) -> R<()>, once: bool) -> R<bool> {
        loop {
            let f = match self.decoder.receive().map_err(|e| native(e.error()))? {
                ReceiveStatus::Frame(f) => f,
                ReceiveStatus::NeedInput => return Ok(false),
                ReceiveStatus::EndOfStream => return Ok(true),
                _ => return Err(Encoding),
            };
            if f.bit_depth() != 8
                || !av1::dimensions(f.width(), f.height())
                || !av1::sdr(f.raw_color_info().transfer_characteristics.into())
            {
                return Err(Unsupported);
            }
            output(Event::Output(Arc::new(Picture {
                raw: f,
                cfg: self.cfg,
                pool: self.pool.clone(),
            })))?;
            if once {
                return Ok(false);
            }
        }
    }
}
