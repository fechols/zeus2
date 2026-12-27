//! Every full player starts cartridge code in a restricted copy of itself.
//! The parent owns the paths, permissions and save files. The worker
//! gets pipes and one read-only file. Never retry in the parent on failure.
#[cfg(target_os = "linux")]
#[path = "sandbox/linux.rs"]
mod platform;
#[cfg(windows)]
#[path = "sandbox/windows.rs"]
mod platform;
pub use platform::Process;

use anyhow::{Context, Result, ensure};
use crossbeam_channel::{Receiver, bounded};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, PipeWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use zeus_cart::Manifest;
use zeus_runtime::ipc::{self, Frame, Output, Reply, Request};
/// The hard ceiling on a cartridge's process: 80% of physical RAM, so a
/// buggy or oversized cart fails on its own and leaves the system standing.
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

pub fn worker() -> Result<()> {
    let args = std::env::args()
        .skip(2)
        .map(|arg| arg.parse::<usize>())
        .collect::<Result<Vec<_>, _>>()?;
    ensure!(args.len() == 5, "invalid worker handles");
    let file = inherited(args[0])?;
    let tx = inherited(args[1])?;
    let rx = inherited(args[2])?;
    let input = inherited(args[3])?;
    let sound = inherited(args[4])?;
    platform::enter()?;
    let game = zeus_runtime::open(&file)?;
    ipc::write(io::stdout().lock(), &serde_json::to_string(&game.manifest)?)?;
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
    if let Some(opts) = ipc::read::<Option<ipc::Launch>>(io::stdin().lock(), 512)? {
        // Not on the process's first thread: finding that thread's stack
        // means reading /proc, which the sandbox has closed.
        thread::scope(|s| {
            thread::Builder::new()
                .name("cpu 0".into())
                .stack_size(16 << 20)
                .spawn_scoped(s, || zeus_runtime::play(game, io::stdin().lock(), io::stdout().lock(), tx, rx, opts, (input, sound)))?
                .join()
                .map_err(|_| anyhow::anyhow!("the cartridge's thread panicked"))?
        })?;
    }
    Ok(())
}

