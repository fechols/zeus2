//! Use the production process launcher, including its actual handle and
//! environment filters. The worker must enter before libtest starts threads.
#[cfg(target_os = "linux")]
#[path = "../src/sandbox/linux.rs"]
#[allow(dead_code)]
mod platform;
#[cfg(windows)]
#[path = "../src/sandbox/windows.rs"]
#[allow(dead_code)]
mod platform;

#[cfg(target_os = "macos")]
#[path = "../src/sandbox/macos.rs"]
mod platform;

#[cfg(not(target_os = "macos"))]
#[path = "../src/sandbox/delivery.rs"]
mod delivery;
#[cfg(windows)]
use platform::Process;
use zeus_runtime::ipc;
use zeus_gpu::share::{Owned, SLOTS};
use std::fs::File;
use std::io::{self, BufRead, Read, Write};

#[cfg(windows)]
fn nonce() -> io::Result<u128> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos())
}

static MEMORY_LIMIT: std::sync::LazyLock<u64> = std::sync::LazyLock::new(|| 512 << 20);

#[cfg(target_os = "macos")]
fn check_cache(inspect: bool, fixture: &std::path::Path) {
    let cache = fixture.parent().unwrap();
    let denied = |error: io::Error| assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    if inspect {
        denied(std::fs::symlink_metadata("/var").unwrap_err());
        denied(cache.metadata().unwrap_err());
    } else {
        assert!(std::fs::symlink_metadata("/var").unwrap().is_symlink());
        assert!(cache.metadata().unwrap().is_dir());
        assert_eq!(std::path::Path::new(&platform::cache_directory().unwrap()), cache);
    }
    denied(std::fs::read_dir(cache).unwrap_err());
    denied(fixture.metadata().unwrap_err());
    denied(File::open(fixture).unwrap_err());
    denied(File::options().write(true).open(fixture).unwrap_err());
    denied(File::create_new(fixture.with_extension("outside")).unwrap_err());
}

