//! Every full player starts cartridge code in a restricted copy of itself.
//! The parent owns the paths, permissions and save files. The worker
//! gets pipes and one read-only file. Never retry in the parent on failure.
#[cfg(target_os = "macos")]
#[path = "sandbox/macos.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "sandbox/linux.rs"]
mod platform;
#[cfg(windows)]
#[path = "sandbox/windows.rs"]
mod platform;
pub use platform::Process;
#[cfg(not(target_os = "macos"))]
mod delivery;

use anyhow::{Context, Result, ensure};
use crossbeam_channel::{Receiver, bounded};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, PipeWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use zeus_cart::Manifest;
use zeus_runtime::ipc::{self, Frame, Output, Reply, Request};
/// Per-cartridge budget of 80% of physical RAM. On macOS the service
/// enforces it by sampling physical footprint, including compressed pages.
pub static MEMORY_LIMIT: LazyLock<u64> = LazyLock::new(|| {
    let mut s = sysinfo::System::new();
    s.refresh_memory();
    s.total_memory() / 5 * 4
});

use zeus_cart::CART_LIMIT;
pub type Cover = Arc<(u32, u32, Vec<u8>)>;
type Metadata = (Manifest, String, Option<Cover>);
#[cfg(windows)]
fn nonce() -> io::Result<u128> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos())
}
#[cfg(windows)]
fn raw(f: &impl std::os::windows::io::AsRawHandle) -> usize {
    f.as_raw_handle() as usize
}
#[cfg(unix)]
fn raw(f: &impl std::os::fd::AsRawFd) -> usize {
    f.as_raw_fd() as usize
}

#[cfg(unix)]
fn inherited(n: usize) -> io::Result<File> {
    use std::os::fd::FromRawFd;
    // SAFETY: dup validates even a malformed worker invocation. Only the
    // fresh descriptor is transferred to File.
    let fd = unsafe { libc::dup(i32::try_from(n).map_err(io::Error::other)?) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}
#[cfg(windows)]
fn inherited(n: usize) -> io::Result<File> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::{Foundation::*, System::Threading::GetCurrentProcess};
    let mut out = std::ptr::null_mut();
    // SAFETY: DuplicateHandle checks the source handle and transfers a
    // private handle on success.
    unsafe {
        let p = GetCurrentProcess();
        if DuplicateHandle(p, n as HANDLE, p, &mut out, 0, 0, DUPLICATE_SAME_ACCESS) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_handle(out))
    }
}

#[cfg(target_os = "macos")]
pub fn role() -> i32 {
    extern "C" fn run(inspect: bool, fds: *const i32, count: usize) -> i32 {
        // SAFETY: the service lends this array for the duration of the callback.
        let args = unsafe { std::slice::from_raw_parts(fds, count) };
        let args: Vec<_> = args.iter().map(|&fd| fd as usize).collect();
        match worker_handles(inspect, &args) {
            Ok(()) => 0,
            Err(e) => { eprintln!("{e:#}"); 1 }
        }
    }
    platform::role(run)
}

#[cfg(not(target_os = "macos"))]
pub fn worker(inspect: bool) -> Result<()> {
    let args = std::env::args()
        .skip(2)
        .map(|arg| arg.parse::<usize>())
        .collect::<Result<Vec<_>, _>>()?;
    worker_handles(inspect, &args)
}

fn worker_handles(inspect: bool, args: &[usize]) -> Result<()> {
    let play_handles = if cfg!(target_os = "linux") { 6 } else { 5 };
    let dev = !inspect && args.len() == play_handles + 2;
    ensure!(
        args.len()
            == if inspect {
                1
            } else {
                play_handles + 2 * usize::from(dev)
            },
        "invalid worker handles"
    );
    let developer = if dev {
        Some((inherited(args[play_handles])?, inherited(args[play_handles + 1])?))
    } else {
        None
    };
    let file = inherited(args[0])?;
    #[cfg(target_os = "linux")]
    let pictures = (!inspect).then(|| inherited(args[5])).transpose()?;
    #[cfg(target_os = "linux")]
    let delivery_fd = pictures.as_ref().map(std::os::fd::AsRawFd::as_raw_fd);
    #[cfg(target_os = "macos")]
    let pictures = (!inspect).then_some(platform::Receiver);
    #[cfg(windows)]
    let delivery_fd = None;
    #[cfg(not(target_os = "macos"))]
    platform::enter(inspect, delivery_fd)?;
    // The whole cartridge is verified here. Say how far that is, a
    // hundredth at a time, to the console that is launching it.
    let mut told = 0;
    let game = zeus_runtime::open_with(&file, |done, total| {
        let permille = (done as u64 * 1000 / total.max(1) as u64) as u16;
        if !inspect && permille >= told + 10 {
            told = permille;
            let _ = ipc::write(io::stdout().lock(), &ipc::Opening::Verified(permille));
        }
    })?;
    let size = |name: &str| game.file_len(name).unwrap_or(0) as u64;
    ipc::write(io::stdout().lock(), &ipc::Opening::Manifest {
        json: serde_json::to_string(&game.manifest)?,
        program_bytes: size(&game.manifest.entry),
        pipelines_bytes: game.manifest.pipelines.as_deref().map_or(0, size),
    })?;
    // Decode only the chosen mip, in the restricted process. Never load guest
    // code when inspecting a library or parsing an image.
    let cover = game
        .manifest
        .cover
        .as_ref()
        .map(|name| -> Result<_> {
            let data = &game.file(name)?;
            let tex = &game.manifest.textures[name];
            let info = tex.info(data, 0)?;
            let mut level = 0;
            while level + 1 < info.levels && (info.width.max(info.height) >> level) > 384 {
                level += 1
            }
            Ok((
                (info.width >> level).max(1),
                (info.height >> level).max(1),
                serde_bytes::ByteBuf::from(tex.image(data, 0, level, 0)?),
            ))
        })
        .transpose()?;
    ipc::write(io::stdout().lock(), &cover)?;
    if inspect {
        return Ok(());
    }
    let tx = inherited(args[1])?;
    let rx = inherited(args[2])?;
    let input = inherited(args[3])?;
    let sound = inherited(args[4])?;
    #[cfg(target_os = "linux")]
    let receive = {
        let socket = pictures.context("no picture receiver")?;
        move |grant: &ipc::Grant| delivery::receive(&socket, grant)
    };
    #[cfg(target_os = "macos")]
    let receive = {
        let channel = pictures.context("missing Mach receiver")?;
        move |grant: &ipc::Grant| channel.receive(grant.generation)
    };
    #[cfg(windows)]
    // SAFETY: the console duplicated a fresh set into this process and
    // only the console holds the corresponding reply pipe's write end.
    let receive = |grant: &ipc::Grant| unsafe { delivery::receive(grant) };
    if let Some(opts) = ipc::read::<Option<ipc::Launch>>(io::stdin().lock(), 4096)? {
        // Not on the process's first thread: finding that thread's stack
        // means reading /proc, which the sandbox has closed.
        thread::scope(|s| {
            thread::Builder::new()
                .name("cpu 0".into())
                .stack_size(16 << 20)
                // SAFETY: only the launching console owns the write end of rx
                // and the sender of fresh image handles.
                .spawn_scoped(s, || unsafe {
                    zeus_runtime::play(
                        game,
                        io::stdin().lock(),
                        io::stdout().lock(),
                        tx,
                        rx,
                        opts,
                        (input, sound),
                        developer,
                        receive,
                    )
                })?
                .join()
                .map_err(|_| anyhow::anyhow!("the cartridge's thread panicked"))?
        })?;
    }
    Ok(())
}

