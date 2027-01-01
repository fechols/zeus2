//! What a cartridge imports. `web.*` is what the SDK's `web.h` builds the
//! W3C interfaces on; the rest is the little of WASI the C library itself
//! needs. Every function takes and returns raw 64-bit words.
use crate::{Call, Closed, ipc};
use anyhow::{Result, anyhow, ensure};
use std::sync::atomic::Ordering::*;

pub(crate) type Host = fn(&mut Call<'_>, &[u64]) -> Result<u64>;

const BADF: u64 = 8;
const NOSYS: u64 = 52;

pub(crate) fn import(ns: &str, name: &str) -> Option<Host> {
    if ns == "wasi_snapshot_preview1" && !zeus_cart::knows_wasi(name) {
        return None;
    }
    Some(match (ns, name) {
        ("web", "now") => now,
        ("web", "log") => log,
        ("web", "close") => close,
        ("web", "hidden") => hidden,
        ("web", "language") => language,
        ("web", "inner") => |c, a| Ok(if a[0] == 0 { c.data.input.state.lock().unwrap().width } else { c.data.launch.height } as u64),
        ("web.v2", "prepare") => prepare,
        ("web.v2", "operation") => super::jobs::operation,
        ("web", "gamepads") => gamepads,
        ("web", "input_tick") => super::input::tick,
        ("web", "event") => event,
        ("web.v2", "effect") => effect,
        ("web.v2", "pointer_lock") => pointer_lock,
        ("web", "keyboard") => keyboard,
        ("web", "sensor") => sensor,
        ("web", "sensor_read") => sensor_read,
        ("web.v2", "wgpu") => wgpu,
        ("web.v2", "audio") => audio,
        ("web.v2", "codecs") => codecs,
        ("web.v2", "demux") => demux,
        ("zeus", "rapier2d_call") => |c,a| super::physics::call(c,a,zeus_physics::Dimension::Two),
        ("zeus", "rapier3d_call") => |c,a| super::physics::call(c,a,zeus_physics::Dimension::Three),
        ("zeus", "physics_next") => super::physics::next,
        ("zeus", "physics_wait") => super::physics::wait,
        ("zeus", "physics_module") => super::physics::module,
        ("zeus", "attract") => |c, _| Ok(c.data.preview.load(Acquire) as u64),
        ("zeus", "loading") => loading,
        ("zeus", "scaling") => |c, a| {
            let code = a[0] as u32;
            if code != 0 && zeus_cart::Scaling::from_code(code).is_none() {
                return Ok(0);
            }
            c.data.gpu.lock().unwrap().set_scaling(code as u8);
            Ok(1)
        },
        ("zeus", "gpu_memory") => |c, a| {
            if a[0] == 0 { return Ok(0) }
            let info = c.data.gpu.lock().unwrap().allocation_info(c.data.budget.left());
            let record = info.map(u64::to_le_bytes);
            c.memory.write(a[0], record.as_flattened())?;
            Ok(1)
        },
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
            c.memory.write(a[0], &[0;8][..if c.memory.wide() {8} else {4}])?;
            c.memory.write(a[1], &[0;8][..if c.memory.wide() {8} else {4}])?;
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
        ("wasi_snapshot_preview1", _) => |_, _| Ok(NOSYS),
        _ => return None,
    })
}

fn bytes(c: &Call<'_>, at: u64, len: u64) -> Result<Vec<u8>> {
    ensure!(len <= ipc::QUOTA as u64, "too long");
    c.memory.snapshot(at, len as usize)
}
pub(super) fn text(c: &Call<'_>, at: u64, len: u64) -> Result<String> {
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
    Ok((c.data.start.elapsed().saturating_sub(c.data.tools.stopped()).as_secs_f64() * 1000.).to_bits())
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
/// `zeusLoadingProgress`: how far the game's own loading is, of 1000.
/// Any rank may say so. The pipe's lock keeps what they say in order.
fn loading(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let permille = (a[0] as i32).clamp(0, 1000) as u16;
    let mut pipes = c.data.broker.lock().map_err(|_| anyhow!("broker disconnected"))?;
    let told = c.data.loading.load(Relaxed);
    // A hundredth more is as fine as a bar is drawn.
    if permille >= told + 10 || permille == 1000 && told < 1000 {
        c.data.loading.store(permille, Relaxed);
        let _ = ipc::write(&mut pipes.0, &ipc::Request::Progress { stage: ipc::stage::GAME as u8, permille });
    }
    Ok(0)
}
fn hidden(c: &mut Call<'_>, _: &[u64]) -> Result<u64> {
    Ok(c.data.input.state.lock().unwrap().hidden as u64)
}
/// `navigator.language`.
fn language(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    give(c, c.data.launch.locale.as_bytes(), a[0], a[1])
}
/// The `WGPUTextureFormat` of a transcoder's format name.
pub(super) fn format(name: &str) -> u32 {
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
    haptic(c, a, false)
}
fn haptic(c: &mut Call<'_>, a: &[u64], reset: bool) -> Result<u64> {
    if a[0] >= 4 || a[2..6].iter().any(|v| !f64::from_bits(*v).is_finite()) {
        return Ok(0);
    }
    let f = |i: usize| f64::from_bits(a[i]).clamp(0., 1.) as f32;
    if c.data.preview.load(Acquire) {
        return Ok(c.data.jobs.device(c.data.rank, false) as u64);
    }
    let mut list = c.data.effects.lock().unwrap();
    if list.len() >= 32 {
        return Ok(0);
    }
    let running = c.data.running[c.data.rank].load(Relaxed);
    let id = c.data.jobs.device(c.data.rank, running);
    if running && id != 0 {
        list.push(ipc::Effect {
            reset,
            id,
            index: a[0] as u32,
            duration: a[1].min(5000) as u32,
            strong: f(2),
            weak: f(3),
            left: f(4),
            right: f(5),
        })
    }
    Ok(id as u64)
}
/// `requestPointerLock` and `exitPointerLock`.
fn pointer_lock(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let request = a[0] != 0;
    let owner = c.data.rank;
    let mut lock = c.data.pointer_lock.lock().unwrap();
    let running =
        c.data.running[owner].load(Relaxed) && !c.data.preview.load(Acquire) && !c.data.jobs.closing.load(Acquire);
    let id = if request { c.data.jobs.device(owner, running) } else { 0 };
    let mut state = c.data.input.state.lock().unwrap();
    if request && (!running || id == 0) {
        state.lock_error(owner);
        return Ok(id as u64);
    }
    c.data.jobs.acknowledge(lock.1, ipc::DeviceResult::Refused);
    state.lock_result(lock.1, false);
    if request {
        state.locks.insert(id, owner);
    }
    *lock = (request, id);
    Ok(id as u64)
}
/// `Sensor.start()` and `stop()`: (type, on).
fn sensor(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    ensure!(a[0] < ipc::SENSORS as u64, "no such sensor");
    let mut input = c.data.input.state.lock().unwrap();
    if a[1] == 0 {
        input.stop_sensor(c.data.rank, a[0] as usize);
    }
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
    if c.data.preview.load(Acquire) {
        return Ok(0);
    }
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
/// Optional extension. Snapshot the argument words on the submitting thread.
/// Errors in the high word never collide with a valid 32-bit result ticket.
fn prepare(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    use super::jobs::{Value, Worker};
    // sdk/lib/promise.h. The audio crate decodes the preparation range.
    const WRITE_BUFFER: u32 = 1;
    const WRITE_TEXTURE: u32 = 2;
    const CONFIGURE_SURFACE: u32 = 3;
    const POLL_SURFACE: u32 = 4;
    const AUDIO_CONTEXT: u32 = 10;
    const SET_IMPULSE: u32 = 13;
    const WATCH_AUDIO_STATE: u32 = 14;
    const SOURCE_ENDED: u32 = 15;
    const RESET_GAMEPAD: u32 = 20;
    const THREE_MODEL: u32 = 21;
    const THREE_IMAGE: u32 = 22;
    const JS_MODEL: u32 = 23;
    const JS_IMAGE: u32 = 24;
    const INVALID: u64 = 3 << 32;
    const ABORTED: u64 = 5 << 32;
    let op = a[0] as u32;
    let n = a[2] as usize;
    if n > 6 {
        return Ok(INVALID);
    }
    let mut words = [0; 6];
    for (i, word) in words[..n].iter_mut().enumerate() {
        let mut bytes = [0; 8];
        c.memory.read(a[1] + 8 * i as u64, &mut bytes)?;
        *word = u64::from_le_bytes(bytes);
    }
    let args = &words[..n];
    if let (RESET_GAMEPAD, &[pad]) = (op, args) {
        return haptic(c, &[pad, 0, 0, 0, 0, 0], true);
    }
    let sh = &c.data.shared;
    let owner = c.data.rank;
    let guest = Guest(c.memory, owner);
    let closing = sh.jobs.closing.load(Acquire);
    Ok(match (op, args) {
        (POLL_SURFACE, &[id]) => sh
            .gpu
            .lock()
            .unwrap()
            .poll_resize(owner, id as u32, closing)
            .map_or(0, |e| (u64::from(e) << 32) | 1),
        _ if closing => ABORTED,
        (AUDIO_CONTEXT..=SET_IMPULSE, _) => match sh.audio.prepare(&guest, op, args) {
            Err(e) => e << 32,
            Ok(job) => sh.jobs.submit(sh, owner, Worker::AudioPrep, move |s, _| {
                Ok(if s.jobs.closing.load(Acquire) {
                    Value::Error(5)
                } else {
                    job().map_or_else(Value::Error, Value::Number)
                })
            }),
        },
        (WATCH_AUDIO_STATE, &[context, callback, user]) => {
            u64::from(sh.audio.watch_state(owner, context, callback, user))
        }
        (SOURCE_ENDED, &[node]) => sh.audio.ended(node).map_or(ABORTED, u64::from),
        (THREE_MODEL | THREE_IMAGE | JS_MODEL | JS_IMAGE, args) => {
            use super::jobs;
            use zeus_cart::model::{Error, Input};
            // Snapshot path bytes before returning to Wasm. The one-word
            // variant owns a reference to an immutable, self-contained file.
            enum Request<B> {
                Path(String),
                Buffer(B),
            }
            let request = match *args {
                [id] if id <= u32::MAX as u64 => {
                    let Some(b) = sh.jobs.buffer(owner, id as u32) else {
                        return Ok(INVALID);
                    };
                    Request::Buffer(b)
                }
                [at, len] if len <= 1024 => {
                    let Ok(path) = text(c, at, len) else { return Ok(INVALID) };
                    Request::Path(path)
                }
                _ => return Ok(INVALID),
            };
            sh.jobs.submit(sh, owner, Worker::Assets, move |s, _| {
                let closing = || s.jobs.closing.load(Acquire);
                if closing() {
                    return Ok(Value::Error(jobs::ABORTED));
                }
                let input = match &request {
                    Request::Buffer(bytes) => Input::Buffer(bytes.as_ref().as_ref()),
                    Request::Path(path) => Input::Path(path),
                };
                let mut scratch = s.gpu.lock().unwrap().three_decode_budget();
                if matches!(op, THREE_IMAGE | JS_IMAGE) {
                    let Input::Path(path) = input else {
                        return Ok(Value::Error(jobs::INVALID));
                    };
                    let image = match s.game.texture(path, op == THREE_IMAGE, |n| !closing() && scratch(n)) {
                        Ok(i) => i,
                        Err(Error::Missing(_)) => return Ok(Value::Error(jobs::MISSING)),
                        Err(Error::Invalid(_)) => return Ok(Value::Error(jobs::INVALID)),
                        Err(Error::Quota) => return Ok(Value::Error(jobs::QUOTA)),
                    };
                    if closing() {
                        return Ok(Value::Error(jobs::ABORTED));
                    }
                    return Ok(if op == JS_IMAGE {
                        image.js_data(scratch).map_or(Value::Error(jobs::QUOTA), Value::Data)
                    } else {
                        s.gpu
                            .lock()
                            .unwrap()
                            .three_image(image)
                            .map_or(Value::Error(jobs::REFUSED), Value::Number)
                    });
                }
                let model = match s.game.model(input, |n| !closing() && scratch(n)) {
                    _ if closing() => return Ok(Value::Error(jobs::ABORTED)),
                    Ok(m) => m,
                    Err(Error::Missing(_)) => return Ok(Value::Error(jobs::MISSING)),
                    Err(Error::Invalid(_)) => return Ok(Value::Error(jobs::INVALID)),
                    Err(Error::Quota) => return Ok(Value::Error(jobs::QUOTA)),
                };
                if op == JS_MODEL {
                    return Ok(model.js_data(scratch).map_or(Value::Error(jobs::QUOTA), Value::Data));
                }
                let mut gpu = s.gpu.lock().unwrap();
                if closing() {
                    return Ok(Value::Error(jobs::ABORTED));
                }
                Ok(gpu.three_model(model).map_or(Value::Error(jobs::REFUSED), Value::Number))
            })
        }
        (WRITE_BUFFER, [_, _, _, _, _, _]) | (WRITE_TEXTURE, [_, _, _, _, _]) => {
            let Some(bytes) = sh.jobs.buffer(owner, words[3] as u32) else {
                return Ok(INVALID);
            };
            let Ok(upload) = sh.gpu.lock().unwrap().upload_job(&guest, args) else {
                return Ok(INVALID);
            };
            sh.jobs.submit(sh, owner, Worker::Uploads, move |s, _| {
                Ok(if s.jobs.closing.load(Acquire) {
                    Value::Error(5)
                } else if upload(bytes.as_ref().as_ref()).is_ok() {
                    Value::Number(1)
                } else {
                    Value::Error(3)
                })
            })
        }
        (CONFIGURE_SURFACE, &[surface, config]) => sh
            .gpu
            .lock()
            .unwrap()
            .begin_resize(&guest, surface, config, &sh.jobs.surfaces)
            .map_or_else(|e| u64::from(e) << 32, u64::from),
        _ => INVALID,
    })
}

/// Every `webgpu.h` function: (its number, its arguments, how many).
fn wgpu(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let mut words = [0u64; 16];
    let n = a[2] as usize;
    ensure!(n <= words.len(), "too many host arguments");
    for (i, w) in words[..n].iter_mut().enumerate() {
        let mut b = [0; 8];
        c.memory.read(a[1] + 8 * i as u64, &mut b)?;
        *w = u64::from_le_bytes(b)
    }
    if a[0] == zeus_gpu::zeus::EVENTS as u64 && words[2] != 0 {
        std::thread::yield_now();
        words[2] = 0;
        if words[1] == 0 {
            return Ok(0);
        }
    }
    Ok(c.data.gpu.lock().unwrap().call(&Guest(c.memory, c.data.rank), a[0] as u32, &words[..n]))
}
/// Every `webaudio.h` function, likewise. A worklet's thread waits in here,
/// so nothing is locked around it.
fn audio(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let mut words = [0u64; 16];
    let n = a[2] as usize;
    ensure!(n <= words.len(), "too many host arguments");
    for (i, w) in words[..n].iter_mut().enumerate() {
        let mut b = [0; 8];
        c.memory.read(a[1] + 8 * i as u64, &mut b)?;
        *w = u64::from_le_bytes(b)
    }
    let op = a[0] as u32;
    if (600..=606).contains(&op) {
        return Ok(c.data.audio.stream_control(words[0], op, words[1]));
    }
    if zeus_audio::Engine::is_decode(op) {
        let rank = c.data.rank;
        return Ok(c.data.jobs.buffer(rank, words[1] as u32).map_or(0, |data| c.data.audio.decode_shared(rank, words[0], data)));
    }
    if zeus_audio::Engine::is_control(op) {
        return Ok(0);
    }
    if let Some(release) = c.data.audio.release_kind(op, words[0]) {
        if release && let Some(close) = c.data.audio.detach(words[0]) {
            c.data.jobs.release_context(close);
        }
        return Ok(0);
    }
    if c.data.team.is_some() && op == zeus_audio::WORKLET_WAIT && (!c.data.helper || c.data.worklet != words[0]) {
        return Ok(0);
    }
    let result = c.data.audio.call(&Guest(c.memory, c.data.rank), op, &words[..n]);
    if c.data.team.is_some() && !c.data.helper && op == zeus_audio::CREATE_WORKLET {
        c.data.worklet = result;
    }
    Ok(result)
}
// The demux helper has its own WASM stack. No pointer crosses rank boundaries.
fn demux(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    if a[0] == 0 {
        // Only a rank's main thread starts the reader: for any other the
        // start is refused, and the SDK rejects the promise.
        if c.data.helper || c.data.media_started {
            return Ok(0);
        }
        c.data.media_started = true;
        c.data.worklet = u64::MAX;
        return Ok(1);
    }
    ensure!(c.data.helper && c.data.worklet == u64::MAX, "demux requires the reader thread");
    let name = text(c, a[0], a[1])?;
    let Some(len) = c.data.game.file_len(&name) else { return Ok(u64::MAX) };
    if a[3] == 0 {
        return Ok(len as u64);
    }
    let mut count = 0;
    c.data.game.read_range(&name, a[2] as usize, a[4] as usize, |b| {
        c.memory.write(a[3] + count, b)?;
        count += b.len() as u64;
        Ok(())
    })?;
    Ok(count)
}
fn codecs(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    // The SDK event loop and its callback tables belong to the rank's main thread.
    if (c.data.helper && !(c.data.worklet == u64::MAX && matches!(a[0], 1 | 15))) || a[2] > 8 {
        return Ok((-1i64) as u64);
    }
    let mut words = [0u64; 8];
    let args = &mut words[..a[2] as usize];
    for (i, word) in args.iter_mut().enumerate() {
        let mut bytes = [0; 8];
        if c.memory.read(a[1] + 8 * i as u64, &mut bytes).is_err() {
            return Ok((-1i64) as u64);
        }
        *word = u64::from_le_bytes(bytes);
    }
    let guest = Guest(c.memory, c.data.rank);
    if matches!(a[0], 13 | 14) {
        use super::jobs::Value;
        let owner = c.data.rank;
        let Some(copy) = c.data.video.copy_job(owner, words[0] as u32, words[1] as u32) else { return Ok(0) };
        let target = if a[0] == 14 {
            let Ok(dest) = c.data.gpu.lock().unwrap().video_destination(&guest, words[2], words[3], words[1] == 4) else {
                return Ok(0);
            };
            Some(dest)
        } else {
            None
        };
        return Ok(c.data.jobs.submit(&c.data.shared, owner, super::jobs::Worker::Media, move |_, _| {
            let Some(pixels) = copy() else { return Ok(Value::Error(3)) };
            if let Some(upload) = target {
                Ok(if upload(pixels.width, pixels.height, &pixels.bytes).is_ok() { Value::Number(1) } else { Value::Error(3) })
            } else {
                Ok(Value::Data(pixels.bytes))
            }
        }));
    }
    Ok(c.data.video.call(&guest, a[0] as u32, &words[..a[2] as usize], |_, _, _, _| false))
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
struct Guest<'a>(&'a crate::SharedMemory, usize);
impl zeus_gpu::Memory for Guest<'_> {
    fn wide(&self) -> bool { self.0.wide() }
    fn owner(&self) -> usize { self.1 }
    fn read(&self, addr: u64, len: usize) -> Option<Vec<u8>> {
        self.0.snapshot(addr, len).ok()
    }
    fn has(&self, addr: u64, len: usize) -> bool {
        self.0.checked_ptr(addr,len).is_ok()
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
        _ => c.data.start.elapsed().saturating_sub(c.data.tools.stopped()).as_nanos(),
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
    let width = if c.memory.wide() {8} else {4};
    for i in 0..a[2].min(64) {
        let mut v = [0; 16];
        c.memory.read(a[1].checked_add(2*width as u64*i).ok_or_else(||anyhow!("bad iovec"))?, &mut v[..width*2])?;
        let word = |at| {
            let mut bytes = [0;8];
            bytes[..width].copy_from_slice(&v[at..at+width]);
            u64::from_le_bytes(bytes)
        };
        let (at,len) = (word(0),word(width));
        out.extend(bytes(c, at, len.min(65536))?);
        total += len.min(65536);
    }
    eprint!("{}", String::from_utf8_lossy(&out));
    c.memory.write(a[3], &total.to_le_bytes()[..width])?;
    Ok(0)
}
fn random(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    // All of what was asked for, a piece at a time: a caller told of
    // success takes every byte to be random.
    let (mut at, mut left) = (a[0], a[1]);
    ensure!(at.checked_add(left).is_some_and(|end| end <= c.memory.len() as u64), "random buffer out of bounds");
    let mut v = [0; 4096];
    while left > 0 {
        let n = left.min(v.len() as u64) as usize;
        getrandom::fill(&mut v[..n]).map_err(|e| anyhow!("{e}"))?;
        c.memory.write(at, &v[..n])?;
        (at, left) = (at + n as u64, left - n as u64);
    }
    Ok(0)
}