fn check_worker(inspect: bool) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    let fd = std::env::args().nth(2).map(|arg| arg.parse::<i32>().unwrap());
    #[cfg(not(target_os = "linux"))]
    let fd = None;
    #[cfg(target_os = "macos")]
    let channel = (!inspect).then(platform::connect).transpose()?;
    assert!(!inspect || fd.is_none());
    platform::enter(inspect, fd)?;
    if inspect {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Threading::*;
            let mut policy = 0u32;
            assert_ne!(GetProcessMitigationPolicy(GetCurrentProcess(), ProcessDynamicCodePolicy,
                (&mut policy as *mut u32).cast(), 4), 0);
            assert_eq!(policy & 1, 1);
        }
        #[cfg(target_os = "macos")]
        {
            assert!(std::env::var_os("ZEUS_CHANNEL").is_none());
            assert!(File::open(zeus_gpu::share::LOADER).is_err());
        }
        #[cfg(target_os = "linux")]
        unsafe {
            assert_eq!(libc::mmap(std::ptr::null_mut(), 4096, libc::PROT_READ | libc::PROT_EXEC,
                libc::MAP_ANONYMOUS | libc::MAP_PRIVATE, -1, 0), libc::MAP_FAILED);
            assert!(File::open("/proc/cpuinfo").is_err());
        }
    }
    #[cfg(target_os = "macos")]
    {
        assert!(std::env::var_os("PATH").is_none(), "inherited the launching environment");
        let mut sentinel = String::new();
        io::stdin().lock().read_line(&mut sentinel)?;
        let (fd, dev, ino, cache_file): (i32, i32, u64, std::path::PathBuf) = serde_json::from_str(&sentinel)?;
        check_cache(inspect, &cache_file);
        // Darwin can reuse the number during startup. Only the original file
        // would have both the same device and the same inode.
        let mut stat = std::mem::MaybeUninit::uninit();
        // SAFETY: fstat initializes the record on success.
        unsafe {
            if libc::fstat(fd, stat.as_mut_ptr()) == 0 {
                let stat = stat.assume_init();
                assert_ne!((stat.st_dev, stat.st_ino), (dev, ino), "unlisted descriptor inherited");
            }
        }
    }
    let mut message = String::new();
    io::stdin().lock().read_line(&mut message)?;
    let (file, listener): (String, std::net::SocketAddr) = serde_json::from_str(&message)?;
    assert!(File::open(&file).is_err(), "worker read private file");
    assert!(File::create(format!("{file}.outside")).is_err(), "worker wrote to parent directory");
    assert!(
        std::net::TcpStream::connect_timeout(&listener, std::time::Duration::from_secs(1)).is_err(),
        "worker connected to host"
    );
    #[cfg(windows)]
    let command = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join("whoami.exe");
    #[cfg(unix)]
    let command = "/bin/true";
    assert!(std::process::Command::new(command).status().is_err(), "worker started a subprocess");
    std::thread::spawn(|| ()).join().unwrap();
    if !inspect {
        // The only handles the worker can obtain here are the
        // fixtures explicitly sent by the console after process creation.
        let grant: ipc::Grant = ipc::read(io::stdin().lock(), 128).unwrap();
        assert_eq!(grant.generation, 7);
        #[cfg(target_os = "linux")]
        let handles = {
            use std::os::fd::FromRawFd;
            // SAFETY: the launcher transferred ownership of this socket.
            let mut socket = unsafe { File::from_raw_fd(fd.unwrap()) };
            assert!(socket.write(b"x").is_err());
            delivery::receive(&socket, &grant)?
        };
        #[cfg(windows)]
        // SAFETY: the fixture duplicates fresh read handles into this child.
        let handles = unsafe { delivery::receive(&grant) }?;
        #[cfg(target_os = "macos")]
        let channel = channel.unwrap();
        #[cfg(target_os = "macos")]
        assert!(channel.receive(grant.generation).is_err(), "accepted a stale ring");
        #[cfg(target_os = "macos")]
        for (i, handle) in channel.receive(grant.generation)?.into_iter().enumerate() {
            unsafe extern "C" {
                fn IOSurfaceLookupFromMachPort(port: u32) -> *mut std::ffi::c_void;
                fn IOSurfaceGetWidth(surface: *mut std::ffi::c_void) -> usize;
                fn CFRelease(object: *mut std::ffi::c_void);
            }
            // SAFETY: the port stays live through lookup and each result is retained.
            unsafe {
                let image = IOSurfaceLookupFromMachPort(handle.port());
                assert!(!image.is_null());
                assert_eq!(IOSurfaceGetWidth(image), 64 + i);
                CFRelease(image);
            }
        }
        #[cfg(not(target_os = "macos"))]
        for (i, handle) in handles.into_iter().enumerate() {
            let mut file = File::from(handle);
            let mut byte = [0];
            file.read_exact(&mut byte)?;
            assert_eq!(byte, [i as u8]);
            assert!(file.write(b"x").is_err());
        }

        // Bypass the worker's own send-side checks. The console decoder
        // must independently refuse these messages, also in packed builds.
        let malformed = ipc::Output {
            picture_sequence: 1,
            picture: Some(ipc::Picture { generation: 7, slot: SLOTS as u32 }),
            ..Default::default()
        };
        ipc::write(io::stdout().lock(), &malformed).unwrap();
        ipc::write(io::stdout().lock(), &ipc::Request::Save {
            op: ipc::SaveOp::Read, path: "a".into(), size: u32::MAX,
        }).unwrap();
    }
    println!("isolated");
    Ok(())
}

fn main() -> io::Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("--zeus-worker") => return check_worker(false),
        Some("--zeus-inspect") => return check_worker(true),
        _ => {}
    }
    run(false)?;
    run(true)
}

