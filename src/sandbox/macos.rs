//! Native worker launch, IOSurface delivery, and Seatbelt policy.
//! The rendezvous is closed before any cartridge bytes are interpreted.
use std::{
    ffi::{CStr, CString, c_char},
    io,
    path::Path,
    ptr,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use zeus_gpu::share::{Owned, SLOTS};

unsafe extern "C" {
    fn CFBundleGetMainBundle() -> *const std::ffi::c_void;
    fn zeus_spawn(
        pid: *mut i32,
        path: *const c_char,
        args: *const *const c_char,
        env: *const *const c_char,
        handles: *const usize,
        count: usize,
    ) -> i32;
    fn zeus_footprint(pid: i32) -> u64;
    fn zeus_listen(name: *const c_char) -> u32;
    fn zeus_close_port(port: u32, receive: bool);
    fn zeus_connect(name: *const c_char) -> u32;
    fn zeus_accept(port: u32, pid: i32, client: &mut u32) -> i32;
    fn zeus_send(port: u32, generation: u64, rights: *const u32) -> i32;
    fn zeus_receive(port: u32, pid: i32, generation: u64, rights: *mut u32) -> i32;
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> i32;
    fn sandbox_free_error(error: *mut c_char);
}

const _: () = assert!(SLOTS == 4);

struct Port {
    name: u32,
    receive: bool,
}
impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: owns the receive right (true) or one send reference (false).
        unsafe { zeus_close_port(self.name, self.receive) }
    }
}

fn check(code: i32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Mach picture channel error {code:#x}"
        )))
    }
}

pub struct Receiver {
    port: Port,
    parent: i32,
}

pub fn connect() -> io::Result<Receiver> {
    let name = CString::new(std::env::var("ZEUS_CHANNEL").map_err(io::Error::other)?)?;
    // SAFETY: the string lives through the bootstrap lookup.
    let port = unsafe { zeus_connect(name.as_ptr()) };
    if port == 0 {
        return Err(io::Error::other("cannot connect to picture channel"));
    }
    Ok(Receiver {
        port: Port {
            name: port,
            receive: true,
        },
        parent: unsafe { libc::getppid() },
    })
}

impl Receiver {
    pub fn receive(&self, generation: u64) -> io::Result<[Owned; SLOTS]> {
        let mut names = [0; SLOTS];
        // SAFETY: the C shim verifies the sender, generation, descriptor
        // count and type before transferring exactly four valid send rights.
        unsafe {
            check(zeus_receive(
                self.port.name,
                self.parent,
                generation,
                names.as_mut_ptr(),
            ))?;
            Ok(names.map(|n| Owned::from_port(n).expect("validated Mach send right")))
        }
    }
}

