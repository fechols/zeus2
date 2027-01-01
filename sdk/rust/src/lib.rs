//! Zeus 2 cartridge SDK. Futures run on the submitting rank's event loop.
use std::{
    cell::RefCell,
    ffi::{CString, c_void},
    pin::Pin,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};
pub use zeus_sys as sys;
pub mod gpu;
pub mod media;
pub mod pixi;
pub mod physics;
pub use physics::{rapier2d, rapier3d};
pub mod three;
pub mod turbo;
pub mod vector;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Error(pub u32);
pub type Result<T> = std::result::Result<T, Error>;
struct OwnedBuffer(sys::WebBuffer);
impl Drop for OwnedBuffer {
    fn drop(&mut self) {
        unsafe { sys::webBufferRelease(self.0) }
    }
}
/// Cloning a buffer never copies the bytes.
#[derive(Clone)]
pub struct Buffer(Arc<OwnedBuffer>);
impl Buffer {
    fn adopt(id: u32) -> Result<Self> {
        if id == 0 {
            Err(Error(sys::WEB_QUOTA))
        } else {
            Ok(Self(Arc::new(OwnedBuffer(id))))
        }
    }
    pub fn copy(data: &[u8]) -> Result<Self> {
        Self::adopt(unsafe { sys::webBufferCopy(data.as_ptr().cast(), data.len()) })
    }
    pub fn len(&self) -> usize {
        unsafe { sys::webBufferSize(self.0.0) }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn read(&self, offset: usize, out: &mut [u8]) -> usize {
        unsafe { sys::webBufferRead(self.0.0, offset, out.as_mut_ptr().cast(), out.len()) }
    }
    pub fn to_vec(&self) -> Vec<u8> {
        let mut bytes = vec![0; self.len()];
        self.read(0, &mut bytes);
        bytes
    }
}
struct Completion<T> {
    result: Option<Result<T>>,
    waker: Option<Waker>,
    pending: sys::WebPromise,
}
type Shared<T> = Rc<RefCell<Completion<T>>>;
/// One owned result. Dropping the future detaches it from the operation.
#[must_use]
pub struct Promise<T>(Shared<T>);
impl<T> Drop for Promise<T> {
    fn drop(&mut self) {
        // While pending, the callback owns the only other reference.
        if Rc::strong_count(&self.0) == 2 {
            let pending = self.0.borrow().pending;
            if !pending.is_null() {
                unsafe { sys::webPromiseCancelWait(pending) };
            }
        }
    }
}
impl<T> Future for Promise<T> {
    type Output = Result<T>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut s = self.0.borrow_mut();
        if let Some(r) = s.result.take() {
            return Poll::Ready(r);
        }
        s.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}
impl<T> Promise<T> {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(Completion {
            result: None,
            waker: None,
            pending: std::ptr::null_mut(),
        })))
    }
    pub fn try_take(&mut self) -> Option<Result<T>> {
        self.0.borrow_mut().result.take()
    }
    fn finish(&self, result: Result<T>) {
        let w = {
            let mut s = self.0.borrow_mut();
            s.result = Some(result);
            s.waker.take()
        };
        if let Some(w) = w {
            w.wake()
        }
    }
    fn err(e: u32) -> Self {
        let p = Self::new();
        p.finish(Err(Error(e)));
        p
    }
    fn wrap(raw: sys::WebPromise, take: fn(sys::WebPromise) -> Result<T>) -> Self {
        type Listener<T> = (Promise<T>, fn(sys::WebPromise) -> Result<T>);
        unsafe extern "C" fn ready<T>(p: sys::WebPromise, ptr: *mut c_void) {
            let callback = unsafe { Box::from_raw(ptr.cast::<Listener<T>>()) };
            callback.0.0.borrow_mut().pending = std::ptr::null_mut();
            let e = unsafe { sys::webPromiseGetError(p) };
            callback.0.finish(if e == sys::WEB_OK {
                callback.1(p)
            } else {
                Err(Error(e))
            });
        }
        let p = Self::new();
        let callback = Box::into_raw(Box::new((Self(p.0.clone()), take)));
        unsafe {
            if !sys::webPromiseThen(raw, Some(ready::<T>), callback.cast()) {
                drop(Box::from_raw(callback));
                p.finish(Err(Error(sys::WEB_QUOTA)));
            } else {
                p.0.borrow_mut().pending = raw;
            }
            sys::webPromiseRelease(raw)
        }
        p
    }
}
fn buffer(p: sys::WebPromise) -> Promise<Buffer> {
    Promise::wrap(p, |p| {
        Buffer::adopt(unsafe { sys::webPromiseTakeBuffer(p) })
    })
}
fn number(p: sys::WebPromise) -> Promise<u64> {
    Promise::wrap(p, |p| Ok(unsafe { sys::webPromiseGetNumber(p) }))
}
fn unit(p: sys::WebPromise) -> Promise<()> {
    Promise::wrap(p, |_| Ok(()))
}
fn path<T>(name: &str, f: impl FnOnce(*const std::ffi::c_char) -> Promise<T>) -> Promise<T> {
    match CString::new(name) {
        Ok(name) => f(name.as_ptr()),
        Err(_) => Promise::err(sys::WEB_INVALID),
    }
}
pub fn fetch(url: &str) -> Promise<Buffer> {
    path(url, |p| buffer(unsafe { sys::fetchArrayBuffer(p) }))
}
pub fn fetch_range(url: &str, start: u64, len: usize) -> Promise<Buffer> {
    path(url, |p| buffer(unsafe { sys::fetchRange(p, start, len) }))
}
pub fn byte_length(url: &str) -> Promise<u64> {
    path(url, |p| number(unsafe { sys::fetchByteLength(p) }))
}
pub fn read_file(name: &str) -> Promise<Buffer> {
    path(name, |p| buffer(unsafe { sys::getFile(p) }))
}
pub fn save(name: &str, bytes: &Buffer) -> Promise<()> {
    path(name, |p| unit(unsafe { sys::createWritable(p, bytes.0.0) }))
}
pub fn remove(name: &str, recursive: bool) -> Promise<()> {
    path(name, |p| unit(unsafe { sys::removeEntry(p, recursive) }))
}
pub fn create_directory(name: &str) -> Promise<()> {
    path(name, |p| unit(unsafe { sys::getDirectoryHandle(p) }))
}
pub fn directory_keys(name: &str) -> Promise<Buffer> {
    path(name, |p| buffer(unsafe { sys::directoryKeys(p) }))
}
pub fn storage_estimate() -> Promise<sys::StorageEstimate> {
    Promise::wrap(unsafe { sys::storageEstimate() }, |p| {
        Ok(unsafe { sys::webPromiseGetEstimate(p) })
    })
}
pub fn fonts() -> Promise<Buffer> {
    buffer(unsafe { sys::queryLocalFonts() })
}
pub fn font(index: usize) -> Promise<Buffer> {
    buffer(unsafe { sys::fontDataBlob(index) })
}
pub fn key_label(key: u32) -> Promise<Buffer> {
    buffer(unsafe { sys::keyboardLayoutMapGet(key) })
}
pub fn request_pointer_lock() -> Promise<()> {
    unit(unsafe { sys::requestPointerLock() })
}
pub fn exit_pointer_lock() {
    unsafe { sys::exitPointerLock() }
}
pub fn next_animation_frame() -> Promise<f64> {
    Promise::wrap(unsafe { sys::webNextAnimationFrame() }, |p| {
        Ok(unsafe { sys::webPromiseGetTimestamp(p) })
    })
}
pub fn gamepad_reset(pad: i32) -> Promise<u64> {
    number(unsafe { sys::gamepadReset(pad) })
}
pub fn play_effect(pad: i32, kind: u32, effect: &sys::GamepadEffectParameters) -> Promise<u64> {
    number(unsafe { sys::gamepadPlayEffect(pad, kind, effect) })
}
pub fn compress(format: u32, b: &Buffer) -> Promise<Buffer> {
    buffer(unsafe { sys::compressArrayBuffer(format, b.0.0) })
}
pub fn decompress(format: u32, b: &Buffer) -> Promise<Buffer> {
    buffer(unsafe { sys::decompressArrayBuffer(format, b.0.0) })
}
pub struct Stream(u32);
impl Stream {
    pub fn new(format: u32, decompress: bool) -> Result<Self> {
        let id = unsafe {
            if decompress {
                sys::decompressionStream(format)
            } else {
                sys::compressionStream(format)
            }
        };
        if id == 0 {
            Err(Error(sys::WEB_QUOTA))
        } else {
            Ok(Self(id))
        }
    }
    pub fn write(&self, b: &Buffer) -> Promise<u64> {
        number(unsafe { sys::streamWrite(self.0, b.0.0) })
    }
    pub fn read(&self, n: usize) -> Promise<Buffer> {
        buffer(unsafe { sys::streamRead(self.0, n) })
    }
    pub fn close(&self) -> Promise<()> {
        unit(unsafe { sys::streamClose(self.0) })
    }
    pub fn cancel(mut self) -> Promise<()> {
        unit(unsafe { sys::streamCancel(std::mem::take(&mut self.0)) })
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { sys::webPromiseRelease(sys::streamCancel(self.0)) }
        }
    }
}
pub fn process_events() {
    unsafe { sys::webProcessEvents() }
}
pub fn now() -> f64 {
    unsafe { sys::performanceNow() }
}
pub fn log(message: &str) {
    if let Ok(s) = CString::new(message) {
        unsafe { sys::consoleLog(s.as_ptr()) }
    }
}
pub fn gamepads() -> [sys::Gamepad; 4] {
    let mut pads: [sys::Gamepad; 4] = Default::default();
    unsafe { sys::navigatorGetGamepads(&mut pads[0]) };
    pads
}
pub fn read_input(tick: &mut sys::InputTick) -> bool {
    unsafe { sys::readInputTick(tick) }
}
pub fn request_frame(frame: extern "C" fn(f64)) -> u32 {
    unsafe { sys::requestAnimationFrame(Some(frame)) }
}

