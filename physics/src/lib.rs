//! Native Rapier devices. The solver is owned by the worker (or, for a
//! deterministic machine, by the console scheduler). Only immutable samples,
//! completion tickets and a bounded input queue cross that boundary.
use abi::{
    BodyState, Command, Contact, Event, Frame, Line, Particle, ResultRecord, flag, kind, op, status,
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
pub use zeus_physics_abi as abi;

mod d2;
mod d3;
mod scheduler;
#[cfg(test)]
mod tests;
pub use scheduler::{Dimension, Engine, Memory};
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
pub trait Host: Send + Sync + 'static {
    fn clock(&self) -> u64;
    fn reserve(&self, _pages: u64) -> bool {
        true
    }
    fn release(&self, _pages: u64) {}
    fn paused(&self) -> bool {
        false
    }
    fn start(&self) {}
    fn process(
        &self,
        owner: usize,
        function: u64,
        userdata: u64,
        scratch: u64,
        contact: &mut Contact,
    ) -> bool;
}
// Keep reservations with the allocations so freeing a ticket while a job is
// running, or a snapshot while a restore is queued, cannot refund RAM early.
pub(crate) struct Charge {
    host: Arc<dyn Host>,
    pages: u64,
}
impl Charge {
    fn new(host: &Arc<dyn Host>, bytes: usize) -> Result<Self, u32> {
        let mut c = Self {
            host: host.clone(),
            pages: 0,
        };
        c.grow(bytes)?;
        Ok(c)
    }
    fn shrink(&mut self, bytes: usize) {
        let pages = (bytes as u64).div_ceil(65536);
        if pages < self.pages {
            self.host.release(self.pages - pages);
            self.pages = pages;
        }
    }
    fn grow(&mut self, bytes: usize) -> Result<(), u32> {
        let pages = (bytes as u64).div_ceil(65536);
        if pages > self.pages {
            if !self.host.reserve(pages - self.pages) {
                return Err(status::MEMORY);
            }
            self.pages = pages;
        }
        Ok(())
    }
}
impl Drop for Charge {
    fn drop(&mut self) {
        self.host.release(self.pages);
    }
}
#[derive(Clone, Copy)]
struct Hook {
    owner: usize,
    function: u64,
    userdata: u64,
    scratch: u64,
}
struct Hooks<'a> {
    host: &'a dyn Host,
    hook: Option<Hook>,
    failed: AtomicBool,
}
impl Hooks<'_> {
    fn invoke(&self, c: &mut Contact) {
        if let Some(h) = self.hook {
            if self.failed.load(Ordering::Relaxed) {
                return;
            }
            let before = *c;
            if !self
                .host
                .process(h.owner, h.function, h.userdata, h.scratch, c)
                || c.accept > 2
                || !c
                    .tangent
                    .into_iter()
                    .chain([c.friction, c.restitution])
                    .all(|x| x.is_finite())
            {
                *c = before;
                self.failed.store(true, Ordering::Relaxed);
            }
        }
    }
}

#[derive(Default)]
struct Published {
    info: Frame,
    bodies: Vec<BodyState>,
    particles: Vec<Particle>,
    lines: Vec<Line>,
}
#[derive(Default)]
struct Events {
    queue: VecDeque<Event>,
    lost: u32,
}
struct Recorder<'a> {
    tick: u64,
    events: &'a Mutex<Events>,
}
impl Recorder<'_> {
    fn push(&self, kind: u32, a: u32, b: u32, flags: u32, value: [f32; 4]) {
        let mut e = lock(self.events);
        if e.queue.len() >= abi::MAX_EVENTS {
            e.lost = e.lost.saturating_add(1);
            return;
        }
        e.queue.push_back(Event {
            tick: self.tick,
            kind,
            a,
            b,
            flags,
            value,
        });
    }
}
trait Saved: Send + Sync {
    fn load(&self) -> Result<Box<dyn Simulation>, u32>;
    fn world_bytes(&self) -> usize;
    fn bytes(&self) -> usize;
}
trait Simulation: Send {
    fn command(
        &mut self,
        c: &Command,
        data: &[f32],
        events: &Recorder,
        dt: f32,
        budget: &mut Charge,
    ) -> Result<ResultRecord, u32>;
    fn step(&mut self, dt: f32, detect: bool, events: &Recorder, hooks: &Hooks);
    fn publish(&mut self, outgoing: &mut Published, previous: &Published);
    fn save(&self) -> Result<Box<dyn Saved>, u32>;
}
