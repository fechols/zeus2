//! Asynchronous physics. Submit borrowed commands, then poll the ticket or
//! wait from a simulation thread. Display code reads completed frames.
mod abi;
use crate::sys;
pub use crate::sys::{
    ZP_MAX_COMMANDS as MAX_COMMANDS, ZP_MAX_FLOATS as MAX_FLOATS, ZP_MAX_STEPS as MAX_STEPS,
    ZpBodyState as BodyState, ZpCommand as Command, ZpContact as Contact, ZpEvent as Event,
    ZpFrame as Frame, ZpLine as Line, ZpParticle as Particle, ZpResultRecord as ResultRecord,
};
pub use abi::*;
use core::ffi::c_void;

pub type Result<T> = core::result::Result<T, u32>;
pub type Hook = unsafe extern "C" fn(*mut Contact, *mut c_void);
fn invoke<const D: u32>(f: u32, args: &[u64]) -> Result<u32> {
    let r = unsafe { sys::zeusPhysicsCall(D, f, args.as_ptr(), args.len() as u32) };
    if r >> 32 == 0 {
        Ok(r as u32)
    } else {
        Err((r >> 32) as u32)
    }
}
pub struct World<const D: u32>(u32);
pub struct Ticket<const D: u32>(u32);

impl<const D: u32> Ticket<D> {
    pub fn poll(&self) -> Result<bool> {
        match invoke::<D>(call::POLL, &[self.0 as u64])? {
            status::OK => Ok(true),
            status::PENDING => Ok(false),
            e => Err(e),
        }
    }
    pub fn wait(&self) -> Result<()> {
        match unsafe { sys::zeusPhysicsWait(D, self.0) } {
            status::OK => Ok(()),
            e => Err(e),
        }
    }
    pub fn results(&self, out: &mut [ResultRecord]) -> Result<usize> {
        invoke::<D>(
            call::RESULTS,
            &[self.0 as u64, out.as_mut_ptr() as u64, out.len() as u64],
        )
        .map(|n| n as usize)
    }
    /// Fork a completed capture as a new paused world.
    pub fn restore(&self) -> Result<World<D>> {
        invoke::<D>(call::RESTORE, &[self.0 as u64]).map(World)
    }
}
/// Awaiting a ticket transfers ownership through the Zeus event loop.
/// The returned ticket holds the results (or captured snapshot) until drop.
impl<const D: u32> IntoFuture for Ticket<D> {
    type Output = crate::Result<Self>;
    type IntoFuture = crate::Promise<Self>;
    fn into_future(self) -> Self::IntoFuture {
        let ticket = core::mem::ManuallyDrop::new(self);
        let p = unsafe { sys::zeusPhysicsPromise(D, ticket.0) };
        crate::Promise::wrap(p, |p| {
            let id = unsafe { sys::zeusPhysicsTakeTicket(p, D) };
            if id == 0 {
                Err(crate::Error(sys::WEB_INVALID))
            } else {
                Ok(Self(id))
            }
        })
    }
}
impl<const D: u32> Drop for Ticket<D> {
    fn drop(&mut self) {
        let _ = invoke::<D>(call::RELEASE, &[self.0 as u64]);
    }
}
impl<const D: u32> Drop for World<D> {
    fn drop(&mut self) {
        let _ = invoke::<D>(call::FREE, &[self.0 as u64]);
    }
}
impl<const D: u32> World<D> {
    pub fn new() -> Result<Self> {
        invoke::<D>(call::NEW, &[]).map(Self)
    }
    pub fn submit(&self, commands: &[Command], data: &[f32], ticks: u32) -> Result<Ticket<D>> {
        invoke::<D>(
            call::SUBMIT,
            &[
                self.0 as u64,
                commands.as_ptr() as u64,
                commands.len() as u64,
                data.as_ptr() as u64,
                data.len() as u64,
                ticks as u64,
            ],
        )
        .map(Ticket)
    }
    pub fn run(&self, hz: u32) -> Result<Ticket<D>> {
        self.submit(
            &[Command {
                op: if hz == 0 { op::PAUSE } else { op::RUN },
                a: hz,
                ..Default::default()
            }],
            &[],
            0,
        )
    }
    pub fn step(&self) -> Result<Ticket<D>> {
        self.ticks(1)
    }
    pub fn pause(&self) -> Result<Ticket<D>> {
        self.run(0)
    }
    pub fn flush(&self) -> Result<Ticket<D>> {
        self.ticks(0)
    }
    pub fn ticks(&self, ticks: u32) -> Result<Ticket<D>> {
        self.submit(&[], &[], ticks)
    }
    pub fn capture(&self) -> Result<Ticket<D>> {
        invoke::<D>(call::CAPTURE, &[self.0 as u64]).map(Ticket)
    }
    /// # Safety
    /// Callback data must remain valid until the unregister job completes,
    /// and be synchronized with the worklet. Never wait in the callback.
    pub unsafe fn hook(&self, callback: Option<Hook>, arg: *mut c_void) -> Result<Ticket<D>> {
        let t = unsafe { sys::zeusPhysicsSetHook(D, self.0, callback, arg) };
        if t == 0 {
            Err(unsafe { sys::zeusPhysicsStatus() })
        } else {
            Ok(Ticket(t))
        }
    }
    fn samples<T>(&self, f: u32, out: &mut [T]) -> Result<(Frame, usize)> {
        let mut frame = Frame::default();
        let n = invoke::<D>(
            f,
            &[
                self.0 as u64,
                &raw mut frame as u64,
                out.as_mut_ptr() as u64,
                out.len() as u64,
            ],
        )?;
        Ok((frame, n as usize))
    }
    pub fn read(&self, out: &mut [BodyState]) -> Result<(Frame, usize)> {
        self.samples(call::READ, out)
    }
    pub fn particles(&self, out: &mut [Particle]) -> Result<(Frame, usize)> {
        self.samples(call::PARTICLES, out)
    }
    pub fn lines(&self, out: &mut [Line]) -> Result<(Frame, usize)> {
        self.samples(call::LINES, out)
    }
    pub fn events(&self, out: &mut [Event]) -> Result<usize> {
        invoke::<D>(
            call::EVENTS,
            &[self.0 as u64, out.as_mut_ptr() as u64, out.len() as u64],
        )
        .map(|n| n as usize)
    }
    pub fn interpolate(s: &BodyState, alpha: f32) -> ([f32; 4], [f32; 4]) {
        let (mut p, mut q) = ([0.; 4], [0.; 4]);
        unsafe {
            sys::zeusPhysicsInterpolate(D, s, alpha, p.as_mut_ptr(), q.as_mut_ptr());
        }
        (p, q)
    }
}

macro_rules! dimension {
    ($name:ident,$n:literal) => {
        pub mod $name {
            pub use super::{
                BodyState, Command, Contact, Event, Frame, Hook, Line, MAX_COMMANDS, MAX_FLOATS,
                MAX_STEPS, Particle, ResultRecord, call, flag, kind, op, status,
            };
            pub type World = super::World<$n>;
            pub type Ticket = super::Ticket<$n>;
        }
    };
}
dimension!(rapier2d, 2);
dimension!(rapier3d, 3);
