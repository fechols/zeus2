//! What a cartridge imports. `web.*` is what the SDK's `web.h` builds the
//! W3C interfaces on; the rest is the little of WASI the C library itself
//! needs. Every function takes and returns raw 64-bit words.
use crate::{Call, Closed, compression, fonts, ipc};
use anyhow::{Result, anyhow, ensure};
use std::sync::{Arc, Mutex, atomic::Ordering::*};

pub(crate) type Host = fn(&mut Call<'_>, &[u64]) -> Result<u64>;

const BADF: u64 = 8;
const NOSYS: u64 = 52;

pub(crate) fn import(ns: &str, name: &str) -> Option<Host> {
    Some(match (ns, name) {
        ("web", "now") => now,
        ("web", "log") => log,
        ("web", "close") => close,
        ("web", "hidden") => hidden,
        ("web", "language") => language,
        // `window.innerWidth` and `innerHeight`: the picture the player chose.
        ("web", "inner") => |c, a| Ok(if a[0] == 0 { c.data.launch.width } else { c.data.launch.height } as u64),
        ("web", "asset") => asset,
        ("web", "fonts") => |c, a| give(c, &fonts::records(), a[0], a[1]),
        ("web", "font") => font,
        ("web", "estimate") => estimate,
        ("web", "key_label") => key_label,
        ("web", "compression") => compression,
        ("web", "file_read") => file_read,
        ("web", "file_write") => file_write,
        ("web", "file_remove") => file_remove,
        ("web", "file_mkdir") => |c, a| Ok(store(c, "mkdir", text(c, a[0], a[1])?, vec![])?.is_some() as u64),
        ("web", "file_list") => file_list,
        ("web", "gamepads") => gamepads,
        ("web", "input_tick") => super::input::tick,
        ("web", "event") => event,
        ("web", "effect") => effect,
        ("web", "pointer_lock") => pointer_lock,
        ("web", "keyboard") => keyboard,
        ("web", "sensor") => sensor,
        ("web", "sensor_read") => sensor_read,
        ("web", "wgpu") => wgpu,
        ("web", "audio") => audio,
        ("web", "codecs") => codecs,
        ("zeus", "rank") => |c, _| Ok(c.data.rank as u64),
        ("zeus", "ranks") => |c, _| Ok(c.data.team.as_ref().map_or(1, |t| t.bus.memories.len() as u64)),
        ("zeus", "frame_rank") => |c, a| Ok(c.data.team.as_ref().filter(|_| !c.data.helper)
            .map_or(-2, |t| t.presenter(a[0] as usize)) as u64),
        ("zeus", "turbo") => super::turbo::message,
        ("zeus", "wait") => |c, a| Ok(c.memory.wait(a[0], a[1] as u32 as u64, false, a[2] as i64)? as u64),
        ("zeus", "wake") => |c, a| Ok(c.memory.notify(a[0], a[1] as u32)? as u64),
        ("zeus", "cpu_free") => |_, _| Ok(0),
        ("wasi", "thread-spawn") => |c, a| {
            let worklet = if c.data.helper { 0 } else { std::mem::take(&mut c.data.worklet) };
            Ok(c.data.spawn(c.memory, a[0], c.data.rank, worklet) as u32 as u64)
        },
        ("wasi_snapshot_preview1", "clock_time_get") => clock,
        ("wasi_snapshot_preview1", "fd_write") => fd_write,
        ("wasi_snapshot_preview1", "random_get") => random,
        ("wasi_snapshot_preview1", "proc_exit") => |c, a| {
            c.data.report_exit(a[0] as u32);
            if a[0] as u32 != 0 {
                c.data.fault.lock().unwrap().get_or_insert(format!("the game exited with status {}", a[0] as u32));
            }
            close(c, a)
        },
        ("wasi_snapshot_preview1", "sched_yield") => |_, _| {
            std::thread::yield_now();
            Ok(0)
        },
        // No arguments and no environment: two zero counts.
        ("wasi_snapshot_preview1", "args_sizes_get" | "environ_sizes_get") => |c, a| {
            c.memory.write(a[0], &[0; 4])?;
            c.memory.write(a[1], &[0; 4])?;
            Ok(0)
        },
        ("wasi_snapshot_preview1", "args_get" | "environ_get") => |_, _| Ok(0),
        // stdout and stderr are a terminal's, so that the C library gives
        // each line of a `printf` over as it ends, not at an exit that may
        // never come: a character device, with no seeking.
        ("wasi_snapshot_preview1", "fd_fdstat_get") => |c, a| {
            if !matches!(a[0], 1 | 2) {
                return Ok(BADF);
            }
            let mut stat = [0; 24];
            stat[0] = 2;
            c.memory.write(a[1], &stat)?;
            Ok(0)
        },
        // stdio's descriptors are all there is: no file is ever open.
        ("wasi_snapshot_preview1", n) if n.starts_with("fd_") || n.starts_with("path_") => |_, _| Ok(BADF),
        ("wasi_snapshot_preview1", n) if !n.starts_with("sock_") => |_, _| Ok(NOSYS),
        _ => return None,
    })
}

fn bytes(c: &Call<'_>, at: u64, len: u64) -> Result<Vec<u8>> {
    ensure!(len <= ipc::QUOTA as u64, "too long");
    let mut v = vec![0; len as usize];
    c.memory.read(at, &mut v)?;
    Ok(v)
}
fn text(c: &Call<'_>, at: u64, len: u64) -> Result<String> {
    ensure!(len <= 4096, "name too long");
    Ok(String::from_utf8(bytes(c, at, len)?)?)
}
/// Copy what fits of `data` and answer its whole length.
fn give(c: &Call<'_>, data: &[u8], to: u64, room: u64) -> Result<u64> {
    c.memory.write(to, &data[..data.len().min(room as usize)])?;
    Ok(data.len() as u64)
}

/// `performance.now()`.
fn now(c: &mut Call<'_>, _: &[u64]) -> Result<u64> {
    Ok((c.data.start.elapsed().as_secs_f64() * 1000.).to_bits())
}
/// `console.log`.
fn log(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    eprintln!("{}", String::from_utf8_lossy(&bytes(c, a[0], a[1].min(65536))?));
    Ok(0)
}
/// `window.close()`, and the C library's `exit`.
fn close(c: &mut Call<'_>, _: &[u64]) -> Result<u64> {
    c.data.finish();
    Err(Closed.into())
}
/// `document.hidden`.
fn hidden(c: &mut Call<'_>, _: &[u64]) -> Result<u64> {
    Ok(c.data.input.state.lock().unwrap().hidden as u64)
}
/// `navigator.language`.
fn language(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    give(c, c.data.launch.locale.as_bytes(), a[0], a[1])
}
/// `fetch` of a file in the cartridge: (url, length, offset, to, room).
/// Answers the file's size, or -1 if it has no such file.
///
/// A texture of the manifest is one picture for every GPU. `name?info` is
/// its `TextureInfo` for this console, and `name?level=N&layer=M` that
/// image as the blocks or pixels this console's GPU reads.
fn asset(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let url = text(c, a[0], a[1])?;
    let (name, query) = url.split_once('?').unwrap_or((&url, ""));
    let game = &c.data.game;
    let Some(size) = game.file_len(name) else {
        return Ok(u64::MAX);
    };
    if let Some(texture) = game.manifest.textures.get(name).filter(|_| !query.is_empty()) {
        // A fetch asks twice, for the size and then the bytes.
        let mut last = c.data.fetched.lock().unwrap();
        if last.0 != url {
            let data = &game.file(name)?;
            let caps = c.data.compression;
            let bytes = if query == "info" {
                let i = texture.info(data, caps)?;
                [format(&i.format), i.width, i.height, i.levels, i.layers, i.faces].iter().flat_map(|v| v.to_le_bytes()).collect()
            } else {
                let number = |key| query.split('&').find_map(|p| p.strip_prefix(key)?.parse().ok()).unwrap_or(0);
                texture.image(data, caps, number("level="), number("layer="))?
            };
            *last = (url.clone(), bytes);
        }
        return ranged(c, &last.1, &a[2..5]);
    }
    let mut to = a[3];
    game.read_range(name, a[2] as usize, a[4] as usize, |part| {
        c.memory.write(to, part)?;
        to += part.len() as u64;
        Ok(())
    })?;
    Ok(size as u64)
}
/// At most `room` bytes of `data` from `offset` on: (offset, to, room).
/// Answers the size of all of it.
fn ranged(c: &Call<'_>, data: &[u8], a: &[u64]) -> Result<u64> {
    let from = usize::try_from(a[0]).unwrap_or(usize::MAX).min(data.len());
    give(c, &data[from..], a[1], a[2])?;
    Ok(data.len() as u64)
}
/// `FontData.blob()`: (index, offset, to, room). The file's size, or -1.
fn font(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    if a[0] == 0 { ranged(c, fonts::bytes(), &a[1..4]) } else { Ok(u64::MAX) }
}
/// `navigator.keyboard.getLayoutMap()`, one key of it: (code, to, room).
fn key_label(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let label = c.data.launch.layout.iter().find(|k| u64::from(k.0) == a[0]).map(|k| k.1.to_string()).unwrap_or_default();
    give(c, label.as_bytes(), a[1], a[2])
}
/// The `WGPUTextureFormat` of a transcoder's format name.
fn format(name: &str) -> u32 {
    let (name, srgb) = name.strip_suffix("-srgb").map_or((name, 0), |n| (n, 1));
    srgb + match name {
        "bc1-rgba-unorm" => 0x32,
        "bc4-r-unorm" => 0x38,
        "bc5-rg-unorm" => 0x3a,
        "bc6h-rgb-ufloat" => 0x3c,
        "bc7-rgba-unorm" => 0x3e,
        "etc2-rgb8unorm" => 0x40,
        "etc2-rgba8unorm" => 0x44,
        "eac-r11unorm" => 0x46,
        "eac-rg11unorm" => 0x48,
        "astc-4x4-unorm" => 0x4a,
        "rgba16float" => 0x28,
        _ => 0x16,
    }
}

/// `CompressionStream` and `DecompressionStream`: (what to do, the stream or
/// a new one's format, an address, a size). What each answers is in web.c.
fn compression(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let (op, at, size) = (a[0], a[2], a[3]);
    let mut list = c.data.streams.lock().unwrap();
    if op < 2 {
        let free = list.iter().position(Option::is_none).or((list.len() < compression::STREAMS).then_some(list.len()));
        let (Some(i), Some(stream)) = (free, compression::Stream::new(a[1] as u32, op == 1)) else {
            return Ok(0);
        };
        if i == list.len() {
            list.push(None)
        }
        list[i] = Some(Arc::new(Mutex::new(stream)));
        return Ok(i as u64 + 1);
    }
    let slot = list.get_mut((a[1] as usize).wrapping_sub(1));
    let stream = if op == 5 { slot.and_then(Option::take) } else { slot.and_then(|s| s.clone()) };
    drop(list);
    // Each stream has a lock of its own: several CPUs may each work one.
    let Some(stream) = stream else {
        return Ok(if op == 4 { u64::MAX } else { 0 });
    };
    let mut stream = stream.lock().unwrap();
    let result = match op {
        2 => {
            let room = stream.room() as u64;
            stream.write(&bytes(c, at, size.min(room))?) as u64
        }
        3 => {
            stream.close();
            0
        }
        4 => match stream.read(size.min(compression::LIMIT as u64) as usize) {
            Some(data) => give(c, &data, at, size)?,
            None => u64::MAX,
        },
        _ => 0,
    };
    if let Some(message) = stream.integrity_error() {
        anyhow::bail!("{message}");
    }
    Ok(result)
}

/// A save file is the broker's: it owns the paths and the quota.
fn store(c: &Call<'_>, op: &str, path: String, bytes: Vec<u8>) -> Result<Option<Vec<u8>>> {
    let mut guard = c.data.broker.lock().unwrap();
    let (tx, rx) = &mut *guard;
    ipc::write(tx, &ipc::Request { op: op.into(), path, bytes })?;
    let reply: ipc::Reply = ipc::read(rx, ipc::QUOTA + 4096)?;
    match reply {
        ipc::Reply::Data(b) => Ok(Some(b.into_vec())),
        ipc::Reply::Refused => Ok(None),
        ipc::Reply::Damaged(message) => Err(anyhow!(message)),
    }
}
/// `navigator.storage.estimate()`: usage and quota, 8 bytes each.
fn estimate(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let mut reply = store(c, "estimate", String::new(), vec![])?.unwrap_or_default();
    reply.resize(8, 0);
    reply.extend((ipc::QUOTA as u64).to_le_bytes());
    c.memory.write(a[0], &reply)?;
    Ok(0)
}
/// Origin Private File System: read (path, length, to, room). The file's
/// size, or -1.
fn file_read(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    match store(c, "read", text(c, a[0], a[1])?, vec![])? {
        Some(data) => give(c, &data, a[2], a[3]),
        None => Ok(u64::MAX),
    }
}
/// `createWritable`, `write` and `close` in one: (path, length, from, size).
fn file_write(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    if a[3] > ipc::QUOTA as u64 {
        return Ok(0);
    }
    let data = bytes(c, a[2], a[3])?;
    Ok(store(c, "write", text(c, a[0], a[1])?, data)?.is_some() as u64)
}
/// `removeEntry`: (path, length, recursive).
fn file_remove(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let op = if a.get(2).is_some_and(|&r| r != 0) { "recursive" } else { "remove" };
    Ok(store(c, op, text(c, a[0], a[1])?, vec![])?.is_some() as u64)
}
/// A folder's `keys()`: (path, length, to, room). Their size, or -1.
fn file_list(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    match store(c, "list", text(c, a[0], a[1])?, vec![])? {
        Some(names) => give(c, &names, a[2], a[3]),
        None => Ok(u64::MAX),
    }
}

/// `navigator.getGamepads()`: the four records as the broker made them.
fn gamepads(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let pads = c.data.input.state.lock().unwrap().gamepads(c.data.rank);
    give(c, &pads, a[0], a[1])
}
/// The next event for the game's listeners, if there is one.
fn event(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let mut input = c.data.input.state.lock().unwrap();
    let events = &mut input.events[c.data.rank];
    if events.len() < ipc::EVENT_BYTES {
        return Ok(0);
    }
    let record: Vec<u8> = events.drain(..ipc::EVENT_BYTES).collect();
    c.memory.write(a[0], &record)?;
    Ok(1)
}
/// `GamepadHapticActuator.playEffect`: (pad, milliseconds, then four doubles).
fn effect(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let f = |i: usize| f64::from_bits(a[i]).clamp(0., 1.) as f32;
    let mut list = c.data.effects.lock().unwrap();
    if list.len() < 32 {
        list.push(ipc::Effect {
            index: a[0] as u32,
            duration: a[1] as u32,
            strong: f(2),
            weak: f(3),
            left: f(4),
            right: f(5),
        })
    }
    Ok(0)
}
/// `requestPointerLock` and `exitPointerLock`.
fn pointer_lock(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    c.data.pointer_lock.store(a[0] != 0, Relaxed);
    Ok(0)
}
/// `Sensor.start()` and `stop()`: (type, on).
fn sensor(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    ensure!(a[0] < ipc::SENSORS as u64, "no such sensor");
    match a[1] {
        0 => c.data.sensors[c.data.rank].fetch_and(!(1 << a[0]), Relaxed),
        _ => c.data.sensors[c.data.rank].fetch_or(1 << a[0], Relaxed),
    };
    Ok(0)
}
/// The sensor's reading of this frame: (type, to). 0 if it has none.
fn sensor_read(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let input = c.data.input.state.lock().unwrap();
    let from = (a[0] as usize).saturating_mul(ipc::SENSOR_BYTES);
    match input.latest().and_then(|t| t.sensors.get(from..from + ipc::SENSOR_BYTES)) {
        // (No reading has a timestamp of zero: its last eight bytes.)
        Some(r) if c.data.sensors[c.data.rank].load(Relaxed) >> a[0] & 1 != 0 && r[24..] != [0; 8] => {
            c.memory.write(a[1], r)?;
            Ok(1)
        }
        _ => Ok(0),
    }
}
/// `navigator.virtualKeyboard.show()` and `hide()`. Each `show` has a
/// number of its own, so one after the player put the keyboard away is new.
fn keyboard(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let shows = &c.data.keyboard;
    shows.update(Relaxed, Relaxed, |old| keyboard_request(old, a[0] != 0));
    Ok(0)
}
// Even generations are hidden. Keep the counter when hiding so a dismissed
// keyboard can never suppress the next request to show it.
fn keyboard_request(old: u32, show: bool) -> u32 {
    if show { (old & !1).wrapping_add(3) } else { old & !1 }
}
#[test]
fn show_after_hide_has_a_new_generation() {
    let first = keyboard_request(0, true);
    let hidden = keyboard_request(first, false);
    assert_eq!(hidden & 1, 0);
    assert_ne!(keyboard_request(hidden, true), first);
    assert_ne!(keyboard_request(first, true), first);
}
/// Every `webgpu.h` function: (its number, its arguments, how many).
fn wgpu(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let mut words = [0u64; 16];
    let n = (a[2] as usize).min(words.len());
    for (i, w) in words[..n].iter_mut().enumerate() {
        let mut b = [0; 8];
        c.memory.read(a[1] + 8 * i as u64, &mut b)?;
        *w = u64::from_le_bytes(b)
    }
    Ok(c.data.gpu.lock().unwrap().call(&Guest(c.memory, c.data.rank), a[0] as u32, &words[..n]))
}
/// Every `webaudio.h` function, likewise. A worklet's thread waits in here,
/// so nothing is locked around it.
fn audio(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let mut words = [0u64; 16];
    let n = (a[2] as usize).min(words.len());
    for (i, w) in words[..n].iter_mut().enumerate() {
        let mut b = [0; 8];
        c.memory.read(a[1] + 8 * i as u64, &mut b)?;
        *w = u64::from_le_bytes(b)
    }
    let op = a[0] as u32;
    if c.data.team.is_some() && op == zeus_audio::WORKLET_WAIT
        && (!c.data.helper || c.data.worklet != words[0]) { return Ok(0) }
    let result = c.data.audio.call(&Guest(c.memory, c.data.rank), op, &words[..n]);
    if c.data.team.is_some() && !c.data.helper && op == zeus_audio::CREATE_WORKLET {
        c.data.worklet = result;
    }
    Ok(result)
}
fn codecs(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    // The SDK event loop and its callback tables belong to the rank's main thread.
    if c.data.helper || a[2] > 8 { return Ok((-1i64) as u64) }
    let mut words = [0u64; 8];
    let args = &mut words[..a[2] as usize];
    for (i, word) in args.iter_mut().enumerate() {
        let mut bytes = [0; 8];
        if c.memory.read(a[1] + 8 * i as u64, &mut bytes).is_err() { return Ok((-1i64) as u64) }
        *word = u64::from_le_bytes(bytes);
    }
    let guest = Guest(c.memory, c.data.rank);
    Ok(c.data.video.call(&guest, a[0] as u32, args, |queue, to, rgba, pixels| {
        c.data.gpu.lock().unwrap().upload_video(&guest, queue, to, rgba,
            pixels.width, pixels.height, &pixels.bytes)
    }))
}
impl zeus_video::Memory for Guest<'_> {
    fn owner(&self) -> usize { self.1 }
    fn read(&self, addr: u64, len: usize) -> Option<Vec<u8>> {
        zeus_gpu::Memory::read(self, addr, len)
    }
    fn write(&self, addr: u64, bytes: &[u8]) -> bool {
        zeus_gpu::Memory::write(self, addr, bytes)
    }
}
/// The game's memory, as the GPU engine reads and writes it.
struct Guest<'a>(&'a zap::SharedMemory, usize);
impl zeus_gpu::Memory for Guest<'_> {
    fn owner(&self) -> usize { self.1 }
    fn read(&self, addr: u64, len: usize) -> Option<Vec<u8>> {
        let mut v = vec![0; len];
        self.0.read(addr, &mut v).ok().map(|()| v)
    }
    fn write(&self, addr: u64, bytes: &[u8]) -> bool {
        self.0.write(addr, bytes).is_ok()
    }
}
impl zeus_audio::Memory for Guest<'_> {
    fn owner(&self) -> usize { self.1 }
    fn read(&self, addr: u64, len: usize) -> Option<Vec<u8>> {
        zeus_gpu::Memory::read(self, addr, len)
    }
    fn write(&self, addr: u64, bytes: &[u8]) -> bool {
        zeus_gpu::Memory::write(self, addr, bytes)
    }
}