pub struct Session {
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
    tx: PipeWriter,
    devices: Option<(PipeWriter, io::PipeReader)>,
    ticks: Option<crossbeam_channel::Sender<ipc::InputTick>>,
    pub audio: Option<Receiver<ipc::DeviceOutput>>,
    replies: Receiver<Result<Output>>,
    /// A reply waited for (`wait`) and not yet taken.
    early: Option<Result<Output>>,
    saves: Option<(io::PipeReader, PipeWriter)>,
    /// How much of the game is ready to play, of 100, as its process says.
    pub progress: Arc<AtomicU8>,
}
impl Drop for Session {
    fn drop(&mut self) {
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
        ensure!(wanted(), "opening cancelled");
        ensure!(path.is_file(), "expected a cartridge file");
        let mut src = File::open(path)?;
        let len = path.metadata()?.len();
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
        }
        ensure!(copied == len, "incomplete cartridge");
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
        let mut process = platform::spawn(
            &std::env::current_exe()?,
            &[
                raw(&stdin),
                raw(&stdout),
                raw(&stderr),
                raw(&file),
                raw(&send),
                raw(&receive),
                raw(&input),
                raw(&audio),
            ],
        )
        .context("creating restricted player")?;
        drop((stdin, stdout, stderr, send, receive, input, audio));
        let messages=Log::default();
        let last=messages.clone();
        thread::spawn(move || relay(log, io::stderr(), 1<<20, &last));
        let (a, b) = bounded(1);
        let (c, replies) = bounded(1);
        thread::spawn(move || {
            let meta = (|| -> Result<_> {
                let json = ipc::read::<String>(&mut rx, 512 << 10)?;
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
                // Checked here as the game's own process checked it: that
                // process is trusted no more than the game it has read.
                let manifest = serde_json::from_str::<Manifest>(&json)?;
                manifest.check()?;
                Ok((manifest, cover))
            })();
            if a.send(meta).is_err() {
                return;
            }
            loop {
                let output = Output::receive(&mut rx).context("reading worker frame");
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
        Ok(Self {
            guest_exit: Default::default(),
            save_thread:None,
            chosen: Default::default(),
            log:messages,
            process,
            manifest,
            cover,
            digest,
            tx,
            replies,
            early: None,
            saves: Some((req, reply)),
            devices: Some((ticks, sound)),
            ticks: None,
            audio: None,
            progress: Default::default(),
        })
    }
    pub fn inspect(path: &Path) -> Result<Metadata> {
        let mut session = Self::open(path)?;
        ipc::write(&mut session.tx, &Option::<ipc::Launch>::None)?;
        session.wait_for_exit()?;
        Ok((
            session.manifest.clone(),
            session.digest.clone(),
            session.cover.take(),
        ))
    }
    pub fn start(&mut self, root: PathBuf, opts: ipc::Launch) -> Result<()> {
        self.start_with(crate::saves::Store::open(root)?, opts)
    }
    pub fn preview(&mut self, root: PathBuf, fresh: bool, mut opts: ipc::Launch) -> Result<()> {
        opts.preview = true;
        self.start_with(crate::saves::Store::preview(root, fresh)?, opts)
    }
    /// Cancel the process immediately. Reap it and drain any IPC off SDL.
    pub fn discard(mut self) {
        let _ = self.process.kill();
        static REAP: std::sync::LazyLock<crossbeam_channel::Sender<Session>> = std::sync::LazyLock::new(|| {
            let (tx, rx) = crossbeam_channel::unbounded();
            thread::spawn(move || {
                for session in rx {
                    drop(session)
                }
            });
            tx
        });
        let _ = REAP.send(self);
    }
    pub fn choose(&self) {
        self.chosen.store(true, Ordering::Release);
    }
    fn start_with(&mut self, mut store: crate::saves::Store, opts: ipc::Launch) -> Result<()> {
        let (mut req, mut reply) = self.saves.take().context("already playing")?;
        let chosen = self.chosen.clone();
        let progress = self.progress.clone();
        let guest_exit = self.guest_exit.clone();
        self.save_thread=Some(thread::spawn(move || {
            while let Ok(request) = ipc::read::<Request>(&mut req, ipc::QUOTA + 4096) {
                if request.op == "exit_status" {
                    if let Ok(bytes) = request.bytes.try_into() {
                        let _ = guest_exit.set(u32::from_le_bytes(bytes));
                    }
                    continue;
                }
                if request.op == "progress" {
                    // Said, not asked: there is no reply.
                    progress.store(request.bytes.first().map_or(0, |p| *p.min(&100)), Ordering::Relaxed);
                    continue;
                }
                let result = match request.op.as_str() {
                    "choose" | "discard_demo" if chosen.swap(false, Ordering::AcqRel) => {
                        store.choose(request.op == "discard_demo").map(|()| vec![])
                    }
                    _ => store.handle(request),
                };
                let result = match result {
                    Ok(data) => Reply::Data(data.into()),
                    Err(e) if e.is::<crate::saves::Damaged>() => Reply::Damaged(format!("{e:#}")),
                    Err(_) => Reply::Refused,
                };
                if ipc::write(&mut reply, &result).is_err() {
                    break;
                }
            }
        }));
        let (mut ticks, mut sound) = self.devices.take().context("missing device pipes")?;
        let (send, samples) = bounded::<ipc::InputTick>(ipc::INPUT_HZ as usize);
        let (output, audio) = bounded(8);
        self.ticks = Some(send);
        self.audio = Some(audio);
        let live = opts.live;
        // A child that stalls its input pipe cannot stall SDL or the watchdog.
        thread::Builder::new().name("devices".into()).spawn(move || {
            for sample in samples {
                if ipc::write(&mut ticks, &sample).is_err() { break }
                if live {
                    let Ok(batch) = ipc::read::<ipc::DeviceOutput>(&mut sound, 128 << 10) else { break };
                    if !batch.audio.len().is_multiple_of(8) { break }
                    let _ = output.try_send(batch);
                }
            }
        })?;
        ipc::write(&mut self.tx, &Some(opts))
    }
    pub fn sample(&self, tick: ipc::InputTick) -> Result<()> {
        self.ticks.as_ref().context("no input pipe")?.try_send(tick)
            .map_err(|e| anyhow::anyhow!("cartridge input pipeline: {e}"))
    }
    /// A handle of the game's process (a shared picture's memory), as one of this process's.
    pub fn adopt(&self, handle: u64) -> io::Result<u64> {
        self.process.adopt(handle)
    }
    pub fn send(&mut self, frame: &Frame) -> Result<()> {
        ipc::write(&mut self.tx, frame)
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
            None => self.replies.recv_timeout(delay),
        };
        match reply {
            Ok(Ok(output)) => Ok(Some(output)),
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
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => Ok(None),
            Err(_) => anyhow::bail!(
                "worker disconnected (status {:?})",
                self.process.try_wait()?
            ),
        }
    }
    pub fn ready(&mut self, delay: Duration) -> Result<Option<ipc::Startup>> {
        self.receive(delay)?.map(|v| v.ready.context("worker did not signal readiness")).transpose()
    }
    pub fn stop(mut self) -> (Option<u32>, Result<()>) {
        // A presenter may be waiting for a tick or a message inside
        // the outstanding frame. Wake it through the independent pipe.
        let _ = self.sample(ipc::InputTick::default());
        let quit =
            self.send(&Frame { sequence: 0, quit: true, pump: false, released: 0, device_results: Vec::new(), elapsed: 0. });
        let status = self.guest_exit.clone();
        // Prefer the worker's actual failure to a subsequent broken pipe.
        let result = self.wait_for_exit().and(quit.context("sending the final save event"));
        drop(self); // Join the broker thread before reading its last message.
        (status.get().copied(), result)
    }
    fn wait_for_exit(&mut self) -> Result<()> {
        // As long as a game has to save in, once told that it is closing.
        let deadline = Instant::now() + Duration::from_millis(ipc::QUIT_GRACE_MS);
        loop {
            if let Some(code) = self.process.try_wait()? {
                ensure!(code == 0, "worker exited with {code}: {}", self.log.lock().unwrap().0.trim());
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
