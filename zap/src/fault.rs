//! Turn a fault at a known wasm32 load/store into the same return path
//! used by an explicit bounds check. The handler only changes the saved
//! instruction pointer or commits an in-bounds sparse page and retries.
//! No Rust unwinding, locks or heap allocation on a fault.
use anyhow::{Result, bail, ensure};
use std::ptr::null_mut;
use std::sync::{
    OnceLock,
    atomic::{AtomicPtr, AtomicUsize, Ordering::SeqCst},
};

// A zero-extended index, plus an immediate and the full access width,
// fits in this reservation. Larger immediates retain an explicit check.
pub const GUARD: u64 = 64 << 20;
pub const RESERVE: usize = (1usize << 32) + GUARD as usize;

/// One entry per active native invocation, including suspended fibers.
/// A fiber can resume on a different thread, so match by VM register
/// instead of relying on the current thread's TLS.
pub struct Active {
    pub vm: usize,
    pub memory: Option<crate::SharedMemory>,
    pub base: usize,
    pub code: usize,
    pub sites: *const [(u32, u32)],
}

static ACTIVE: [AtomicPtr<Active>; 2048] = [const { AtomicPtr::new(null_mut()) }; 2048];
static READERS: AtomicUsize = AtomicUsize::new(0);
static INSTALLED: OnceLock<bool> = OnceLock::new();

pub struct Registration<'a> {
    slot: &'static AtomicPtr<Active>,
    _active: &'a Active,
}

impl Active {
    /// SAFETY: sites must stay immutable and alive until the returned
    /// registration drops. All fields must belong to the same invocation.
    pub unsafe fn register(&self) -> Result<Registration<'_>> {
        ensure!(
            *INSTALLED.get_or_init(platform::install),
            "cannot install wasm32 fault handler"
        );
        for slot in &ACTIVE {
            if slot.load(SeqCst).is_null()
                && slot
                    .compare_exchange(
                        null_mut(),
                        std::ptr::from_ref(self).cast_mut(),
                        SeqCst,
                        SeqCst,
                    )
                    .is_ok()
            {
                return Ok(Registration {
                    slot,
                    _active: self,
                });
            }
        }
        bail!("too many active Zap calls")
    }
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        // A handler that observed the old pointer must have incremented
        // READERS before our store in the sequentially consistent order.
        self.slot.store(null_mut(), SeqCst);
        while READERS.load(SeqCst) != 0 {
            std::hint::spin_loop();
        }
    }
}

fn lookup(vm: usize, pc: usize, address: usize) -> Option<usize> {
    READERS.fetch_add(1, SeqCst);
    let mut landing = None;
    for slot in &ACTIVE {
        let ptr = slot.load(SeqCst);
        if ptr.is_null() {
            continue;
        }
        // SAFETY: the registration pins this record and the sorted site
        // table until all concurrent readers have left.
        let active = unsafe { &*ptr };
        if active.vm != vm || address.wrapping_sub(active.base) >= RESERVE {
            continue;
        }
        let offset = pc.wrapping_sub(active.code);
        if offset > u32::MAX as usize {
            continue;
        }
        let sites = unsafe { &*active.sites };
        if let Ok(i) = sites.binary_search_by_key(&(offset as u32), |s| s.0) {
            // The registered invocation keeps its memory alive through
            // the last reader. A valid first touch retries this exact PC.
            let retry = active
                .memory
                .as_ref()
                .is_some_and(|m| m.fault_in(address - active.base));
            landing = Some(if retry {
                pc
            } else {
                active.code.wrapping_add(sites[i].1 as usize)
            });
            break;
        }
    }
    READERS.fetch_sub(1, SeqCst);
    landing
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::{
        Foundation::EXCEPTION_ACCESS_VIOLATION, System::Diagnostics::Debug::*,
    };

    pub fn install() -> bool {
        // SAFETY: the handler remains resident for the process lifetime.
        !unsafe { AddVectoredExceptionHandler(1, Some(handle)) }.is_null()
    }
    unsafe extern "system" fn handle(p: *mut EXCEPTION_POINTERS) -> i32 {
        // SAFETY: Windows passes a live exception record and mutable context.
        let (r, c) = unsafe { (&*(*p).ExceptionRecord, &mut *(*p).ContextRecord) };
        if r.ExceptionCode == EXCEPTION_ACCESS_VIOLATION
            && r.NumberParameters >= 2
            && r.ExceptionInformation[0] <= 1
            && let Some(landing) =
                super::lookup(c.Rbp as usize, c.Rip as usize, r.ExceptionInformation[1])
        {
            c.Rip = landing as u64;
            return EXCEPTION_CONTINUE_EXECUTION;
        }
        EXCEPTION_CONTINUE_SEARCH
    }
}

