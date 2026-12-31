//! XPC owns the process lifetime. Only authenticated peers exchange
//! descriptors and IOSurfaces. No global service or surface names.
use std::{ffi::c_void, io, path::Path, ptr::NonNull, thread, time::Duration};
use zeus_gpu::share::{Owned, SLOTS};

pub type Worker = extern "C" fn(bool, *const i32, usize) -> i32;
unsafe extern "C" {
    fn zeus_role() -> i32;
    fn zeus_service(worker: Worker, inspect: bool) -> !;
    fn zeus_start(handles: *const usize, count: usize, inspect: bool, limit: u64) -> *mut c_void;
    fn zeus_status(job: *mut c_void) -> i32;
    fn zeus_stop(job: *mut c_void);
    fn zeus_close(job: *mut c_void);
    fn zeus_send(job: *mut c_void, generation: u64, rights: *const u32) -> i32;
    fn zeus_receive(generation: u64, rights: *mut u32) -> i32;
}

pub fn role(worker: Worker) -> i32 {
    // SAFETY: invoked once on the main thread, before processing arguments.
    unsafe {
        match zeus_role() {
            n @ (3 | 4) => zeus_service(worker, n == 3),
            n => n,
        }
    }
}

const _: () = assert!(SLOTS == 4);

fn check(code: i32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code))
    }
}

pub struct Receiver;
impl Receiver {
    pub fn receive(&self, generation: u64) -> io::Result<[Owned; SLOTS]> {
        let mut names = [0; SLOTS];
        // SAFETY: the service returns exactly four owned send rights on success.
        unsafe {
            check(zeus_receive(generation, names.as_mut_ptr()))?;
            Ok(names.map(|n| Owned::from_port(n).expect("validated IOSurface send right")))
        }
    }
}

pub struct Process(NonNull<c_void>);
// SAFETY: the retained job owns a thread-safe XPC connection and an atomic status.
unsafe impl Send for Process {}
impl Process {
    pub fn kill(&mut self) -> io::Result<()> {
        unsafe { zeus_stop(self.0.as_ptr()) };
        Ok(())
    }
    pub fn try_wait(&mut self) -> io::Result<Option<i32>> {
        let n = unsafe { zeus_status(self.0.as_ptr()) };
        Ok((n >= 0).then_some(n))
    }
    pub fn wait(&mut self) -> io::Result<i32> {
        loop {
            if let Some(status) = self.try_wait()? {
                return Ok(status);
            }
            thread::sleep(Duration::from_millis(2));
        }
    }
    pub fn send(&self, rights: &[Owned; SLOTS], generation: u64) -> io::Result<()> {
        let names = rights.each_ref().map(Owned::port);
        // SAFETY: IOSurface takes its own reference during this call.
        check(unsafe { zeus_send(self.0.as_ptr(), generation, names.as_ptr()) })
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        unsafe { zeus_close(self.0.as_ptr()) };
    }
}

pub fn spawn(_: &Path, handles: &[usize], inspect: bool) -> io::Result<Process> {
    // SAFETY: XPC copies the descriptor list before returning a retained job.
    NonNull::new(unsafe {
        zeus_start(
            handles.as_ptr(),
            handles.len(),
            inspect,
            *super::MEMORY_LIMIT,
        )
    })
    .map(Process)
    .ok_or_else(|| io::Error::other("cannot start authenticated Zeus XPC service"))
}
