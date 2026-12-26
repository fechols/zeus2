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

fn check_worker() -> io::Result<()> {
    platform::enter()?;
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
    std::thread::spawn(|| println!("isolated")).join().unwrap();
    Ok(())
}

fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--zeus-worker") {
        return check_worker();
    }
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
    let handles = [stdin.as_raw_fd() as usize, stdout.as_raw_fd() as usize, stderr.as_raw_fd() as usize];
    let mut worker = platform::spawn(&std::env::current_exe()?, &handles)?;
    drop((stdin, stdout, stderr));
    writeln!(input, "{}", serde_json::to_string(&(&file, listener.local_addr()?))?)?;
    drop(input);
    let mut result = String::new();
    output.read_to_string(&mut result)?;
    assert_eq!(worker.wait()?, 0, "worker failed {result}");
    assert_eq!(result.trim(), "isolated");
    assert!(!file.with_extension("outside").exists());
    println!("Passed process isolation checks");
    Ok(())
}
