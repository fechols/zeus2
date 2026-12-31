//! One lazy solver for this cartridge. The solver has no access to V8 or
//! guest pointers. Only a restricted worklet can service a contact request.
use super::*;
use std::{
    collections::HashMap,
    sync::{Condvar, Weak},
    time::Duration,
};
use zeus_physics::{
    Dimension, Engine, Host,
    abi::{Contact, call, status},
};

pub(crate) const HOOK: u64 = u64::MAX - 1;

#[derive(Clone, Copy)]
pub(crate) struct Request {
    function: u64,
    userdata: u64,
    scratch: u64,
    pub contact: Contact,
}

#[derive(Default)]
struct Exchange {
    request: Option<Request>,
    reply: Option<Contact>,
    handle: Weak<v8::IsolateHandle>,
    closed: bool,
}
#[derive(Default)]
pub(crate) struct Port {
    exchange: Mutex<Exchange>,
    changed: Condvar,
}
impl Port {
    pub fn bind(&self, handle: &Arc<v8::IsolateHandle>) -> Result<()> {
        let mut state = self.exchange.lock().unwrap();
        ensure!(!state.closed, "physics worklet closed");
        state.handle = Arc::downgrade(handle);
        Ok(())
    }
    pub fn close(&self) {
        let mut state = self.exchange.lock().unwrap();
        if !state.closed {
            state.closed = true;
            if let Some(h) = state.handle.upgrade() {
                h.terminate_execution();
            }
            self.changed.notify_all();
        }
    }
    // The only thread that submits here is the physics thread. A callback
    // cannot wait for a frame or stall the other worlds indefinitely.
    fn invoke(&self, request: Request) -> Option<Contact> {
        let mut state = self.exchange.lock().unwrap();
        if state.closed {
            return None;
        }
        state.request = Some(request);
        self.changed.notify_one();
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, Duration::from_millis(100), |s| {
                !s.closed && s.reply.is_none()
            })
            .unwrap();
        if let Some(c) = state.reply.take() {
            return Some(c);
        }
        drop(state);
        self.close();
        None
    }
    pub fn receive(&self, reply: Option<Contact>) -> Option<Request> {
        let mut state = self.exchange.lock().unwrap();
        if let Some(c) = reply {
            state.reply = Some(c);
            self.changed.notify_one();
        }
        let mut state = self
            .changed
            .wait_while(state, |s| !s.closed && s.request.is_none())
            .unwrap();
        if state.closed {
            None
        } else {
            state.request.take()
        }
    }
}

struct Clock {
    start: Instant,
    paused: Option<Instant>,
}
struct PhysicsHost {
    clock: Mutex<Clock>,
    budget: Arc<Budget>,
    ports: Mutex<HashMap<(usize, u64), Arc<Port>>>,
    js: AtomicBool,
    #[cfg(target_os = "linux")]
    affinity: Box<dyn Fn() + Send + Sync>,
}
impl Host for PhysicsHost {
    fn start(&self) {
        #[cfg(target_os = "linux")]
        (self.affinity)();
    }
    fn reserve(&self, pages: u64) -> bool {
        self.budget.take(pages)
    }
    fn release(&self, pages: u64) {
        self.budget.give(pages)
    }
    fn clock(&self) -> u64 {
        let clock = self.clock.lock().unwrap();
        clock
            .paused
            .unwrap_or_else(Instant::now)
            .duration_since(clock.start)
            .as_micros() as u64
    }
    fn paused(&self) -> bool {
        self.clock.lock().unwrap().paused.is_some()
    }
    fn process(
        &self,
        owner: usize,
        function: u64,
        userdata: u64,
        scratch: u64,
        contact: &mut Contact,
    ) -> bool {
        let key = if self.js.load(Acquire) { function } else { 0 };
        let port = self.ports.lock().unwrap().get(&(owner, key)).cloned();
        let req = Request {
            function,
            userdata,
            scratch,
            contact: *contact,
        };
        if let Some(reply) = port.and_then(|p| p.invoke(req)) {
            *contact = reply;
            true
        } else {
            false
        }
    }
}
pub(crate) struct Device {
    engine: Engine,
    context: Arc<PhysicsHost>,
    next: AtomicUsize,
    stopped: AtomicBool,
}
impl Device {
    pub fn new(budget: Arc<Budget>) -> Self {
        let context = Arc::new(PhysicsHost {
            clock: Mutex::new(Clock {
                start: Instant::now(),
                paused: None,
            }),
            budget,
            ports: Default::default(),
            js: Default::default(),
            #[cfg(target_os = "linux")]
            affinity: Box::new(cores::game_affinity()),
        });
        Self {
            engine: Engine::new(context.clone(), false),
            context,
            next: AtomicUsize::new(1 << 16),
            stopped: Default::default(),
        }
    }
    pub fn worker_owner(&self) -> Result<usize> {
        self.next
            .try_update(Relaxed, Relaxed, |n| n.checked_add(1))
            .map_err(|_| anyhow::anyhow!("too many physics owners"))
    }
    pub fn pause(&self, paused: bool) {
        let mut clock = self.context.clock.lock().unwrap();
        if paused == clock.paused.is_some() {
            return;
        }
        if paused {
            clock.paused = Some(Instant::now());
        } else if let Some(t) = clock.paused.take() {
            clock.start += t.elapsed();
        }
        drop(clock);
        self.engine.wake();
    }
    fn port(&self, owner: usize, key: u64) -> Option<Arc<Port>> {
        self.context
            .ports
            .lock()
            .unwrap()
            .get(&(owner, key))
            .cloned()
    }
    fn register(&self, owner: usize, key: u64) -> Option<Arc<Port>> {
        let mut ports = self.context.ports.lock().unwrap();
        if self.stopped.load(Acquire) || ports.contains_key(&(owner, key)) {
            return None;
        }
        let p = Arc::new(Port::default());
        ports.insert((owner, key), p.clone());
        Some(p)
    }
    pub fn bind_hook(&self, owner: usize, key: u64, h: &Arc<v8::IsolateHandle>) -> Result<()> {
        self.port(owner, key).context("missing worklet")?.bind(h)
    }
    pub fn close_hook(&self, owner: usize, key: u64) {
        if let Some(p) = self.context.ports.lock().unwrap().remove(&(owner, key)) {
            p.close();
        }
    }
    pub fn close_owner(&self, owner: usize) {
        self.context.ports.lock().unwrap().retain(|&(o, _), p| {
            if o == owner {
                p.close();
            }
            o != owner
        });
        self.engine.close_owner(owner);
    }
    pub fn stop(&self) {
        if self.stopped.swap(true, AcqRel) {
            return;
        }
        for (_, p) in self.context.ports.lock().unwrap().drain() {
            p.close();
        }
        self.engine.stop();
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Guest<'a>(&'a SharedMemory, usize);
impl zeus_physics::Memory for Guest<'_> {
    fn owner(&self) -> usize {
        self.1
    }
    fn read(&self, at: u64, len: usize) -> Option<Vec<u8>> {
        self.0.snapshot(at, len).ok()
    }
    fn write(&self, at: u64, b: &[u8]) -> bool {
        self.0.write(at, b).is_ok()
    }
}
pub(crate) fn call(c: &mut Call<'_>, a: &[u64], dim: Dimension) -> Result<u64> {
    let run = || -> std::result::Result<u32, u32> {
        let cpu = &c.data;
        if cpu.worklet != 0 && cpu.helper || cpu.physics.stopped.load(Acquire) {
            return Err(status::CLOSED);
        }
        let n = a[2] as usize;
        if n > 6 {
            return Err(status::INVALID);
        }
        let mut words = [0u64; 6];
        let args = &mut words[..n];
        if n != 0 {
            c.memory
                .read(a[1], bytemuck::cast_slice_mut(args))
                .map_err(|_| status::MEMORY)?;
        }
        let owner = cpu.physics_owner;
        if a[0] == call::HOOK as u64 && n == 4 && args[1] != 0 {
            let key = if cpu.game.manifest.kind == zeus_cart::Kind::Js {
                args[1]
            } else {
                0
            };
            if cpu.physics.port(owner, key).is_none() {
                return Err(status::HOOK_FAILED);
            }
        }
        cpu.physics
            .engine
            .call(dim, &Guest(c.memory, owner), a[0] as u32, args)
    };
    Ok(run().map_or_else(|e| (e as u64) << 32, u64::from))
}