struct Signal(AtomicBool);
impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Release)
    }
}
struct Task {
    signal: Arc<Signal>,
    future: Pin<Box<dyn Future<Output = ()>>>,
}
thread_local! { static TASKS:RefCell<Vec<Task>>=const{RefCell::new(Vec::new())}; }
pub fn spawn_local(f: impl Future<Output = ()> + 'static) {
    TASKS.with_borrow_mut(|tasks| {
        tasks.push(Task {
            signal: Arc::new(Signal(AtomicBool::new(true))),
            future: Box::pin(f),
        })
    });
}
#[unsafe(no_mangle)]
extern "C" fn __web_tasks_active() -> i32 {
    TASKS.with_borrow(|v| !v.is_empty() as i32)
}
// A parked task still owns its listeners while the game runs. During
// shutdown only a wake-up or an outstanding host operation needs a turn.
#[unsafe(no_mangle)]
extern "C" fn __web_tasks_runnable() -> i32 {
    TASKS.with_borrow(|v| v.iter().any(|task| task.signal.0.load(Ordering::Acquire)) as i32)
}
#[unsafe(no_mangle)]
extern "C" fn __web_tasks() {
    let tasks = TASKS.with_borrow_mut(std::mem::take);
    for mut t in tasks {
        if t.signal.0.swap(false, Ordering::AcqRel) {
            let w = Waker::from(t.signal.clone());
            if t.future
                .as_mut()
                .poll(&mut Context::from_waker(&w))
                .is_ready()
            {
                continue;
            }
        }
        TASKS.with_borrow_mut(|tasks| tasks.push(t));
    }
}
/// Define an async startup routine returning Result<()> and a normal per-rank main.
#[macro_export]
macro_rules! game {
    ($start:path, $main:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn webStartup() {
            $crate::spawn_local(async {
                let result: $crate::Result<()> = $start().await;
                if let Err(e) = &result {
                    $crate::log(&format!("startup failed: {e:?}"))
                }
                unsafe { $crate::sys::webReady(result.is_err() as i32) }
            });
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn main() -> i32 {
            $main();
            0
        }
    };
}

pub type KeyboardEvent = sys::Event__bindgen_ty_1__bindgen_ty_1;
pub type PointerEvent = sys::Event__bindgen_ty_1__bindgen_ty_2;
/// What a key event says, if it is one.
pub fn keyboard(e: &sys::Event) -> Option<&KeyboardEvent> {
    matches!(e.type_, sys::EVENT_KEYDOWN | sys::EVENT_KEYUP).then(|| unsafe { &e.__bindgen_anon_1.keyboard })
}
/// What a pointer event says, if it is one.
pub fn pointer(e: &sys::Event) -> Option<&PointerEvent> {
    (sys::EVENT_POINTERDOWN..=sys::EVENT_POINTERCANCEL).contains(&e.type_).then(|| unsafe { &e.__bindgen_anon_1.pointer })
}

/// A listener stays installed while its subscription is alive.
#[must_use]
pub struct Subscription {
    kind: sys::EventType,
    handler: Rc<Handler>,
}
type Handler = dyn Fn(&sys::Event);
type Registrations = Vec<(sys::EventType, std::rc::Weak<Handler>)>;
thread_local! {static HANDLERS:RefCell<Registrations>=const{RefCell::new(Vec::new())};}
unsafe extern "C" fn dispatch(raw: *const sys::Event) {
    // The event is valid through this call. Snapshot weak references so
    // callbacks can unsubscribe themselves or each other.
    let event = unsafe { &*raw };
    let handlers: Vec<_> = HANDLERS.with_borrow(|all| {
        all.iter()
            .filter(|(k, _)| *k == event.type_)
            .map(|(_, handler)| handler.clone())
            .collect()
    });
    for handler in handlers {
        if let Some(callback) = handler.upgrade() {
            callback(event)
        }
    }
}
pub fn listen(kind: sys::EventType, handler: impl Fn(&sys::Event) + 'static) -> Subscription {
    let handler: Rc<Handler> = Rc::new(handler);
    HANDLERS.with_borrow_mut(|all| {
        if !all.iter().any(|(k, _)| *k == kind) {
            unsafe { sys::addEventListener(kind, Some(dispatch)) }
        }
        all.push((kind, Rc::downgrade(&handler)));
    });
    Subscription { kind, handler }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        HANDLERS.with_borrow_mut(|all| {
            let weak = Rc::downgrade(&self.handler);
            all.retain(|(_, f)| !f.ptr_eq(&weak));
            if !all.iter().any(|(k, _)| *k == self.kind) {
                unsafe { sys::removeEventListener(self.kind, Some(dispatch)) }
            }
        });
    }
}
pub fn close_game() {
    unsafe { sys::windowClose() }
}
/// True during live shelf previews and Spectate. Demo writes are provisional.
pub fn is_attract_mode() -> bool {
    unsafe { sys::zeusIsAttractMode() }
}
pub use sys::ZeusGpuMemory as GpuMemory;
/// WebGPU budget and current allocations in bytes.
pub fn gpu_memory() -> GpuMemory {
    let mut info = GpuMemory::default();
    unsafe { sys::zeusGpuMemory(&mut info) };
    info
}

