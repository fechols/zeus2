//! The frame pipe has one consumer. The ranks have no common frame barrier.
//! Publish the most recent animation time to each rank. Only the cart's
//! selected presenter has to finish before the player takes the picture.
use super::*;
use std::sync::Condvar;

struct Frames {
    number: u64,
    time: f64,
    presenter: usize,
    completed: Vec<u64>,
    retired: Vec<bool>,
    started: Vec<bool>,
}
pub(super) struct Team {
    pub bus: turbo::Bus,
    frames: Mutex<Frames>,
    changed: Condvar,
    pub stopping: AtomicBool,
    pub cancel: zap::Cancellation,
}

impl Team {
    pub fn new(bus: turbo::Bus) -> Self {
        let n = bus.memories.len();
        Self {
            bus,
            frames: Mutex::new(Frames {
                number: 0,
                time: 0.,
                presenter: 0,
                completed: vec![0; n],
                retired: vec![false; n],
                started: vec![false; n],
            }),
            changed: Condvar::new(),
            stopping: AtomicBool::new(false),
            cancel: Default::default(),
        }
    }
    pub fn presenter(&self, id: usize) -> i32 {
        let mut frames = self.frames.lock().unwrap();
        if id >= frames.retired.len() || frames.retired[id] {
            return -2;
        }
        frames.presenter = id;
        self.changed.notify_all();
        0
    }
    pub fn wake(&self) {
        self.bus.interrupt();
        let _lock = self.frames.lock().unwrap();
        self.changed.notify_all();
    }
    pub fn launch(shared: &Arc<Shared>, pins: Vec<cores::Pin>) -> Result<()> {
        for (rank, pin) in pins.into_iter().enumerate() {
            let sh = shared.clone();
            std::thread::Builder::new()
                .name(format!("rank {rank}"))
                .stack_size(4 << 20)
                .spawn(move || {
                    let team = sh.team.as_ref().unwrap();
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cores::hold(pin)?;
                        team.run(&sh, rank)
                    }))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("rank panicked")));
                    if let Err(e) = outcome
                        && !e.is::<Closed>()
                    {
                        sh.fail(format!("rank {rank}: {e:#}"));
                    }
                    sh.sensors[rank].store(0, Relaxed);
                    if team.bus.retire(rank) {
                        sh.finish()
                    }
                    {
                        let mut frames = team.frames.lock().unwrap();
                        frames.retired[rank] = true;
                        team.changed.notify_all();
                    }
                })?;
        }
        let team = shared.team.as_ref().unwrap();
        let _ready = team
            .changed
            .wait_while(team.frames.lock().unwrap(), |f| !shared.done.load(Acquire) && f.started.iter().any(|r| !r))
            .unwrap();
        Ok(())
    }

    fn run(&self, sh: &Arc<Shared>, rank: usize) -> Result<()> {
        let (module, linker) = sh.program.get().unwrap();
        let mut cpu =
            linker.instantiate_with_memory(module, Cpu::new(sh, rank), None, None, Some(&self.bus.memories[rank]))?;
        startup(&mut cpu, module)?;
        self.frames.lock().unwrap().started[rank] = true;
        self.changed.notify_all();
        if let Err(e) = run(&mut cpu, module, "main")
            && !e.is::<Closed>()
        {
            return Err(e);
        }
        if module.export_type("__web_frame").is_none()
            || module.export_type("__web_active").is_some() && cpu.call::<_, i32>("__web_active", ())? == 0
        {
            return Ok(());
        }
        let mut seen = 0;
        loop {
            let (number, time, quit) = {
                let f = self.frames.lock().unwrap();
                let f = self.changed.wait_while(f, |f| f.number == seen).unwrap();
                (f.number, f.time, self.stopping.load(Acquire))
            };
            if quit || !sh.done.load(Acquire) {
                let r = cpu.call::<_, ()>("__web_frame", time);
                if let Err(e) = r
                    && !e.is::<Closed>()
                {
                    return if quit { Err(e).context("closing the game") } else { Err(e) };
                }
            }
            if quit {
                return shutdown(&mut cpu, module);
            }
            seen = number;
            self.frames.lock().unwrap().completed[rank] = seen;
            self.changed.notify_all();
        }
    }

    pub fn dispatch(&self, shared: &Shared, elapsed: f64, quit: bool) {
        let mut f = self.frames.lock().unwrap();
        f.number += 1;
        f.time = elapsed;
        if quit {
            self.stopping.store(true, Release);
            self.bus.interrupt();
        }
        self.changed.notify_all();
        let waiting = |f: &mut Frames| {
            !shared.done.load(Acquire) && !f.retired[f.presenter] && f.completed[f.presenter] < f.number
        };
        if quit {
            // Give every rank the save event. The broker's deadline is
            // still authoritative for an uncooperative guest.
            let (_f, result) = self
                .changed
                .wait_timeout_while(f, std::time::Duration::from_millis(ipc::QUIT_GRACE_MS - 200), |f| {
                    f.retired.iter().any(|r| !r)
                })
                .unwrap();
            if result.timed_out() {
                self.cancel.cancel();
                shared
                    .fault
                    .lock()
                    .unwrap()
                    .get_or_insert("Turbo shutdown timed out".into());
            }
        } else {
            drop(self.changed.wait_while(f, waiting).unwrap());
        }
    }
}