type SurfaceRequest = (ipc::Surface, crossbeam_channel::Sender<Reply>);

struct DisplayRequests {
    requests: Receiver<SurfaceRequest>,
    // Dropping this endpoint wakes the broker even when a queued request
    // still owns the sender for its answer.
    _until_close: crossbeam_channel::Sender<()>,
}

fn surface_reply(grant: &Receiver<Reply>, closed: &Receiver<()>) -> Result<Reply> {
    crossbeam_channel::select_biased! {
        recv(grant) -> reply => Ok(reply.unwrap_or(Reply::Refused)),
        recv(closed) -> _ => Ok(Reply::Refused),
        default(Duration::from_secs(5)) => anyhow::bail!("display request timed out"),
    }
}

#[derive(Default)]
struct Protocol {
    live: bool,
    share: bool,
    record: bool,
    memory: u64,
    started: bool,
    pending: bool,
    sequence: u64,
    // All grants, including retired generations, count against the session.
    // A worker may keep its own references even after a release.
    issued: u64,
    exported: u64,
    retired: u64,
    shown: Option<ipc::Picture>,
    refused: bool,
}

impl Protocol {
    // The worker finishes preparing pipelines before instantiating the guest,
    // including legacy games which can run constructors before signaling ready.
    fn preparing(&self, launch: &Launching) -> bool {
        self.live && !self.started && launch.part(ipc::stage::PIPELINES) < 1.
    }

    fn allocation(&self) -> Result<(u64, u64)> {
        let limit = (512 << 20).min(self.memory / 4);
        ensure!(self.share && self.issued < 32 && self.exported < limit, "shared image limit reached");
        Ok((self.issued + 1, limit - self.exported))
    }

    fn grant(&mut self, generation: u64, bytes: u64) -> Result<()> {
        let (next, room) = self.allocation()?;
        let count = zeus_gpu::share::SLOTS as u64;
        ensure!(next == generation && bytes > 0 && bytes <= room / count, "invalid image allocation");
        self.issued = generation;
        self.exported += bytes * count;
        Ok(())
    }

    fn accept(&mut self, out: &Output) -> Result<()> {
        if !self.started {
            let start = out.ready.context("worker did not signal readiness")?;
            ensure!((1..=64).contains(&start.ranks) && start.ram_budget_bytes == self.memory
                && out.picture_sequence == 0 && out.audio.is_empty() && out.pipelines.is_empty()
                && out.effects.is_empty() && !out.done && !out.blocked && out.pending_pictures == 0
                && out.driver.is_none() && out.errors == 0 && out.undeclared_pipelines == 0
                && !out.pointer_lock && out.lock_id == 0 && out.keyboard == 0 && out.sensors == 0
                && out.render_us == 0 && out.readback_us == 0,
                "invalid startup message");
            self.started = true;
            return Ok(());
        }
        ensure!(self.pending && out.ready.is_none(), "unexpected worker reply");
        ensure!(self.share || out.picture.is_none(), "shared image without permission");
        ensure!(self.record || out.pipelines.is_empty(), "unexpected pipeline list");
        ensure!(!self.live || out.audio.is_empty(), "unexpected audio on display pipe");
        if out.picture_sequence != 0 {
            ensure!(self.sequence.checked_add(1) == Some(out.picture_sequence), "out of order picture");
            if let Some(picture) = out.picture {
                ensure!(picture.generation > self.retired && picture.generation <= self.issued,
                    "unknown or retired picture generation");
                ensure!(self.shown != Some(picture), "picture slot still on display");
                self.retired = picture.generation - 1;
            } else if let Some(last) = self.shown {
                self.retired = last.generation;
            }
            self.shown = out.picture;
            self.sequence = out.picture_sequence;
        }
        self.pending = false;
        Ok(())
    }
}