#[cfg(unix)]
mod platform {
    use libc::{SA_ONSTACK, SA_SIGINFO, SIGSEGV, c_void, sigaction, siginfo_t};
    use std::{mem, ptr, sync::OnceLock};
    static PREVIOUS: OnceLock<sigaction> = OnceLock::new();

    #[cfg(target_os = "macos")]
    static PREVIOUS_BUS: OnceLock<sigaction> = OnceLock::new();

    pub fn install() -> bool {
        #[cfg(target_os = "macos")]
        if !install_for(libc::SIGBUS, &PREVIOUS_BUS) {
            return false;
        }
        install_for(SIGSEGV, &PREVIOUS)
    }

    fn install_for(sig: i32, previous: &OnceLock<sigaction>) -> bool {
        // Publish the old disposition before the new one is reachable.
        // Use an alternate stack when the embedding thread provides one.
        unsafe {
            let mut old: sigaction = mem::zeroed();
            if sigaction(sig, ptr::null(), &mut old) != 0 {
                return false;
            }
            let mut action: sigaction = mem::zeroed();
            action.sa_mask = old.sa_mask;
            action.sa_flags = SA_SIGINFO | SA_ONSTACK | (old.sa_flags & libc::SA_RESTART);
            action.sa_sigaction = handle as *const () as usize;
            previous.set(old).is_ok() && sigaction(sig, &action, ptr::null_mut()) == 0
        }
    }
    unsafe extern "C" fn handle(sig: i32, info: *mut siginfo_t, ctx: *mut c_void) {
        // SAFETY: SA_SIGINFO supplies both records. Only hardware protection
        // faults at the registered instructions are ours.
        unsafe {
            #[cfg(target_os = "macos")]
            if (*info).si_code > 0 {
                unsafe extern "C" {
                    fn zap_fault_pc(ctx: *mut c_void, vm: &mut usize) -> *mut u64;
                }
                let mut vm = 0;
                let pc = zap_fault_pc(ctx, &mut vm);
                if let Some(landing) = super::lookup(vm, *pc as usize, (*info).si_addr() as usize) {
                    *pc = landing as u64;
                    return;
                }
            }
            #[cfg(target_os = "linux")]
            if sig == SIGSEGV && (*info).si_code == 2 {
                // SEGV_ACCERR
                let regs = &mut (*ctx.cast::<libc::ucontext_t>()).uc_mcontext;
                #[cfg(target_arch = "aarch64")]
                let (vm, pc) = (regs.regs[20] as usize, &mut regs.pc);
                #[cfg(target_arch = "x86_64")]
                let (vm, pc) = (
                    regs.gregs[libc::REG_RBP as usize] as usize,
                    &mut regs.gregs[libc::REG_RIP as usize],
                );
                if let Some(landing) = super::lookup(vm, *pc as usize, (*info).si_addr() as usize) {
                    *pc = landing as _;
                    return;
                }
            }
            // Preserve the host's handler, including Rust's stack-overflow
            // handler. A synchronous default fault is retried with SIG_DFL.
            let previous = &PREVIOUS;
            #[cfg(target_os = "macos")]
            let previous = if sig == libc::SIGBUS { &PREVIOUS_BUS } else { previous };
            let Some(old) = previous.get() else {
                return;
            };
            match old.sa_sigaction {
                libc::SIG_DFL => {
                    sigaction(sig, old, ptr::null_mut());
                    libc::raise(sig);
                }
                libc::SIG_IGN => {}
                f if old.sa_flags & SA_SIGINFO != 0 => {
                    let callback: unsafe extern "C" fn(i32, *mut siginfo_t, *mut c_void) =
                        mem::transmute(f);
                    callback(sig, info, ctx);
                }
                f => {
                    let callback: unsafe extern "C" fn(i32) = mem::transmute(f);
                    callback(sig);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrelated_faults_are_left_to_the_host() {
        let sites = [(10, 90), (20, 90)];
        let call = Active {
            vm: 7,
            memory: None,
            base: 0x10000,
            code: 0x8000,
            sites: &sites,
        };
        {
            // SAFETY: the test's synthetic VM and immutable site table
            // remain in scope for the duration of the registration.
            let _registration = unsafe { call.register().unwrap() };
            assert_eq!(
                lookup(7, call.code + 10, call.base + RESERVE - 1),
                Some(call.code + 90)
            );
            assert_eq!(lookup(7, call.code + 10, call.base + RESERVE), None);
            assert_eq!(lookup(7, call.code + 20, call.base - 1), None);
            assert_eq!(lookup(7, call.code + 11, call.base), None);
            assert_eq!(lookup(8, call.code + 10, call.base), None);
        }
        assert_eq!(lookup(7, call.code + 10, call.base), None);
    }
}