// Reaping and signalling hold the same lock. Never signal a recycled PID.
struct Child {
    pid: i32,
    status: Option<i32>,
}
impl Child {
    fn poll(&mut self) -> io::Result<Option<i32>> {
        if self.status.is_none() {
            let mut status = 0;
            let n = unsafe { libc::waitpid(self.pid, &mut status, libc::WNOHANG) };
            if n < 0 {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
            if n > 0 {
                self.status = Some(if libc::WIFEXITED(status) {
                    libc::WEXITSTATUS(status)
                } else {
                    128 + libc::WTERMSIG(status)
                });
            }
        }
        Ok(self.status)
    }
    fn kill(&self) -> io::Result<()> {
        if self.status.is_none() && unsafe { libc::kill(self.pid, libc::SIGKILL) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

pub struct Process {
    child: Arc<Mutex<Child>>,
    channel: Option<Port>,
}
impl Process {
    pub fn kill(&mut self) -> io::Result<()> {
        self.child.lock().unwrap().kill()
    }
    pub fn try_wait(&mut self) -> io::Result<Option<i32>> {
        self.child.lock().unwrap().poll()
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
        let channel = self
            .channel
            .as_ref()
            .ok_or_else(|| io::Error::other("no picture channel"))?;
        let names = rights.each_ref().map(Owned::port);
        // SAFETY: the kernel copies the send rights, which remain ours.
        check(unsafe { zeus_send(channel.name, generation, names.as_ptr()) })
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.kill();
        let _ = self.wait();
    }
}

pub fn spawn(exe: &Path, handles: &[usize], inspect: bool) -> io::Result<Process> {
    let mut args = vec![
        CString::new(exe.as_os_str().as_encoded_bytes())?,
        CString::new(if inspect {
            "--zeus-inspect"
        } else {
            "--zeus-worker"
        })?,
    ];
    for h in &handles[3..] {
        args.push(CString::new(h.to_string())?);
    }
    let mut vars = vec![CString::new("HOME=/nonexistent")?];
    #[cfg(feature = "canary")]
    if std::env::var_os("ZEUS_ZAP_CANARY").is_some_and(|v| v == "1") {
        vars.push(CString::new("ZEUS_ZAP_CANARY=1")?);
    }
    let listener = if inspect {
        None
    } else {
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(|e| io::Error::other(e.to_string()))?;
        let name = format!("org.zeus2.surface.{:032x}", u128::from_ne_bytes(nonce));
        vars.push(CString::new(format!("ZEUS_CHANNEL={name}"))?);
        vars.push(CString::new(
            "VK_DRIVER_FILES=/opt/homebrew/etc/vulkan/icd.d/MoltenVK_icd.json",
        )?);
        let port = unsafe { zeus_listen(CString::new(name)?.as_ptr()) };
        if port == 0 {
            return Err(io::Error::other("cannot create Mach rendezvous"));
        }
        Some(Port {
            name: port,
            receive: true,
        })
    };
    let pointers = |v: &[CString]| {
        v.iter()
            .map(|s| s.as_ptr())
            .chain([ptr::null()])
            .collect::<Vec<_>>()
    };
    let mut pid = 0;
    // SAFETY: terminated argv and envp, live descriptors owned by the caller.
    let err = unsafe {
        zeus_spawn(
            &mut pid,
            args[0].as_ptr(),
            pointers(&args).as_ptr(),
            pointers(&vars).as_ptr(),
            handles.as_ptr(),
            handles.len(),
        )
    };
    if err != 0 {
        return Err(io::Error::from_raw_os_error(err));
    }
    let child = Arc::new(Mutex::new(Child { pid, status: None }));
    let mut process = Process {
        child: child.clone(),
        channel: None,
    };
    let limit = *super::MEMORY_LIMIT;
    thread::Builder::new()
        .name("worker memory".into())
        .spawn(move || {
            loop {
                {
                    let mut c = child.lock().unwrap();
                    if !matches!(c.poll(), Ok(None)) {
                        break;
                    }
                    // Physical footprint includes compressed memory. Address space
                    // alone would charge a full 4 GiB per sparse WASM32 reservation.
                    if unsafe { zeus_footprint(pid) } > limit {
                        let _ = c.kill();
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(40));
            }
        })?;
    if let Some(port) = listener {
        let mut dst = 0;
        check(unsafe { zeus_accept(port.name, pid, &mut dst) })?;
        process.channel = Some(Port {
            name: dst,
            receive: false,
        });
    }
    Ok(process)
}

// Resolve this in the play worker before confinement, without inheriting a
// directory or environment setting from the launcher.
pub(super) fn cache_directory() -> Option<String> {
    let mut buf = [0u8; libc::PATH_MAX as usize];
    // SAFETY: confstr returns the required size including the terminating NUL.
    let len = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_CACHE_DIR,
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    let path = CStr::from_bytes_with_nul(buf.get(..len)?).ok()?;
    Some(path.to_str().ok()?.to_owned())
}

// Only interpolate the two opaque Darwin directory names into a Seatbelt
// literal. The sandbox sees /var resolved to /private/var, without a final /.
fn cache_literal(path: &str) -> Option<String> {
    let path = path.strip_prefix("/private").unwrap_or(path);
    let path = path.strip_suffix('/').unwrap_or(path);
    let ids = path.strip_prefix("/var/folders/")?.strip_suffix("/C")?;
    let (shard, user) = ids.split_once('/')?;
    for id in [shard, user] {
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return None;
        }
    }
    Some(format!("/private{path}"))
}

fn play_profile(directory: Option<&str>) -> String {
    let base = include_str!("play.sb");
    let Some(cache) = directory.and_then(cache_literal) else {
        return base.to_owned();
    };
    // Metal repeatedly tries to locate the cache during library compilation.
    // Permit discovery only. Neither the directory entries nor files are visible.
    format!(
        r#"{base}
(allow file-read-metadata (literal "/var" "{cache}"))
(allow mach-lookup (global-name "com.apple.bsd.dirhelper"))
"#
    )
}

pub fn enter(inspect: bool, _: Option<i32>) -> io::Result<()> {
    let profile = if inspect {
        CString::new("(version 1)(deny default)(allow sysctl-read)")?
    } else {
        CString::new(play_profile(cache_directory().as_deref()))?
    };
    let mut err = ptr::null_mut();
    // SAFETY: sandbox_init copies the policy. Its error string belongs
    // to Seatbelt until we explicitly release it.
    unsafe {
        // IOSurface asks for this cached bundle when Metal first opens a device.
        // Resolve it while the executable directory is still visible.
        if !inspect && CFBundleGetMainBundle().is_null() {
            return Err(io::Error::other("cannot locate the player bundle"));
        }
        if sandbox_init(profile.as_ptr(), 0, &mut err) != 0 {
            let why = if err.is_null() {
                io::Error::last_os_error().to_string()
            } else {
                let why = CStr::from_ptr(err).to_string_lossy().into_owned();
                sandbox_free_error(err);
                why
            };
            return Err(io::Error::other(format!("worker sandbox: {why}")));
        }
    }
    let parent = unsafe { libc::getppid() };
    thread::Builder::new()
        .name("console lifetime".into())
        .spawn(move || {
            loop {
                if parent <= 1 || unsafe { libc::getppid() } != parent {
                    std::process::exit(1);
                }
                thread::sleep(Duration::from_millis(250));
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn cache_discovery_is_limited_to_one_directory() {
        let normalized = "/private/var/folders/n5/test_01-XYZ/C";
        let profile = super::play_profile(Some("/var/folders/n5/test_01-XYZ/C/"));
        assert_eq!(profile, super::play_profile(Some(normalized)));
        let extra = profile.strip_prefix(include_str!("play.sb")).unwrap();
        assert!(extra.contains(&format!(
            r#"(allow file-read-metadata (literal "/var" "{normalized}"))"#
        )));
        assert!(extra.contains(r#"(allow mach-lookup (global-name "com.apple.bsd.dirhelper"))"#));
    }

    #[test]
    fn missing_or_unexpected_cache_paths_keep_the_base_profile() {
        let base = include_str!("play.sb");
        assert_eq!(super::play_profile(None), base);
        for path in [
            "",
            "/var",
            "/var/folders/",
            "/var/folders//user/C",
            "/var/folders/n5//C",
            "/var/folders/n5/../C",
            "/var/folders/n5/user/T",
            "/var/folders/n5/user/C/sub/C",
            "/tmp/var/folders/n5/user/C",
            "/private/var/folders/n5/user/C//",
            "/var/folders/n5/user\0/C",
            "/var/folders/n5/user\n/C",
            r#"/var/folders/n5/user"))(allow default)(literal ("/C"#,
        ] {
            assert_eq!(super::play_profile(Some(path)), base, "{path:?}");
        }
    }
}
