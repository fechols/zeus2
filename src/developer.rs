//! Explicit CLI sessions only. The launcher owns sockets and output paths.
//! Workers receive two bounded, one-way pipes, never a network handle.
use anyhow::{Context, Result, ensure};
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use zeus_runtime::{
    dev::{Config, Message, Protocol},
    ipc,
};
#[derive(Default)]
pub struct Options {
    pub config: Config,
    pub symbols: Option<PathBuf>,
    pub profile_out: Option<PathBuf>,
    pub frame_log: Option<PathBuf>,
}
impl Options {
    pub fn symbols_for(&self, cart: &Path) -> Option<PathBuf> {
        self.symbols.clone().or_else(|| {
            let config = self.config;
            if !config.profile && !matches!(config.protocol, Protocol::Gdb | Protocol::Dap) {
                return None;
            }
            let path = cart.with_extension("debug.wasm");
            path.is_file().then_some(path)
        })
    }
}
static OPTIONS: OnceLock<Options> = OnceLock::new();
static PAUSED: AtomicBool = AtomicBool::new(false);
static CLOCK: Mutex<(Option<Instant>, Duration)> = Mutex::new((None, Duration::ZERO));
pub fn paused() -> bool {
    PAUSED.load(Ordering::Acquire)
}
pub fn stopped_time() -> Duration {
    if !listener_enabled() {
        return Duration::ZERO;
    }
    let c = CLOCK.lock().unwrap();
    c.1 + c.0.map_or(Duration::ZERO, |t| t.elapsed())
}
fn pause(on: bool) {
    let mut c = CLOCK.lock().unwrap();
    if on {
        c.0.get_or_insert_with(Instant::now);
    } else if let Some(t) = c.0.take() {
        c.1 += t.elapsed()
    }
    PAUSED.store(on, Ordering::Release);
}
pub fn configure(mut opts: Options, direct: bool) -> Result<()> {
    opts.config.export = opts.profile_out.is_some();
    let c = &opts.config;
    if !c.active() && opts.frame_log.is_none() && opts.symbols.is_none() && !c.wait {
        return Ok(());
    }
    ensure!(direct, "developer tools need a directly launched cartridge");
    ensure!(
        !c.wait || c.protocol != Protocol::None,
        "a debugger must be selected to wait"
    );
    ensure!(
        opts.symbols.is_none() || c.profile || matches!(c.protocol, Protocol::Dap | Protocol::Gdb),
        "--debug-module requires a debugger or profiler"
    );
    if let Some(p) = &opts.frame_log {
        let f = std::fs::File::create(p)?;
        LOG.set(Mutex::new(f)).ok();
    }
    OPTIONS.set(opts).ok();
    Ok(())
}
static LOG: OnceLock<Mutex<std::fs::File>> = OnceLock::new();
pub fn logging() -> bool {
    LOG.get().is_some()
}
pub fn frame(out: &ipc::Output, elapsed: f64, sequence: u64, wall: Duration) -> Result<()> {
    if let Some(log) = LOG.get() {
        let mut file = log.lock().unwrap();
        writeln!(
            file,
            "{}",
            serde_json::json!({"picture":out.picture_sequence,"input_sequence":sequence,"time_ms":elapsed,"cpu_us":out.render_us,"readback_us":out.readback_us,"turn_us":wall.as_micros(),"gpu_us":out.gpu_us,"pipelines_late":out.undeclared_pipelines})
        )?;
    }
    Ok(())
}
pub struct Bridge {
    pub input: std::io::PipeReader,
    pub output: std::io::PipeWriter,
    tx: std::io::PipeWriter,
    rx: std::io::PipeReader,
    listener: Option<TcpListener>,
    symbols: Vec<u8>,
}
fn local_listener(config: Config) -> Result<Option<TcpListener>> {
    if config.protocol == Protocol::None {
        return Ok(None);
    }
    let listener = TcpListener::bind(("127.0.0.1", config.port)).context("cannot open local debug port")?;
    listener.set_nonblocking(true)?;
    eprintln!("Zeus {:?} listening on {}", config.protocol, listener.local_addr()?);
    Ok(Some(listener))
}