pub(crate) fn next(c: &mut Call<'_>, _: &[u64]) -> Result<u64> {
    let cpu = &mut c.data;
    if cpu.game.manifest.kind == zeus_cart::Kind::Js
        || cpu.helper
        || cpu.worklet != 0
        || cpu.physics.register(cpu.rank, 0).is_none()
    {
        return Ok(0);
    }
    cpu.worklet = HOOK;
    Ok(1)
}
pub(crate) fn wait(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let cpu = &mut c.data;
    ensure!(cpu.helper && cpu.worklet == HOOK, "outside physics worklet");
    let Some(port) = cpu.physics.port(cpu.rank, 0) else {
        return Ok(0);
    };
    let reply = if a[0] == 1 {
        let mut contact = Contact::default();
        c.memory.read(
            cpu.physics_scratch.take().context("unexpected response")?,
            bytemuck::bytes_of_mut(&mut contact),
        )?;
        Some(contact)
    } else {
        ensure!(cpu.physics_scratch.is_none(), "missing response");
        None
    };
    let Some(r) = port.receive(reply) else {
        return Ok(0);
    };
    cpu.physics_scratch = Some(r.scratch);
    c.memory.write(r.scratch, bytemuck::bytes_of(&r.contact))?;
    c.memory.write(
        a[1],
        bytemuck::cast_slice(&[r.function, r.scratch, r.userdata]),
    )?;
    Ok(1)
}

pub(crate) fn module(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let cpu = &c.data;
    if cpu.game.manifest.kind != zeus_cart::Kind::Js || cpu.worklet != 0 {
        return Ok(0);
    }
    let name = web::text(c, a[0], a[1])?;
    let Some(index) = cpu
        .game
        .manifest
        .physics_worklets
        .iter()
        .position(|s| s == &name)
    else {
        return Ok(0);
    };
    let key = index as u64 + 1;
    let owner = cpu.physics_owner;
    if cpu.physics.port(owner, key).is_some() {
        return Ok(key);
    }
    let source = cpu.game.file(&name)?;
    if cpu
        .live
        .try_update(AcqRel, Acquire, |n| (n < 64).then_some(n + 1))
        .is_err()
    {
        return Ok(0);
    }
    let Some(port) = cpu.physics.register(owner, key) else {
        cpu.live.fetch_sub(1, AcqRel);
        return Ok(0);
    };
    cpu.physics.context.js.store(true, Release);
    let sh = cpu.shared.clone();
    let created = std::thread::Builder::new()
        .name("physics-hook".into())
        .stack_size(4 << 20)
        .spawn(move || {
            let _end = Ended(&sh);
            if let Err(e) = engine::contact_worklet(&sh, &port, &source) {
                eprintln!("Physics worklet {name}: {e:#}");
            }
            port.close();
        });
    if created.is_err() {
        cpu.physics.close_hook(owner, key);
        cpu.live.fetch_sub(1, AcqRel);
        return Ok(0);
    }
    Ok(key)
}
