//! The launcher supplies only pipes and a read-only image. Build an empty
//! mount tree for the driver and drop namespace privileges before parsing.
use libc::*;
use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::{
    io::{AsRawFd, FromRawFd, OwnedFd},
    process::{CommandExt, ExitStatusExt},
};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::ptr::null;

pub struct Process(Child);
impl Process {
    /// A descriptor of the game's process, as one of this process's.
    pub fn adopt(&self, fd: u64) -> io::Result<u64> {
        // SAFETY: both calls return fresh descriptors on success; the
        // child is this process's own.
        unsafe {
            let pid = syscall(SYS_pidfd_open, self.0.id(), 0) as i32;
            ok(pid)?;
            let pid = OwnedFd::from_raw_fd(pid);
            let got = syscall(SYS_pidfd_getfd, pid.as_raw_fd(), i32::try_from(fd).map_err(io::Error::other)?, 0) as i32;
            ok(got)?;
            let got = OwnedFd::from_raw_fd(got);
            if !shareable(&got)? {
                return Err(io::Error::other("the game shared what is no picture's memory"));
            }
            Ok(std::os::fd::IntoRawFd::into_raw_fd(got) as u64)
        }
    }
    pub fn kill(&mut self) -> io::Result<()> {
        self.0.kill()
    }
    pub fn wait(&mut self) -> io::Result<i32> {
        self.0
            .wait()
            .map(|s| s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)))
    }
    pub fn try_wait(&mut self) -> io::Result<Option<i32>> {
        self.0
            .try_wait()
            .map(|s| s.map(|s| s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0))))
    }
}
/// Whether a descriptor the game named could be a picture's memory: a GPU
/// driver's is an anonymous file or a device, never a pipe, a socket, a
/// folder or a file with a name. The driver is given no other to open.
fn shareable(fd: &OwnedFd) -> io::Result<bool> {
    // SAFETY: a live descriptor and a structure for the answer.
    let mut st: stat = unsafe { std::mem::zeroed() };
    ok(unsafe { fstat(fd.as_raw_fd(), &mut st) })?;
    Ok(match st.st_mode & S_IFMT {
        S_IFIFO | S_IFSOCK | S_IFDIR | S_IFLNK | S_IFBLK => false,
        S_IFREG => st.st_nlink == 0,
        _ => true,
    })
}
fn ok(n: i32) -> io::Result<()> {
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
pub fn spawn(exe: &Path, handles: &[usize]) -> io::Result<Process> {
    fn copy(h: usize) -> io::Result<Stdio> {
        // SAFETY: duplicate only the explicitly selected descriptor.
        let fd = unsafe { fcntl(h as i32, F_DUPFD_CLOEXEC, 3) };
        ok(fd)?;
        Ok(Stdio::from(unsafe { OwnedFd::from_raw_fd(fd) }))
    }
    let mut cmd = Command::new(exe);
    cmd.env_clear()
        .current_dir("/")
        .stdin(copy(handles[0])?)
        .stdout(copy(handles[1])?)
        .stderr(copy(handles[2])?);
    for key in ["LD_LIBRARY_PATH", "VK_ICD_FILENAMES", "VK_DRIVER_FILES"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.env("XDG_RUNTIME_DIR", "/tmp")
        .env("HOME", "/nonexistent")
        .env("MESA_SHADER_CACHE_DISABLE", "true")
        .env("SDL_VIDEODRIVER", "offscreen")
        .env("SDL_AUDIODRIVER", "dummy");
    cmd.arg("--zeus-worker");
    let extra = handles[3..].to_vec();
    for h in &extra {
        cmd.arg(h.to_string());
    }
    let parent = std::process::id() as i32;
    // SAFETY: use only async-signal-safe calls in the pre-exec child.
    unsafe {
        cmd.pre_exec(move || {
            ok(prctl(PR_SET_PDEATHSIG, SIGKILL, 0, 0, 0))?;
            if getppid() != parent {
                return Err(io::Error::from_raw_os_error(ESRCH));
            }
            ok(syscall(SYS_close_range, 3u32, u32::MAX, CLOSE_RANGE_CLOEXEC) as i32)?;
            for &fd in &extra {
                ok(fcntl(fd as i32, F_SETFD, 0))?;
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    if let Err(e) = guard_memory(child.id()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    Ok(Process(child))
}
// A cartridge's memory is a large, sparse reservation. Count resident and swapped pages
// instead of limiting address space. A pidfd never targets a recycled PID.
fn guard_memory(id: u32) -> io::Result<()> {
    let max_kb = *super::MEMORY_LIMIT / 1024;
    // SAFETY: pidfd_open returns a fresh descriptor on success.
    let pid = unsafe {
        let fd = syscall(SYS_pidfd_open, id, 0) as i32;
        ok(fd)?;
        OwnedFd::from_raw_fd(fd)
    };
    let path = format!("/proc/{id}/status");
    std::thread::Builder::new().spawn(move || {
        let mut p = pollfd {
            fd: pid.as_raw_fd(),
            events: POLLIN,
            revents: 0,
        };
        loop {
            // SAFETY: the descriptor stays live and p is one writable entry.
            let ready = unsafe { poll(&mut p, 1, 40) };
            if ready > 0 {
                return;
            }
            if ready < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            let usage = fs::read_to_string(&path).ok().and_then(|data| {
                let kb = |name: &str| {
                    data.lines()
                        .find_map(|l| l.strip_prefix(name))?
                        .split_whitespace()
                        .next()?
                        .parse::<u64>()
                        .ok()
                };
                Some(kb("VmRSS:")? + kb("VmSwap:").unwrap_or(0))
            });
            if usage.is_none_or(|used| used > max_kb) {
                // SAFETY: signal just this process, without a siginfo payload.
                unsafe {
                    syscall(
                        SYS_pidfd_send_signal,
                        pid.as_raw_fd(),
                        SIGKILL,
                        null::<siginfo_t>(),
                        0,
                    );
                }
                return;
            }
        }
    })?;
    Ok(())
}
fn bind(src: &str, device: bool) -> io::Result<()> {
    let path = Path::new(src);
    if !path.exists() {
        return Ok(());
    }
    let to = format!("/tmp{src}");
    if path.is_dir() {
        fs::create_dir_all(&to)?;
    } else {
        fs::create_dir_all(Path::new(&to).parent().unwrap())?;
        fs::File::create(&to)?;
    }
    let from = CString::new(src)?;
    let target = CString::new(to)?;
    let opts = MS_BIND
        | MS_REMOUNT
        | MS_NOSUID
        | if device {
            MS_NOEXEC
        } else {
            MS_RDONLY
                | MS_NODEV
                | if src.starts_with("/sys") || src.starts_with("/proc") {
                    MS_NOEXEC
                } else {
                    0
                }
        };
    // SAFETY: both paths are terminated, inside a private mount namespace.
    unsafe {
        if src == "/usr/lib" || src == "/lib" {
            // WSL places locked driver mounts under /usr/lib. A recursive
            // bind must also be made read-only recursively.
            ok(mount(
                from.as_ptr(),
                target.as_ptr(),
                null(),
                MS_BIND | MS_REC,
                null(),
            ))?;
            let attr: [u64; 4] = [MS_RDONLY | MS_NOSUID | MS_NODEV, 0, 0, 0];
            return ok(syscall(
                SYS_mount_setattr,
                AT_FDCWD,
                target.as_ptr(),
                0x8000u32,
                attr.as_ptr(),
                size_of_val(&attr),
            ) as i32);
        }
        ok(mount(
            from.as_ptr(),
            target.as_ptr(),
            null(),
            MS_BIND,
            null(),
        ))?;
        ok(mount(null(), target.as_ptr(), null(), opts, null()))
    }
}
fn namespaces() -> io::Result<()> {
    // No host mounts are modified. Make propagation private before creating
    // the anonymous root. No host directory descriptor survives chroot.
    unsafe {
        let (uid, gid) = (getuid(), getgid());
        ok(unshare(
            CLONE_NEWUSER | CLONE_NEWNS | CLONE_NEWNET | CLONE_NEWIPC,
        ))?;
        fs::write("/proc/self/setgroups", "deny")?;
        fs::write("/proc/self/uid_map", format!("0 {uid} 1"))?;
        fs::write("/proc/self/gid_map", format!("0 {gid} 1"))?;
        ok(mount(
            null(),
            c"/".as_ptr(),
            null(),
            MS_PRIVATE | MS_REC,
            null(),
        ))?;
        ok(mount(
            c"tmpfs".as_ptr(),
            c"/tmp".as_ptr(),
            c"tmpfs".as_ptr(),
            MS_NOSUID | MS_NODEV | MS_NOEXEC,
            c"size=16m,mode=0755".as_ptr().cast(),
        ))?;
    }
    for path in [
        "/usr/lib",
        "/lib",
        "/lib64",
        "/usr/lib64",
        "/etc/ld.so.cache",
        "/usr/share/vulkan",
        "/etc/vulkan",
        "/usr/share/glvnd",
        "/usr/share/drirc.d",
        "/usr/share/libdrm",
        "/etc/OpenCL/vendors",
        "/etc/alternatives",
        "/sys/devices",
        "/sys/class/drm",
        "/sys/dev/char",
        "/sys/bus/pci",
        "/proc/meminfo",
        "/proc/cpuinfo",
        "/proc/sys/vm/overcommit_memory",
        "/proc/driver/nvidia",
        "/etc/localtime",
    ] {
        bind(path, false).map_err(|e| io::Error::other(format!("mount {path}: {e}")))?;
    }
    for path in [
        "/dev/null",
        "/dev/zero",
        "/dev/urandom",
        "/dev/random",
        "/dev/nvidiactl",
        "/dev/nvidia-uvm",
    ] {
        bind(path, true)?;
    }
    for i in 0..16 {
        bind(&format!("/dev/dri/renderD{}", 128 + i), true)?;
        bind(&format!("/dev/nvidia{i}"), true)?;
    }
    fs::create_dir_all("/tmp/tmp")?;
    fs::create_dir_all("/tmp/dev/shm")?;
    fs::create_dir_all("/tmp/proc/self")?;
    // SAFETY: enter the private tree and permanently clear capabilities.
    unsafe {
        ok(chdir(c"/tmp".as_ptr()))?;
        ok(chroot(c".".as_ptr()))?;
        ok(chdir(c"/".as_ptr()))?;
        ok(prctl(PR_SET_SECUREBITS, 3, 0, 0, 0))?;
        let header = [0x20080522u32, 0];
        let caps = [0u32; 6];
        ok(syscall(SYS_capset, header.as_ptr(), caps.as_ptr()) as i32)?;
        ok(prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0))?;
        ok(prctl(PR_SET_PDEATHSIG, SIGKILL, 0, 0, 0))?;
        let limit = rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        ok(setrlimit(RLIMIT_CORE, &limit))?;
    }
    Ok(())
}

// Landlock supplements the read-only mount namespace. Restrict writes
// even on the private tmpfs. ABI 1 covers the filesystem operations here.
fn landlock() -> io::Result<()> {
    unsafe {
        let abi = syscall(SYS_landlock_create_ruleset, null::<u8>(), 0, 1);
        if abi < 0 {
            let e = io::Error::last_os_error();
            if matches!(e.raw_os_error(), Some(ENOSYS | EOPNOTSUPP)) {
                return Ok(());
            }
            return Err(e);
        }
        let handled = (1u64 << 13) - 1;
        let fd = syscall(SYS_landlock_create_ruleset, &handled, 8, 0) as i32;
        ok(fd)?;
        let rules = OwnedFd::from_raw_fd(fd);
        for (path, allowed) in [
            (c"/", 1u64 | 4 | 8),
            (c"/dev", 2 | 4 | 8),
            (c"/tmp", 2 | 4 | 8 | 32 | 128 | 256),
        ] {
            let dir = open(path.as_ptr(), O_PATH | O_CLOEXEC);
            ok(dir)?;
            let dir = OwnedFd::from_raw_fd(dir);
            #[repr(C, packed)]
            struct Below {
                allowed: u64,
                dir: i32,
            }
            let rule = Below {
                allowed,
                dir: dir.as_raw_fd(),
            };
            ok(syscall(SYS_landlock_add_rule, rules.as_raw_fd(), 1, &rule, 0) as i32)?;
        }
        ok(syscall(SYS_landlock_restrict_self, rules.as_raw_fd(), 0) as i32)
    }
}
fn filter() -> io::Result<()> {
    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xc000003e;
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xc00000b7;
    const LOAD: u16 = 0x20;
    const EQ: u16 = 0x15;
    const RET: u16 = 6;
    let ins = |code, jt, jf, k| sock_filter { code, jt, jf, k };
    let mut code = vec![
        ins(LOAD, 0, 0, 4),
        ins(EQ, 1, 0, ARCH),
        ins(RET, 0, 0, SECCOMP_RET_KILL_PROCESS),
        ins(LOAD, 0, 0, 0),
    ];
    let allow = vec![
        SYS_read,
        SYS_write,
        SYS_readv,
        SYS_writev,
        SYS_close,
        SYS_pread64,
        SYS_pwrite64,
        SYS_lseek,
        SYS_fstat,
        SYS_openat,
        SYS_newfstatat,
        SYS_getdents64,
        SYS_statx,
        SYS_faccessat,
        SYS_faccessat2,
        SYS_readlinkat,
        SYS_fstatfs,
        SYS_statfs,
        SYS_getcwd,
        SYS_dup,
        SYS_dup3,
        SYS_fcntl,
        SYS_ioctl,
        SYS_pipe2,
        SYS_eventfd2,
        SYS_mmap,
        SYS_munmap,
        SYS_mprotect,
        SYS_madvise,
        SYS_mremap,
        SYS_brk,
        SYS_msync,
        SYS_memfd_create,
        SYS_ftruncate,
        SYS_fsync,
        SYS_fdatasync,
        SYS_futex,
        SYS_set_robust_list,
        SYS_rseq,
        SYS_set_tid_address,
        SYS_sched_yield,
        SYS_sched_getaffinity,
        SYS_sched_getparam,
        SYS_sched_getscheduler,
        SYS_getcpu,
        SYS_clock_gettime,
        SYS_clock_getres,
        SYS_clock_nanosleep,
        SYS_nanosleep,
        SYS_gettimeofday,
        SYS_getpid,
        SYS_getppid,
        SYS_gettid,
        SYS_getuid,
        SYS_geteuid,
        SYS_getgid,
        SYS_getegid,
        SYS_getgroups,
        SYS_uname,
        SYS_sysinfo,
        SYS_getrandom,
        SYS_getrusage,
        SYS_times,
        SYS_getpriority,
        SYS_sigaltstack,
        SYS_rt_sigaction,
        SYS_rt_sigreturn,
        SYS_rt_sigprocmask,
        SYS_rt_sigpending,
        SYS_rt_sigtimedwait,
        SYS_ppoll,
        SYS_pselect6,
        SYS_epoll_create1,
        SYS_epoll_ctl,
        SYS_epoll_pwait,
        SYS_timerfd_create,
        SYS_timerfd_settime,
        SYS_timerfd_gettime,
        SYS_restart_syscall,
        SYS_exit,
        SYS_exit_group,
    ];
    #[cfg(target_arch = "x86_64")]
    let allow = allow.into_iter().chain([
        SYS_access,
        SYS_select,
        SYS_poll,
        SYS_epoll_wait,
        SYS_readlink,
        SYS_open,
        SYS_stat,
        SYS_lstat,
        SYS_pipe,
        SYS_dup2,
        SYS_arch_prctl,
        SYS_time,
        SYS_getrlimit,
        SYS_membarrier,
    ]);
    for nr in allow {
        code.extend([ins(EQ, 0, 1, nr as u32), ins(RET, 0, 0, SECCOMP_RET_ALLOW)]);
    }
    // glibc can use legacy clone with visible flags. No new processes or
    // namespaces. Allow only local affinity and limits, and thread names.
    code.extend([
        ins(EQ, 0, 1, SYS_clone3 as u32),
        ins(RET, 0, 0, SECCOMP_RET_ERRNO | ENOSYS as u32),
    ]);
    for (nr, mask, expected) in [
        (
            SYS_clone,
            !(CLONE_VM
                | CLONE_FS
                | CLONE_FILES
                | CLONE_SIGHAND
                | CLONE_SYSVSEM
                | CLONE_SETTLS
                | CLONE_PARENT_SETTID
                | CLONE_CHILD_SETTID
                | CLONE_CHILD_CLEARTID) as u32,
            CLONE_THREAD as u32,
        ),
        (SYS_sched_setaffinity, !0, 0),
        (SYS_prlimit64, !0, 0),
        (SYS_prctl, !0, PR_SET_NAME as u32),
        (SYS_prctl, !0, PR_GET_NAME as u32),
        (SYS_tgkill, !0, std::process::id()),
    ] {
        code.extend([
            ins(EQ, 0, 4, nr as u32),
            ins(LOAD, 0, 0, 16),
            ins(0x54, 0, 0, mask),
            ins(EQ, 0, 1, expected),
            ins(RET, 0, 0, SECCOMP_RET_ALLOW),
            ins(LOAD, 0, 0, 0),
        ]);
    }
    code.push(ins(RET, 0, 0, SECCOMP_RET_ERRNO | EPERM as u32));
    let program = sock_fprog {
        len: code.len() as u16,
        filter: code.as_mut_ptr(),
    };
    // SAFETY: Linux copies this program synchronously.
    let res = unsafe {
        syscall(
            SYS_seccomp,
            SECCOMP_SET_MODE_FILTER,
            SECCOMP_FILTER_FLAG_TSYNC,
            &program,
        )
    };
    if res == 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "seccomp synchronization {res}: {}",
            io::Error::last_os_error()
        )))
    }
}
#[cfg(test)]
#[test]
fn only_what_could_be_a_pictures_memory_is_adopted() -> io::Result<()> {
    let (read, write) = io::pipe()?;
    assert!(!shareable(&read.into())? && !shareable(&write.into())?);
    let named = tempfile::NamedTempFile::new()?;
    assert!(!shareable(&named.reopen()?.into())?);
    assert!(!shareable(&fs::File::open("/")?.into())?);
    // What a driver gives: a file with no name, or a device.
    assert!(shareable(&tempfile::tempfile()?.into())?);
    assert!(shareable(&fs::File::open("/dev/null")?.into())?);
    Ok(())
}
pub fn enter() -> io::Result<()> {
    namespaces().map_err(|e| {
        // What Ubuntu 24.04 and later do by default, through AppArmor.
        let denied = matches!(e.raw_os_error(), Some(libc::EPERM | libc::EACCES));
        let hint = if denied { ". Unprivileged user namespaces are not allowed here: allow them for zeus2, or set kernel.apparmor_restrict_unprivileged_userns=0" } else { "" };
        io::Error::other(format!("namespace isolation: {e}{hint}"))
    })?;
    landlock().map_err(|e| io::Error::other(format!("Landlock: {e}")))?;
    filter()
}