pub fn prepare(path: &Path, inspect: bool) -> Result<Option<Bridge>> {
    let Some(opts) = OPTIONS.get().filter(|o| !inspect && o.config.active()) else {
        return Ok(None);
    };
    let c = &opts.config;
    let listener = local_listener(*c)?;
    let mut symbols = vec![];
    if let Some(p) = opts.symbols_for(path) {
        std::fs::File::open(p)?
            .take((256 << 20) + 1)
            .read_to_end(&mut symbols)?;
        ensure!(symbols.len() <= 256 << 20, "oversized debug module");
    }
    let (input, tx) = std::io::pipe()?;
    let (rx, output) = std::io::pipe()?;
    Ok(Some(Bridge {
        input,
        output,
        tx,
        rx,
        listener,
        symbols,
    }))
}
impl Bridge {
    pub fn start(self) -> std::thread::JoinHandle<Result<()>> {
        let Self {
            mut tx,
            mut rx,
            listener,
            symbols,
            ..
        } = self;
        let opts = OPTIONS.get().unwrap();
        let (to, from) = std::sync::mpsc::sync_channel::<Message>(256);
        let connected = Arc::new(AtomicBool::new(true));
        let clients = Arc::new(Mutex::new(std::collections::HashMap::<
            u64,
            std::sync::mpsc::SyncSender<Vec<u8>>,
        >::new()));
        let alive = connected.clone();
        let peers = clients.clone();
        std::thread::spawn(move || {
            if ipc::write(&mut tx, &opts.config).is_err()
                || ipc::write(&mut tx, &serde_bytes::Bytes::new(&symbols)).is_err()
            {
                return;
            }
            drop(symbols);
            for msg in from {
                if ipc::write(&mut tx, &msg).is_err() {
                    break;
                }
            }
        });
        if let Some(listener) = listener {
            std::thread::spawn(move || {
                let mut id = 0;
                while alive.load(Ordering::Acquire) {
                    let Ok((mut stream, addr)) = listener.accept() else {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    };
                    if !addr.ip().is_loopback() || peers.lock().unwrap().len() >= 8 {
                        continue;
                    }
                    if stream.set_nonblocking(false).is_err() {
                        continue;
                    }
                    id += 1;
                    let _ = stream.set_nodelay(true);
                    let Ok(mut writer) = stream.try_clone() else { continue };
                    let (pipe, msgs) = std::sync::mpsc::sync_channel::<Vec<u8>>(128);
                    peers.lock().unwrap().insert(id, pipe);
                    if to.send(Message::Open(id)).is_err() {
                        break;
                    }
                    let send = to.clone();
                    let peers = peers.clone();
                    std::thread::spawn(move || {
                        let mut buf = [0; 32768];
                        while let Ok(n) = stream.read(&mut buf) {
                            if n == 0 || send.send(Message::Data(id, buf[..n].to_vec())).is_err() {
                                break;
                            }
                        }
                        peers.lock().unwrap().remove(&id);
                        let _ = send.send(Message::Close(id));
                    });
                    std::thread::spawn(move || {
                        let _ = writer.set_write_timeout(Some(Duration::from_secs(3)));
                        for data in msgs {
                            if writer.write_all(&data).is_err() {
                                break;
                            }
                        }
                        let _ = writer.shutdown(std::net::Shutdown::Both);
                    });
                }
            });
        }
        std::thread::spawn(move || {
            let mut profile = None;
            while let Ok(message) = ipc::read::<Message>(&mut rx, 16 << 20) {
                match message {
                    Message::Pause(on) if listener_enabled() => pause(on),
                    Message::Profile(data) if opts.config.export && profile.is_none() => {
                        profile = Some(data);
                    }
                    Message::Data(id, bytes) => {
                        let mut map = clients.lock().unwrap();
                        if let Some(p) = map.get(&id)
                            && p.try_send(bytes).is_err()
                        {
                            map.remove(&id);
                        }
                    }
                    Message::Close(id) => {
                        clients.lock().unwrap().remove(&id);
                    }
                    _ => break,
                }
            }
            pause(false);
            connected.store(false, Ordering::Release);
            clients.lock().unwrap().clear();
            if let Some(path) = &opts.profile_out {
                let data = profile.context("missing or oversized profile output")?;
                save_profile(path, &data).with_context(|| format!("saving profile to {}", path.display()))?;
            }
            Ok(())
        })
    }
}
// Keep the last good trace if a write is interrupted or runs out of space.
fn save_profile(path: &Path, data: &[u8]) -> Result<()> {
    let path = std::path::absolute(path)?;
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("missing profile directory")?)?;
    file.write_all(data)?;
    file.persist(path)?;
    Ok(())
}

pub fn listener_enabled() -> bool {
    OPTIONS.get().is_some_and(|o| o.config.protocol != Protocol::None)
}

#[test]
fn only_explicit_debuggers_listen_and_only_on_loopback() -> Result<()> {
    for protocol in [Protocol::None, Protocol::Inspector, Protocol::Gdb, Protocol::Dap] {
        let config = Config {
            protocol,
            profile: true,
            frame_log: true,
            ..Default::default()
        };
        let listener = local_listener(config)?;
        if protocol == Protocol::None {
            assert!(listener.is_none());
        } else {
            let addr = listener.unwrap().local_addr()?;
            assert_eq!(addr.ip(), std::net::Ipv4Addr::LOCALHOST);
        }
    }
    Ok(())
}
