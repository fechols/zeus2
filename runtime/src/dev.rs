//! Developer protocols live behind launcher-owned pipes, never a guest socket.
mod dap;
mod gdb;
pub(crate) mod inspect;
pub(crate) mod profile;
mod symbols;
mod websocket;
use crate::{Shared, debug::Debug, ipc};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::*},
        mpsc,
    },
    time::{Duration, Instant},
};
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum Protocol {
    #[default]
    None,
    Inspector,
    Gdb,
    Dap,
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default)]
pub struct Config {
    pub protocol: Protocol,
    pub port: u16,
    pub wait: bool,
    pub profile: bool,
    pub export: bool,
    pub frame_log: bool,
}
impl Config {
    pub fn active(self) -> bool {
        self.protocol != Protocol::None || self.profile || self.frame_log
    }
}
#[derive(Serialize, Deserialize)]
pub enum Message {
    Open(u64),
    Data(u64, #[serde(with = "serde_bytes")] Vec<u8>),
    Close(u64),
    Pause(bool),
    Profile(#[serde(with = "serde_bytes")] Vec<u8>),
}
type Output = Arc<Mutex<File>>;
fn send(out: &Output, m: Message) -> io::Result<()> {
    ipc::write(&mut *out.lock().unwrap(), &m).map_err(io::Error::other)
}
struct Stream {
    id: u64,
    out: Output,
    rx: mpsc::Receiver<Vec<u8>>,
    pending: io::Cursor<Vec<u8>>,
    nonblocking: bool,
}
impl Stream {
    fn set_nonblocking(&mut self, b: bool) -> io::Result<()> {
        self.nonblocking = b;
        Ok(())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        let _ = send(&self.out, Message::Close(self.id));
    }
}
impl Read for Stream {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.pending.position() == self.pending.get_ref().len() as u64 && !b.is_empty() {
            self.pending = io::Cursor::new(if self.nonblocking {
                match self.rx.try_recv() {
                    Ok(v) => v,
                    Err(mpsc::TryRecvError::Empty) => return Err(io::ErrorKind::WouldBlock.into()),
                    Err(_) => return Ok(0),
                }
            } else {
                self.rx.recv().unwrap_or_default()
            });
        }
        self.pending.read(b)
    }
}
impl Write for Stream {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let n = b.len().min(32768);
        if n > 0 {
            send(&self.out, Message::Data(self.id, b[..n].to_vec()))?;
        }
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
#[derive(Default)]
pub(crate) struct Tools {
    config: Config,
    io: Mutex<Option<File>>,
    output: Option<Output>,
    pub inspector: Option<Arc<inspect::DevTools>>,
    pub profile: Option<Arc<profile::Profile>>,
    symbols: Option<Arc<[u8]>>,
    paused: Mutex<(Option<Instant>, Duration)>,
    js_stops: std::sync::atomic::AtomicUsize,
}
impl Tools {
    pub fn new(io: Option<(File, File)>, program: &[u8], kind: zeus_cart::Kind) -> Result<(Self, Option<Debug>)> {
        let Some((mut input, output)) = io else {
            return Ok((Self::default(), None));
        };
        let config: Config = ipc::read(&mut input, 4096)?;
        let external = ipc::read::<serde_bytes::ByteBuf>(&mut input, (256 << 20) + 16)?.into_vec();
        let js = kind == zeus_cart::Kind::Js;
        let wasm = matches!(config.protocol, Protocol::Dap | Protocol::Gdb);
        ensure!(!js || !wasm, "use --inspect for JavaScript");
        ensure!(
            js || config.protocol != Protocol::Inspector,
            "use --dap or --gdb for WebAssembly"
        );
        let symbols = if js || (!wasm && !config.profile) {
            None
        } else if external.is_empty() {
            Some(Arc::<[u8]>::from(program))
        } else {
            ensure!(
                symbols::Symbols::of(&external).is_ok_and(|s| s.matches(program)),
                "mismatched debug module"
            );
            Some(Arc::from(external))
        };
        let debug = wasm.then(|| Debug::new(128, symbols.clone().unwrap(), config.wait));
        let locations = profile::Locations::default();
        let profile = config
            .profile
            .then(|| Arc::new(profile::Profile::new(Arc::new(locations), Some(1000))));
        let inspector = (config.protocol == Protocol::Inspector).then(|| inspect::DevTools::new(config.wait));
        Ok((
            Self {
                config,
                io: Mutex::new(Some(input)),
                output: Some(Arc::new(Mutex::new(output))),
                inspector,
                profile,
                symbols,
                ..Self::default()
            },
            debug,
        ))
    }
    pub fn frame_log(&self) -> bool {
        self.config.frame_log
    }
    pub fn locations(&mut self) -> Option<&mut profile::Locations> {
        Arc::get_mut(&mut Arc::get_mut(self.profile.as_mut()?)?.locations)
    }
    pub fn start(&self, sh: &Arc<Shared>) -> Result<()> {
        if let Some(prof) = self.profile.clone() {
            prof.collect(self.config.export);
            std::thread::spawn(move || prof.run());
        }
        let Some(mut input) = self.io.lock().unwrap().take() else {
            return Ok(());
        };
        if self.config.protocol == Protocol::None {
            return Ok(());
        }
        let weak = Arc::downgrade(sh);
        let output = self.output.clone().unwrap();
        let config = self.config;
        std::thread::Builder::new().name("debug".into()).spawn(move || {
            let mut clients = HashMap::new();
            let busy = Arc::new(AtomicBool::new(false));
            while let Ok(message) = ipc::read::<Message>(&mut input, 65536) {
                match message {
                    Message::Open(id) => {
                        let Some(sh) = weak.upgrade() else { break };
                        let (tx, rx) = mpsc::sync_channel(128);
                        let stream = Stream {
                            id,
                            out: output.clone(),
                            rx,
                            pending: Default::default(),
                            nonblocking: false,
                        };
                        let exclusive = config.protocol != Protocol::Inspector;
                        if clients.len() >= 8 || exclusive && busy.swap(true, AcqRel) {
                            continue;
                        }
                        clients.insert(id, tx);
                        let busy = busy.clone();
                        std::thread::spawn(move || {
                            match config.protocol {
                                Protocol::Inspector => {
                                    let _ = websocket::serve(
                                        stream,
                                        &format!("127.0.0.1:{}", config.port),
                                        "/zeus",
                                        sh.tools.inspector.as_ref().unwrap(),
                                    );
                                }
                                Protocol::Gdb => {
                                    if let Err(e) = gdb::session(&sh, stream) {
                                        eprintln!("gdb: {e}");
                                    }
                                }
                                Protocol::Dap => {
                                    if let Err(e) = dap::session(&sh, stream) {
                                        eprintln!("dap: {e}");
                                    }
                                }
                                _ => (),
                            }
                            if exclusive {
                                sh.debug_detach();
                                busy.store(false, Release);
                            }
                        });
                    }
                    Message::Data(id, data) => {
                        if let Some(tx) = clients.get(&id)
                            && tx.try_send(data).is_err()
                        {
                            clients.remove(&id);
                        }
                    }
                    Message::Close(id) => {
                        clients.remove(&id);
                    }
                    _ => break,
                }
            }
        })?;
        Ok(())
    }
    pub fn inspector_stopped(&self) -> bool {
        self.js_stops.load(Acquire) != 0
    }
    pub fn inspector_pause(&self, sh: &Shared, on: bool) {
        let changed = if on {
            self.js_stops.fetch_add(1, AcqRel) == 0
        } else {
            self.js_stops.fetch_sub(1, AcqRel) == 1
        };
        if changed {
            self.pause(sh, on);
            if let Some(root) = &self.inspector {
                root.nudge(on);
                for (_, _, _, child) in root.targets() {
                    child.nudge(on);
                }
            }
        }
    }
    pub fn pause(&self, sh: &Shared, on: bool) {
        let mut p = self.paused.lock().unwrap();
        if on == p.0.is_some() {
            return;
        }
        if on {
            p.0 = Some(Instant::now())
        } else if let Some(t) = p.0.take() {
            p.1 += t.elapsed()
        }
        drop(p);
        sh.physics.pause(on);
        sh.audio.debug_pause(on);
        if let Some(out) = &self.output {
            let _ = send(out, Message::Pause(on));
        }
    }
    pub fn stopped(&self) -> Duration {
        if self.config.protocol == Protocol::None {
            return Duration::ZERO;
        }
        let p = self.paused.lock().unwrap();
        p.1 + p.0.map_or(Duration::ZERO, |t| t.elapsed())
    }
    pub fn finish(&self) {
        let Some(prof) = &self.profile else { return };
        prof.stop();
        let symbols = self.symbols.as_deref().and_then(|v| symbols::Symbols::of(v).ok());
        eprint!("{}", prof.report(symbols.as_ref(), 20));
        if !self.config.export {
            return;
        }
        let mut frames = vec![];
        let mut indices = HashMap::new();
        let mut profiles = std::collections::BTreeMap::<usize, (Vec<Vec<usize>>, Vec<u64>)>::new();
        for stack in prof.take() {
            let (samples, weights) = profiles.entry(stack.cpu).or_default();
            let mut ids = vec![];
            for &p in stack.places.iter().rev() {
                ids.push(*indices.entry(p).or_insert_with(||{
                let f=prof.frames(p,symbols.as_ref()).remove(0);
                frames.push(serde_json::json!({"name":f.function.unwrap_or_else(||"?".into()),"file":f.file.unwrap_or_default(),"line":f.line}));
                frames.len()-1
            }));
            }
            samples.push(ids);
            weights.push(stack.samples);
        }
        let profiles:Vec<_>=profiles.into_iter().map(|(id,(samples,weights))|serde_json::json!({
        "type":"sampled","name":format!("Zeus {id}"),"unit":"milliseconds","startValue":0,"endValue":weights.iter().sum::<u64>(),"samples":samples,"weights":weights
    })).collect();
        let data=serde_json::to_vec(&serde_json::json!({"$schema":"https://www.speedscope.app/file-format-schema.json","shared":{"frames":frames},"profiles":profiles})).unwrap();
        if data.len() <= (16 << 20) - 16 {
            let _ = send(self.output.as_ref().unwrap(), Message::Profile(data));
        }
    }
}