/// How far the game's own loading is, from 0 to 1, for the console's
/// loading bar until the first picture.
pub fn loading_progress(fraction: f32) {
    unsafe { sys::zeusLoadingProgress(fraction) }
}
/// Filter applied by the console starting with the next submitted picture.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Scaling {
    Default = sys::ZEUS_SCALE_DEFAULT,
    Integer = sys::ZEUS_SCALE_INTEGER,
    Point = sys::ZEUS_SCALE_POINT,
    Bilinear = sys::ZEUS_SCALE_BILINEAR,
    Bicubic = sys::ZEUS_SCALE_BICUBIC,
    Fsr1 = sys::ZEUS_SCALE_FSR1,
}
pub fn set_scaling(mode: Scaling) -> bool {
    unsafe { sys::zeusSetScaling(mode as u32) }
}
/// Suggested surface size. Read again on `sys::EVENT_RESIZE`.
pub fn picture_size() -> (u32, u32) {
    unsafe { (sys::windowInnerWidth() as u32, sys::windowInnerHeight() as u32) }
}
pub fn hidden() -> bool {
    unsafe { sys::documentHidden() }
}
pub fn cancel_frame(id: u32) {
    unsafe { sys::cancelAnimationFrame(id) }
}
pub fn language() -> String {
    let mut buf = [0u8; 64];
    let n = unsafe { sys::navigatorLanguage(buf.as_mut_ptr().cast(), buf.len()) };
    String::from_utf8_lossy(&buf[..n.min(buf.len())])
        .trim_end_matches('\0')
        .into()
}