fn clock(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let ns = match a[0] {
        0 => std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos(),
        _ => c.data.start.elapsed().as_nanos(),
    };
    c.memory.write(a[2], &(ns as u64).to_le_bytes())?;
    Ok(0)
}
/// stdout and stderr are the console's log.
fn fd_write(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    if !matches!(a[0], 1 | 2) {
        return Ok(BADF);
    }
    let (mut total, mut out) = (0u64, vec![]);
    // A WASI iovec is a pair of little-endian u32s.
    for i in 0..a[2].min(64) {
        let mut v = [0; 8];
        c.memory.read(a[1] + 8 * i, &mut v)?;
        let at = u32::from_le_bytes(v[..4].try_into().unwrap()) as u64;
        let len = u32::from_le_bytes(v[4..].try_into().unwrap()) as u64;
        out.extend(bytes(c, at, len.min(65536))?);
        total += len.min(65536);
    }
    eprint!("{}", String::from_utf8_lossy(&out));
    c.memory.write(a[3], &(total as u32).to_le_bytes())?;
    Ok(0)
}
fn random(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    // All of what was asked for, a piece at a time: a caller told of
    // success takes every byte to be random.
    let (mut at, mut left) = (a[0], a[1]);
    let mut v = [0; 4096];
    while left > 0 {
        let n = left.min(v.len() as u64) as usize;
        getrandom::fill(&mut v[..n]).map_err(|e| anyhow!("{e}"))?;
        c.memory.write(at, &v[..n])?;
        (at, left) = (at + n as u64, left - n as u64);
    }
    Ok(0)
}