fn activate(chosen: &AtomicBool, store: &mut crate::saves::Store, discard_demo: bool) -> Result<()> {
    ensure!(chosen.swap(false, Ordering::AcqRel), "unauthorized preview takeover");
    store.choose(discard_demo)
}

#[derive(Clone)]
struct Fault {
    reason: Arc<OnceLock<String>>,
    wake: crossbeam_channel::Sender<Result<Output>>,
}
impl Fault {
    fn report(&self, reason: String) {
        if self.reason.set(reason.clone()).is_ok() {
            let _ = self.wake.try_send(Err(anyhow::anyhow!("{reason}")));
        }
    }
}

pub struct Session {
    capture: crate::replay::Capture,
    developer: Option<std::thread::JoinHandle<Result<()>>>,
    guest_exit: Arc<OnceLock<u32>>,
    save_thread: Option<thread::JoinHandle<()>>,
    /// Only the shell can authorize publishing the preview overlay.
    chosen: Arc<AtomicBool>,
    /// The end of what the game logged, and whether the console stopped repeating it.
    pub log:Log,
    process: Process,
    pub manifest: Manifest,
    pub digest: String,
    cover: Option<Cover>,
    tx: crossbeam_channel::Sender<Vec<u8>>,
    protocol: Protocol,
    failure: Fault,
    surfaces: Option<DisplayRequests>,
    #[cfg(target_os = "linux")]
    delivery: Option<std::os::unix::net::UnixDatagram>,
    devices: Option<(PipeWriter, io::PipeReader)>,
    ticks: Option<crossbeam_channel::Sender<ipc::InputTick>>,
    pub audio: Option<Receiver<ipc::DeviceOutput>>,
    // Read exactly one frame per command. A worker cannot queue up pixel
    // buffers while the console is idle or still deciding whether to play.
    read_reply: crossbeam_channel::Sender<ipc::Expected>,
    replies: Receiver<Result<Output>>,
    /// A reply waited for (`wait`) and not yet taken.
    early: Option<Result<Output>>,
    saves: Option<(io::PipeReader, PipeWriter)>,
    /// How far the launch is, as the console and the game's process say.
    pub launching: Arc<Launching>,
}
/// How far a launch is, stage by stage (`ipc::stage`), with what the
/// console needs to give each stage its share of the loading bar.
#[derive(Default)]
pub struct Launching {
    stages: [AtomicU16; ipc::stage::COUNT],
    /// Bytes of the packed cartridge, its program and its pipeline list.
    pub cart_bytes: AtomicU64,
    pub program_bytes: AtomicU64,
    pub pipelines_bytes: AtomicU64,
    pub shaders: AtomicU32,
    /// How long the copy and the verification took, in milliseconds.
    pub copy_ms: AtomicU32,
    pub verify_ms: AtomicU32,
    /// The game says how far its own loading is.
    pub reports: AtomicBool,
}
impl Launching {
    /// A stage never goes back.
    pub fn set(&self, stage: usize, permille: u16) {
        self.stages[stage].fetch_max(permille.min(1000), Ordering::Relaxed);
    }
    pub fn part(&self, stage: usize) -> f32 {
        f32::from(self.stages[stage].load(Ordering::Relaxed)) / 1000.
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.surfaces.take();
        if !matches!(self.process.try_wait(), Ok(Some(_))) {
            let _ = self.process.kill();
        }
        let _ = self.process.wait();
        // Release the save lock before a restart, restore or backup.
        if let Some(writer)=self.save_thread.take(){let _=writer.join();}
    }
}
/// Clear away what earlier consoles that did not end in order have left.
pub fn tidy() {
    #[cfg(windows)]
    thread::spawn(platform::sweep);
}
/// Where a large cartridge's snapshot goes when the temporary folder is
/// memory (a tmpfs, as `/tmp` is on a Raspberry Pi): a snapshot there
/// would be taken from the memory the game itself is to have.
pub static CACHE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
fn snapshot_folder(_len: u64) -> Option<&'static Path> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let folder = CACHE.get()?;
        let temp = std::ffi::CString::new(std::env::temp_dir().as_os_str().as_bytes()).ok()?;
        // SAFETY: a terminated path and a structure for the answer.
        let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
        let memory = unsafe { libc::statfs(temp.as_ptr(), &mut fs) } == 0 && fs.f_type as i64 == libc::TMPFS_MAGIC as i64;
        (memory && _len > 256 << 20 && std::fs::create_dir_all(folder).is_ok()).then_some(folder.as_path())
    }
    #[cfg(not(target_os = "linux"))]
    None
}
pub type Log=Arc<Mutex<(String,bool)>>;
/// Repeat a game's log on the console's own, up to `budget` bytes of it. The
/// end is kept however much there was: it says why a game stopped.
fn relay(mut log:impl Read, mut out:impl Write, mut budget:usize, last:&Log) {
    let mut buf=[0;4096];
    while let Ok(n)=log.read(&mut buf){
        if n==0{break}
        let text=String::from_utf8_lossy(&buf[..n]).chars()
            .filter(|c|!c.is_control()||matches!(c,'\n'|'\t')).collect::<String>();
        let cut=budget!=0&&budget<=n;
        if budget!=0 {
            let _=out.write_all(text.as_bytes());
            budget=budget.saturating_sub(n);
        }
        if cut {
            let _=out.write_all(b"\nzeus2: the game's log is cut here; its end is kept\n");
        }
        if let Ok(mut lines)=last.lock(){
            lines.1|=cut;
            lines.0.push_str(&text);
            let old=lines.0.ceil_char_boundary(lines.0.len().saturating_sub(2048));
            lines.0.drain(..old);
        }
    }
}
impl Session {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_while(path, || true)
    }
    pub fn open_while(path: &Path, wanted: impl Fn() -> bool) -> Result<Self> {
        Self::open_role(path, false, Arc::default(), wanted)
    }
    /// As `open_while`, saying in `launching` how far the opening is.
    pub fn open_tracked(path: &Path, launching: Arc<Launching>, wanted: impl Fn() -> bool) -> Result<Self> {
        Self::open_role(path, false, launching, wanted)
    }

    fn open_role(path: &Path, inspect: bool, launching: Arc<Launching>, wanted: impl Fn() -> bool) -> Result<Self> {
        ensure!(wanted(), "opening cancelled");
        ensure!(path.is_file(), "expected a cartridge file");
        let mut src = File::open(path)?;
        let len = src.metadata()?.len();
        let mut dst = match snapshot_folder(len) {
            Some(folder) => tempfile::NamedTempFile::new_in(folder)?,
            None => tempfile::NamedTempFile::new()?,
        };
        ensure!(
            len <= CART_LIMIT && len.saturating_add(64 << 20) <= fs2::available_space(dst.path())?,
            "cartridge exceeds 8 GiB or insufficient temporary disk space"
        );
        let mut hash = Sha256::new();
        let mut buf = vec![0; 1 << 20];
        let mut copied = 0;
        let began = Instant::now();
        launching.cart_bytes.store(len, Ordering::Relaxed);
        loop {
            ensure!(wanted(), "opening cancelled");
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            copied += n as u64;
            ensure!(copied <= len, "cartridge changed during read");
            hash.update(&buf[..n]);
            dst.write_all(&buf[..n])?;
            launching.set(ipc::stage::COPY, (copied * 1000 / len.max(1)) as u16);
        }
        ensure!(copied == len, "incomplete cartridge");
        launching.set(ipc::stage::COPY, 1000);
        launching.copy_ms.store(began.elapsed().as_millis() as u32, Ordering::Relaxed);
        let began = Instant::now();
        let digest = hex::encode(hash.finalize());
        let temp = dst.into_temp_path();
        let file = File::open(&temp)?;
        temp.close()?;
        let (stdin, tx) = io::pipe()?;
        let (mut rx, stdout) = io::pipe()?;
        let (log, stderr) = io::pipe()?;
        let (req, send) = io::pipe()?;
        let (receive, reply) = io::pipe()?;
        let (input, ticks) = io::pipe()?;
        let (sound, audio) = io::pipe()?;
        let mut handles = vec![raw(&stdin), raw(&stdout), raw(&stderr), raw(&file)];
        if !inspect {
            handles.extend([raw(&send), raw(&receive), raw(&input), raw(&audio)]);
        }
        #[cfg(target_os = "linux")]
        let pair = (!inspect).then(delivery::pair).transpose()?;
        #[cfg(target_os = "linux")]
        if let Some((_, child)) = &pair { handles.push(raw(child)); }
        let bridge=crate::developer::prepare(path,inspect)?;
        if let Some(b)=&bridge{handles.extend([raw(&b.input),raw(&b.output)]);}
        let mut process = platform::spawn(&std::env::current_exe()?, &handles, inspect)
            .context("creating restricted player")?;
        let developer=bridge.map(crate::developer::Bridge::start);
        drop((stdin, stdout, stderr, send, receive, input, audio));
        #[cfg(target_os = "linux")]
        let delivery = pair.map(|(parent, _)| parent);
        let (c, replies) = bounded(1);
        let failure = Fault { reason: Default::default(), wake: c.clone() };
        let fault = failure.clone();
        let (commands, outgoing) = bounded::<Vec<u8>>(2);
        // A blocked pipe must not keep the UI from enforcing a deadline.
        thread::spawn(move || {
            let mut pipe = tx;
            for command in outgoing {
                if pipe.write_all(&command).is_err() {
                    fault.report("worker control pipe closed".into());
                    break;
                }
            }
        });
        let messages=Log::default();
        let last=messages.clone();
        thread::spawn(move || relay(log, io::stderr(), 1<<20, &last));
        let (a, b) = bounded(1);
        let (read_reply, read_requests) = bounded(1);
        let track = launching.clone();
        thread::spawn(move || {
            let meta = (|| -> Result<_> {
                // How far the verification is, then what was verified.
                let json = loop {
                    match ipc::read::<ipc::Opening>(&mut rx, 128 << 10)? {
                        ipc::Opening::Verified(permille) => {
                            ensure!(permille <= 1000, "invalid progress");
                            track.set(ipc::stage::VERIFY, permille)
                        }
                        ipc::Opening::Manifest { json, program_bytes, pipelines_bytes } => {
                            track.program_bytes.store(program_bytes, Ordering::Relaxed);
                            track.pipelines_bytes.store(pipelines_bytes, Ordering::Relaxed);
                            break json;
                        }
                    }
                };
                let raw: Option<(u32, u32, serde_bytes::ByteBuf)> =
                    ipc::read(&mut rx, (4 << 20) + 32)?;
                let cover = if let Some((w, h, data)) = raw {
                    ensure!(
                        (1..=1024).contains(&w)
                            && (1..=1024).contains(&h)
                            && data.len() == (w * h * 4) as usize,
                        "invalid cover"
                    );
                    Some(Arc::new((w, h, data.into_vec())))
                } else {
                    None
                };
                let manifest = serde_json::from_str::<Manifest>(&json)?;
                manifest.check()?;
                ensure!(manifest.cover.is_some() == cover.is_some(), "inconsistent cover");
                track.shaders.store(manifest.shaders.len() as u32, Ordering::Relaxed);
                Ok((manifest, cover))
            })();
            if a.send(meta).is_err() || inspect {
                return;
            }
            for expected in read_requests {
                let output = Output::receive(&mut rx, expected).context("reading worker frame");
                let failed = output.is_err();
                if c.send(output).is_err() || failed {
                    return;
                }
            }
        });
        let deadline = Instant::now() + Duration::from_secs(60);
        let info = loop {
            if !wanted() {
                break Err(anyhow::anyhow!("opening cancelled"));
            }
            match b.recv_timeout(Duration::from_millis(8)) {
                Ok(result) => break result,
                Err(crossbeam_channel::RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                Err(e) => break Err(anyhow::anyhow!(e).context("opening cartridge")),
            }
        };
        let (manifest, cover) = match info {
            Ok(m) => m,
            Err(e) => {
                let _ = process.kill();
                let _ = process.wait();
                return Err(e.context(format!("cartridge rejected: {}",messages.lock().unwrap().0.trim())));
            }
        };
        launching.set(ipc::stage::VERIFY, 1000);
        launching.verify_ms.store(began.elapsed().as_millis() as u32, Ordering::Relaxed);
        Ok(Self {
            guest_exit: Default::default(),
            save_thread:None,
            chosen: Default::default(),
            log:messages,
            process,developer,capture:Default::default(),
            manifest,
            cover,
            digest,
            tx: commands,
            protocol: Protocol::default(),
            failure,
            surfaces: None,
            #[cfg(target_os = "linux")]
            delivery,
            replies,
            read_reply,
            early: None,
            saves: (!inspect).then_some((req, reply)),
            devices: (!inspect).then_some((ticks, sound)),
            ticks: None,
            audio: None,
            launching,
        })
    }
    pub fn inspect(path: &Path) -> Result<Metadata> {
        let mut session = Self::open_role(path, true, Arc::default(), || true)?;
        session.wait_for_exit()?;
        Ok((
            session.manifest.clone(),
            session.digest.clone(),
            session.cover.take(),
        ))
    }
    pub fn start(&mut self, root: PathBuf, mut opts: ipc::Launch) -> Result<()> {
        let store = self.capture.start(root, &self.manifest.id, &self.digest, &mut opts)?;
        self.start_with(store, opts)
    }
    pub fn preview(&mut self, root: PathBuf, fresh: bool, mut opts: ipc::Launch) -> Result<()> {
        opts.preview = true;
        self.start_with(crate::saves::Store::preview(root, fresh)?, opts)
    }
    /// Cancel the process immediately. Reap it and drain any IPC off SDL.
    pub fn discard(mut self) {
        self.abort();
        static REAP: std::sync::LazyLock<crossbeam_channel::Sender<Session>> = std::sync::LazyLock::new(|| {
            let (tx, rx) = bounded(2);
            thread::spawn(move || {
                for session in rx {
                    drop(session)
                }
            });
            tx
        });
        let _ = REAP.try_send(self);
    }
    pub fn choose(&self) {
        self.chosen.store(true, Ordering::Release);
    }
    fn start_with(&mut self, mut store: crate::saves::Store, opts: ipc::Launch) -> Result<()> {
        let (mut req, mut reply) = self.saves.take().context("already playing")?;
        let chosen = self.chosen.clone();
        let launching = self.launching.clone();
        let guest_exit = self.guest_exit.clone();
        let allow_share = opts.live && opts.share.is_some();
        self.protocol = Protocol {
            live: opts.live, share: allow_share, record: opts.record_pipelines,
            memory: opts.memory_bytes, ..Default::default()
        };
        let (requests, surfaces) = bounded(1);
        let (until_close, closed) = bounded(0);
        self.surfaces = Some(DisplayRequests { requests: surfaces, _until_close: until_close });
        let fault = self.failure.clone();
        self.save_thread = Some(thread::spawn(move || {
            let mut serve = || -> Result<()> {
                loop {
                    let request = ipc::read::<Request>(&mut req, 4112)?;
                    let result = match request {
                        Request::Exit(status) => {
                            let _ = guest_exit.set(status);
                            continue;
                        }
                        Request::Progress { stage, permille } => {
                            let stage = stage as usize;
                            ensure!((ipc::stage::COMPILE..ipc::stage::COUNT).contains(&stage) && permille <= 1000, "invalid progress");
                            if stage == ipc::stage::GAME {
                                launching.reports.store(true, Ordering::Relaxed);
                            }
                            launching.set(stage, permille);
                            continue;
                        }
                        Request::Surface(desc) => {
                            ensure!(allow_share && desc.valid(), "invalid surface request");
                            let (answer, grant) = bounded(1);
                            // An orderly close drops the display receiver before pagehide.
                            // Refuse pending allocations while leaving the save pipe live.
                            match requests.try_send((desc, answer)) {
                                Err(crossbeam_channel::TrySendError::Disconnected(_)) => Reply::Refused,
                                Err(_) => anyhow::bail!("display unavailable"),
                                Ok(()) => surface_reply(&grant, &closed)?,
                            }
                        }
                        Request::Choose { discard_demo } => {
                            ensure!(fault.reason.get().is_none(), "worker session closed");
                            activate(&chosen, &mut store, discard_demo)?;
                            Reply::Chosen
                        }
                        Request::Save { op, path, size } => {
                            let save = ipc::Save::receive(&mut req, op, path, size)?;
                            ensure!(fault.reason.get().is_none(), "worker session closed");
                            match store.handle(save) {
                                Ok(data) => Reply::Data(data.into()),
                                Err(e) if e.is::<crate::saves::Damaged>() => Reply::Damaged(format!("{e:#}")),
                                Err(_) => Reply::Refused,
                            }
                        }
                    };
                    ipc::write(&mut reply, &result)?;
                }
            };
            if let Err(e) = serve() {
                fault.report(format!("worker broker disconnected: {e}"));
            }
        }));
        let (mut ticks, mut sound) = self.devices.take().context("missing device pipes")?;
        let (send, samples) = bounded::<ipc::InputTick>(ipc::INPUT_HZ as usize);
        let (output, audio) = bounded(8);
        self.ticks = Some(send);
        self.audio = Some(audio);
        let live = opts.live;
        let fault = self.failure.clone();
        // A child that stalls its input pipe cannot stall SDL or the watchdog.
        thread::Builder::new().name("devices".into()).spawn(move || {
            for sample in samples {
                if ipc::write(&mut ticks, &sample).is_err() { break }
                if live {
                    let Ok(batch) = ipc::DeviceOutput::receive(&mut sound) else {
                        fault.report("invalid worker audio or device pipe closed".into());
                        break;
                    };
                    let _ = output.try_send(batch);
                }
            }
        })?;
        let mut data = Vec::new();
        ipc::write(&mut data, &Some(opts))?;
        self.tx.try_send(data).context("launch pipe unavailable")?;
        self.read_reply.try_send(ipc::Expected::Startup).context("worker startup pipe unavailable")
    }
    pub fn playback(&mut self)->Result<Option<Frame>>{
        self.capture.next(self.ticks.as_ref().context("no input pipe")?)
    }
    pub fn sample(&self, tick: ipc::InputTick) -> Result<()> {
        if tick.sequence!=0{self.capture.tick(&tick)?;}
        self.ticks.as_ref().context("no input pipe")?.try_send(tick)
            .map_err(|e| anyhow::anyhow!("cartridge input pipeline: {e}"))
    }
    /// All allocations happen on the SDL thread, including during startup.
    pub fn serve_surface(&mut self, allocate: impl FnOnce(ipc::Surface, u64, u64) -> Result<zeus_gpu::share::Grant>) -> Result<()> {
        if let Some(error) = self.failure.reason.get() { anyhow::bail!("{error}"); }
        let Some((request, answer)) = self.surfaces.as_ref().and_then(|s| s.requests.try_recv().ok()) else {
            return Ok(());
        };
        ensure!(!self.protocol.refused, "repeated request after sharing was refused");
        let ring = self.protocol.allocation().and_then(|(id, room)| allocate(request, id, room));
        let reply = match ring {
            Ok(ring) => {
                self.protocol.grant(ring.generation, ring.bytes)?;
                #[cfg_attr(target_os = "macos", allow(unused_mut))]
                let mut grant = ipc::Grant {
                    generation: ring.generation, bytes: ring.bytes, memory_type: ring.memory_type,
                    #[cfg(windows)]
                    handles: [0; zeus_gpu::share::SLOTS],
                };
                #[cfg(target_os = "macos")]
                self.process.send(&ring.handles, ring.generation)?;
                #[cfg(windows)]
                delivery::send(&self.process, &ring.handles, &mut grant)?;
                #[cfg(target_os = "linux")]
                delivery::send(self.delivery.as_ref().context("no image channel")?, &ring.handles, &mut grant)?;
                Reply::Surface(grant)
            }
            Err(e) => {
                self.protocol.refused = true;
                eprintln!("zeus2: copying pictures: {e:#}");
                Reply::Refused
            }
        };
        answer.try_send(reply).map_err(|_| anyhow::anyhow!("worker abandoned display request"))
    }
    pub fn send(&mut self, frame: &Frame) -> Result<()> {
        ensure!(frame.quit || self.protocol.started && !self.protocol.pending, "overlapping frame requests");
        if !frame.quit && !frame.pump {
            self.capture.frame(frame)?;
        }
        let pump = if frame.pump { self.capture.replay_pump(frame.released) } else { None };
        let frame = pump.as_ref().unwrap_or(frame);
        let mut data = Vec::new();
        ipc::write(&mut data, frame)?;
        self.tx.try_send(data).context("worker control pipe stalled")?;
        if !frame.quit {
            let expected = if self.protocol.record {
                ipc::Expected::Recording
            } else if self.protocol.live {
                ipc::Expected::Live
            } else {
                ipc::Expected::Headless
            };
            self.read_reply.try_send(expected).context("worker reply pipe unavailable")?;
            self.protocol.pending = true;
            if !frame.pump && crate::replay::playing() {
                self.capture.dispatched(self.ticks.as_ref().context("no input pipe")?)?;
            }
        }
        Ok(())
    }
    /// Sleep until the game's reply has come, or for `delay`.
    pub fn wait(&mut self, delay: Duration) -> bool {
        if self.early.is_none() {
            self.early = self.replies.recv_timeout(delay).ok()
        }
        self.early.is_some()
    }
    pub fn receive(&mut self, delay: Duration) -> Result<Option<Output>> {
        let reply = match self.early.take() {
            Some(reply) => Ok(reply),
            None if crate::developer::listener_enabled() && delay > Duration::from_millis(100) => {
                let start = std::time::Instant::now();
                let paused = crate::developer::stopped_time();
                loop {
                    let used = start
                        .elapsed()
                        .saturating_sub(crate::developer::stopped_time().saturating_sub(paused));
                    let wait = delay.saturating_sub(used);
                    match self.replies.recv_timeout(wait.min(Duration::from_millis(50))) {
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) if !wait.is_zero() => continue,
                        reply => break reply,
                    }
                }
            }
            None => self.replies.recv_timeout(delay),
        };
        match reply {
            Ok(Ok(output)) => {
                self.protocol.accept(&output)?;
                self.capture.reply()?;
                Ok(Some(output))
            }
            Ok(Err(e)) => {
                // A closed pipe can precede child exit by a scheduler tick.
                for _ in 0..10 {
                    if let Some(status) = self.process.try_wait()? {
                        return Err(e.context(format!("worker exited with {status}: {}",self.log.lock().unwrap().0.trim())));
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(e)
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                if let Some(error) = self.failure.reason.get() { anyhow::bail!("{error}"); }
                Ok(None)
            }
            Err(_) => anyhow::bail!(
                "worker disconnected (status {:?})",
                self.process.try_wait()?
            ),
        }
    }
    pub fn ready(&mut self, delay: Duration) -> Result<Option<ipc::Startup>> {
        let result = self
            .receive(delay)?
            .map(|v| v.ready.context("worker did not signal readiness"))
            .transpose()?;
        if let Some(ready) = &result {
            self.capture.ranks(ready.ranks)?;
        }
        Ok(result)
    }
    /// Protocol failures and timeouts revoke the session immediately. Only
    /// a normal close should offer the guest a final opportunity to save.
    pub fn abort(&mut self) {
        self.surfaces.take();
        self.failure.report("worker session aborted".into());
        if !matches!(self.process.try_wait(), Ok(Some(_))) {
            let _ = self.process.kill();
        }
    }
    pub fn stop(mut self) -> (Option<u32>, Result<()>) {
        if let Some(error) = self.failure.reason.get().cloned() {
            let status = self.guest_exit.clone();
            drop(self);
            return (status.get().copied(), Err(anyhow::anyhow!("{error}")));
        }
        // A worker still compiling cannot handle pagehide within the save
        // deadline. Preserve any reply or exit it has already sent.
        if self.protocol.preparing(&self.launching) && self.early.is_none()
            && self.replies.is_empty() && matches!(self.process.try_wait(), Ok(None))
        {
            eprintln!("zeus2: cancelled during cartridge preparation");
            drop(self); // Reap the worker and release its save lock before a restart.
            return (None, Ok(()));
        }
        // A presenter may be waiting for a tick or a message inside
        // the outstanding frame. Wake it through the independent pipe.
        self.surfaces.take();
        let _ = self.sample(ipc::InputTick::default());
        let quit =
            self.send(&Frame { width: 0, sequence: 0, quit: true, pump: false, released: 0, locked: false, device_results: Vec::new(), elapsed: 0. });
        let status = self.guest_exit.clone();
        // Prefer the worker's actual failure to a subsequent broken pipe.
        let result = self
            .wait_for_exit()
            .and(quit.context("sending the final save event"))
            .and(self.capture.finish());
        drop(self); // Join the broker thread before reading its last message.
        (status.get().copied(), result)
    }
    fn wait_for_exit(&mut self) -> Result<()> {
        // As long as a game has to save in, once told that it is closing.
        let deadline = Instant::now() + Duration::from_millis(ipc::QUIT_GRACE_MS);
        loop {
            if let Some(code) = self.process.try_wait()? {
                let bridge = self.developer.take().map(|d| d.join());
                ensure!(code == 0, "worker exited with {code}: {}", self.log.lock().unwrap().0.trim());
                if let Some(result) = bridge {
                    result.map_err(|_| anyhow::anyhow!("developer bridge stopped unexpectedly"))??;
                }
                return Ok(());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            ensure!(!left.is_zero(), "worker shutdown timed out after {} ms", ipc::QUIT_GRACE_MS);
            thread::sleep(left.min(Duration::from_millis(5)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queued_surface_request_cannot_block_pagehide_saves() {
        let (requests, surfaces) = bounded(1);
        let (until_close, closed) = bounded(0);
        let display = DisplayRequests { requests: surfaces, _until_close: until_close };
        let (answer, grant) = bounded(1);
        requests.try_send((ipc::Surface { width: 640, height: 360, mutable: false }, answer)).unwrap();
        drop(display);
        assert!(matches!(surface_reply(&grant, &closed), Ok(Reply::Refused)));
    }

    #[test]
    fn cancel_only_before_the_live_guest_can_run() {
        let mut protocol = Protocol::default();
        let launch = Launching::default();
        assert!(!protocol.preparing(&launch));
        protocol.live = true;
        launch.set(ipc::stage::COMPILE, 500);
        assert!(protocol.preparing(&launch));
        launch.set(ipc::stage::PIPELINES, 999);
        assert!(protocol.preparing(&launch));
        launch.set(ipc::stage::PIPELINES, 1000);
        assert!(!protocol.preparing(&launch));
        protocol.started = true;
        assert!(!protocol.preparing(&Launching::default()));
    }

    #[test]
    fn only_the_console_can_publish_a_preview_once() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("slot.zst");
        let mut store = crate::saves::Store::preview(path.clone(), false)?;
        let chosen = AtomicBool::new(false);
        store.handle(ipc::Save { op: ipc::SaveOp::Write, path: "a".into(), bytes: vec![1] })?;
        assert!(activate(&chosen, &mut store, false).is_err());
        assert!(activate(&chosen, &mut store, true).is_err());
        assert!(!path.exists());
        chosen.store(true, Ordering::Release);
        activate(&chosen, &mut store, false)?;
        assert!(!chosen.load(Ordering::Acquire));
        assert!(activate(&chosen, &mut store, false).is_err());
        drop(store);
        let mut saved = crate::saves::Store::open(path)?;
        assert_eq!(saved.handle(ipc::Save { op: ipc::SaveOp::Read, path: "a".into(), bytes: vec![] })?, [1]);
        Ok(())
    }

    #[test]
    fn shared_slots_require_live_grants_and_charge_retired_memory() -> Result<()> {
        let mut p = Protocol { live: true, share: true, started: true, memory: 65536, ..Default::default() };
        let picture = |p: &mut Protocol, generation, slot| {
            p.pending = true;
            let out = Output {
                picture_sequence: p.sequence + 1,
                picture: Some(ipc::Picture { generation, slot }),
                ..Default::default()
            };
            p.accept(&out)
        };
        assert!(picture(&mut p, 1, 0).is_err());
        assert!(p.grant(2, 1).is_err());
        assert!(p.grant(1, u64::MAX).is_err());
        p.grant(1, 2048)?;
        picture(&mut p, 1, 0)?;
        assert!(picture(&mut p, 1, 0).is_err());
        picture(&mut p, 1, 1)?;
        picture(&mut p, 1, 0)?;
        p.grant(2, 2048)?;
        picture(&mut p, 2, 0)?;
        assert!(picture(&mut p, 1, 1).is_err());
        assert!(p.allocation().is_err());
        p.pending = true;
        p.accept(&Output { width: 1, height: 1, picture_sequence: p.sequence + 1, ..Default::default() })?;
        assert!(picture(&mut p, 2, 1).is_err());
        Ok(())
    }

    #[test]
    fn a_broker_failure_wakes_a_waiter_even_during_startup() {
        let (wake, replies) = bounded(1);
        let fault = Fault { reason: Default::default(), wake };
        fault.report("invalid request".into());
        fault.report("pipe closed".into());
        assert!(matches!(replies.try_recv(), Ok(Err(_))));
        assert_eq!(fault.reason.get().unwrap(), "invalid request");
    }

    #[test]
    fn one_startup_one_reply_per_frame_and_ordered_pictures() {
        let mut protocol = Protocol { live: true, memory: 65536, ..Default::default() };
        let mut start = Output::default();
        assert!(protocol.accept(&start).is_err());
        let ready = ipc::Startup { ranks: 1, ram_budget_bytes: protocol.memory, ..Default::default() };
        for bad in [ipc::Startup { ranks: 65, ..ready }, ipc::Startup { ram_budget_bytes: 1, ..ready }] {
            start.ready = Some(bad);
            assert!(protocol.accept(&start).is_err());
        }
        start.ready = Some(ready);
        start.pointer_lock = true;
        assert!(protocol.accept(&start).is_err());
        start.pointer_lock = false;
        protocol.accept(&start).unwrap();
        assert!(protocol.accept(&Output::default()).is_err());
        protocol.pending = true;
        assert!(protocol.accept(&start).is_err());
        for invalid in [
            Output { audio: vec![0; 8], ..Default::default() },
            Output { pipelines: vec![1], ..Default::default() },
            Output { picture: Some(ipc::Picture { generation: 1, slot: 0 }), picture_sequence: 1, ..Default::default() },
        ] {
            assert!(protocol.accept(&invalid).is_err());
        }
        let mut frame = Output { width: 1, height: 1, picture_sequence: 1, ..Default::default() };
        protocol.accept(&frame).unwrap();
        assert!(!protocol.pending);
        protocol.pending = true;
        assert!(protocol.accept(&frame).is_err());
        frame.picture_sequence = 3;
        assert!(protocol.accept(&frame).is_err());
        frame.picture_sequence = 2;
        protocol.accept(&frame).unwrap();
    }

    #[test]
    fn a_long_log_is_cut_but_keeps_why_the_game_stopped() {
        let mut text = "frame\n".repeat(1000).into_bytes();
        text.extend(b"trap: unreachable\n");
        let (log, mut out) = (Log::default(), vec![]);
        relay(&text[..], &mut out, 600, &log);
        let (tail, cut) = log.lock().unwrap().clone();
        assert!(cut && tail.ends_with("trap: unreachable\n") && tail.len() <= 2048);
        let out = String::from_utf8(out).unwrap();
        assert!(out.len() < 5000 && out.ends_with("its end is kept\n") && !out.contains("trap"));
        let (log, mut out) = (Log::default(), vec![]);
        relay(&b"hello\x07\n"[..], &mut out, 600, &log);
        assert_eq!((out, log.lock().unwrap().clone()), (b"hello\n".to_vec(), ("hello\n".into(), false)));
    }
}