fn run(inspect: bool) -> io::Result<()> {
    #[cfg(unix)]
    use std::os::unix::io::AsRawFd;
    #[cfg(windows)]
    use std::os::windows::io::AsRawHandle;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("private");
    std::fs::write(&file, "private")?;
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let (stdin, mut input) = io::pipe()?;
    let (mut output, stdout) = io::pipe()?;
    let stderr = stdout.try_clone()?;
    #[cfg(windows)]
    let handles = [
        stdin.as_raw_handle() as usize,
        stdout.as_raw_handle() as usize,
        stderr.as_raw_handle() as usize,
    ];
    #[cfg(unix)]
    #[cfg_attr(target_os = "macos", allow(unused_mut))]
    let mut handles = vec![stdin.as_raw_fd() as usize, stdout.as_raw_fd() as usize, stderr.as_raw_fd() as usize];
    #[cfg(target_os = "linux")]
    let pair = (!inspect).then(delivery::pair).transpose()?;
    #[cfg(target_os = "linux")]
    if let Some((_, child)) = &pair { handles.push(child.as_raw_fd() as usize); }
    #[cfg(target_os = "macos")]
    let sentinel = File::open(&file)?;
    #[cfg(target_os = "macos")]
    let cache_file = tempfile::NamedTempFile::new_in(platform::cache_directory().unwrap())?;
    #[cfg(target_os = "macos")]
    // SAFETY: deliberately remove CLOEXEC from our own fixture.
    assert_eq!(unsafe { libc::fcntl(sentinel.as_raw_fd(), libc::F_SETFD, 0) }, 0);
    let mut worker = platform::spawn(&std::env::current_exe()?, &handles, inspect)?;
    drop((stdin, stdout, stderr));
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = sentinel.metadata()?;
        let data = (sentinel.as_raw_fd(), meta.dev() as i32, meta.ino(), cache_file.path());
        writeln!(input, "{}", serde_json::to_string(&data)?)?;
    }
    writeln!(input, "{}", serde_json::to_string(&(&file, listener.local_addr()?))?)?;
    if !inspect {
        #[cfg(target_os = "macos")]
        let fixtures: [Owned; SLOTS] = std::array::from_fn(|i| {
            unsafe extern "C" { fn zeus_surface(width: u32, height: u32) -> u32; }
            // SAFETY: ownership of a fresh send right transfers to Owned.
            unsafe { Owned::from_port(zeus_surface(64 + i as u32, 64)).unwrap() }
        });
        #[cfg(not(target_os = "macos"))]
        let fixtures: [Owned; SLOTS] = std::array::from_fn(|i| {
            let path = dir.path().join(i.to_string());
            std::fs::write(&path, [i as u8]).unwrap();
            File::open(path).unwrap().into()
        });
        #[cfg_attr(target_os = "macos", allow(unused_mut))]
        let mut grant = ipc::Grant {
            generation: 7, bytes: 1, memory_type: 0,
            #[cfg(windows)]
            handles: [0; SLOTS],
        };
        #[cfg(windows)]
        delivery::send(&worker, &fixtures, &mut grant)?;
        #[cfg(target_os = "linux")]
        delivery::send(&pair.unwrap().0, &fixtures, &mut grant)?;
        #[cfg(target_os = "macos")]
        {
            worker.send(&fixtures, grant.generation - 1)?;
            worker.send(&fixtures, grant.generation)?;
        }
        ipc::write(&mut input, &grant).unwrap();
        assert!(ipc::Output::receive(&mut output, ipc::Expected::Live).is_err());
        let request: ipc::Request = ipc::read(&mut output, 4112).unwrap();
        let ipc::Request::Save { op, path, size } = request else { panic!() };
        assert!(ipc::Save::receive(&mut output, op, path, size).is_err());
    }
    drop(input);
    let mut result = String::new();
    output.read_to_string(&mut result)?;
    assert_eq!(worker.wait()?, 0, "worker failed {result}");
    assert_eq!(result.trim(), "isolated");
    assert!(!file.with_extension("outside").exists());
    println!("Passed process isolation checks");
    Ok(())
}
