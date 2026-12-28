//! PixiJS's API for Rust, over the console's sprite and vector devices.
//! Names follow PixiJS 8 in snake_case, and what PixiJS awaits is awaited:
//!
//! ```text
//! const app = new Application();              let app = Application::new();
//! await app.init({ background: 0x1099bb });   app.init(ApplicationOptions { background: 0x1099bb, ..Default::default() }).await?;
//! const t = await Assets.load("a.png");       let t = Assets::load("a.ktx2").await?;
//! const s = app.stage.addChild(new Sprite(t));    let s = app.stage().add_child(Sprite::new(&t));
//! s.anchor.set(0.5);                          s.anchor().set(0.5);
//! app.ticker.add(t => s.rotation += 0.1 * t.deltaTime);
//!                                             app.ticker().add(move |t| s.set_rotation(s.rotation() + 0.1 * t.delta_time()));
//! ```
//!
//! The game is an `async fn game() -> zeus::Result<()>`, a module's top
//! level, entered with `zeus::game!(game, zeus::pixi::play);`. Objects are
//! handles: a clone is the same object. Textures are KTX2 files of the
//! manifest. Not here: Text from system fonts, filters, masks, and pointer
//! events on objects.
use crate::{Error, Promise, Result, gpu, sys::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ffi::CStr,
    ops::Deref,
    ptr::null,
    rc::{Rc, Weak},
};

// ---- Values ----------------------------------------------------------------
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}
impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}
impl From<f32> for Point {
    fn from(both: f32) -> Self {
        Self::new(both, both)
    }
}
impl From<(f32, f32)> for Point {
    fn from((x, y): (f32, f32)) -> Self {
        Self::new(x, y)
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Rectangle {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}
impl Rectangle {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Matrix {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub tx: f32,
    pub ty: f32,
}
impl Default for Matrix {
    fn default() -> Self {
        Self { a: 1., b: 0., c: 0., d: 1., tx: 0., ty: 0. }
    }
}
impl Matrix {
    pub fn apply(&self, p: Point) -> Point {
        Point::new(self.a * p.x + self.c * p.y + self.tx, self.b * p.x + self.d * p.y + self.ty)
    }
    pub fn apply_inverse(&self, p: Point) -> Point {
        let id = 1. / (self.a * self.d - self.c * self.b);
        Point::new(
            self.d * id * p.x - self.c * id * p.y + (self.ty * self.c - self.tx * self.d) * id,
            self.a * id * p.y - self.b * id * p.x + (self.tx * self.b - self.ty * self.a) * id,
        )
    }
    /// This, with what it is applied to going through `m` first.
    pub fn append(&self, m: &Matrix) -> Matrix {
        Matrix {
            a: m.a * self.a + m.b * self.c,
            b: m.a * self.b + m.b * self.d,
            c: m.c * self.a + m.d * self.c,
            d: m.c * self.b + m.d * self.d,
            tx: m.tx * self.a + m.ty * self.c + self.tx,
            ty: m.tx * self.b + m.ty * self.d + self.ty,
        }
    }
}
/// Sprites blend; shapes are always normal.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum BlendMode {
    #[default]
    Inherit,
    Normal,
    Add,
    Multiply,
    Screen,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ScaleMode {
    #[default]
    Linear,
    Nearest,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum AddressMode {
    #[default]
    ClampToEdge,
    Repeat,
}
fn multiply(a: u32, b: u32) -> u32 {
    ((a >> 16) * (b >> 16) / 255) << 16 | ((a >> 8 & 255) * (b >> 8 & 255) / 255) << 8 | (a & 255) * (b & 255) / 255
}

// ---- The device, shared ------------------------------------------------------
struct Gpu {
    instance: gpu::Instance,
    device: gpu::Device,
    queue: gpu::Queue,
    white: Texture,
}
#[derive(Default)]
struct Assets_ {
    aliases: HashMap<String, String>,
    textures: HashMap<String, Texture>,
    sheets: HashMap<String, Spritesheet>,
    fonts: HashMap<String, BitmapFont>,
    faces: HashMap<String, BitmapFont>,
}
thread_local! {
    static GPU: RefCell<Option<Rc<Gpu>>> = const { RefCell::new(None) };
    static REQUESTING: Cell<bool> = const { Cell::new(false) };
    static WAITERS: RefCell<Vec<Promise<()>>> = const { RefCell::new(Vec::new()) };
    static ASSETS: RefCell<Assets_> = RefCell::new(Assets_::default());
    static TICKERS: RefCell<Vec<Rc<TickerState>>> = const { RefCell::new(Vec::new()) };
    static PLAYING: Cell<bool> = const { Cell::new(false) };
    static LOOPING: Cell<bool> = const { Cell::new(false) };
    static SHARED: Ticker = { let t = Ticker::new(); t.0.auto_start.set(true); t };
}
fn ready() -> Option<Rc<Gpu>> {
    GPU.with_borrow(|g| g.clone())
}
async fn request() -> Result<Gpu> {
    let instance = gpu::Instance::new()?;
    let adapter = instance.adapter().await?;
    // Whichever compressed formats this console's GPU reads.
    let features: Vec<_> = [
        WGPUFeatureName_TextureCompressionBC,
        WGPUFeatureName_TextureCompressionETC2,
        WGPUFeatureName_TextureCompressionASTC,
    ]
    .into_iter()
    .filter(|f| adapter.has_feature(*f))
    .collect();
    let device = adapter.device_with_features(&features).await?;
    let queue = device.queue()?;
    // One white pixel, for rectangles of plain colour.
    let pixel = device.texture(1, 1, WGPUTextureFormat_RGBA8Unorm, WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst)?;
    let layout = WGPUTexelCopyBufferLayout { offset: 0, bytesPerRow: 4, rowsPerImage: 1 };
    let extent = WGPUExtent3D { width: 1, height: 1, depthOrArrayLayers: 1 };
    queue.write_texture_async(&pixel, copy_to(0), &crate::Buffer::copy(&[255; 4])?, layout, extent).await?;
    let white = Texture::whole(TextureSource::new(pixel, 1., 1., false));
    Ok(Gpu { instance, device, queue, white })
}
fn copy_to(level: u32) -> WGPUTexelCopyTextureInfo {
    WGPUTexelCopyTextureInfo { mipLevel: level, aspect: WGPUTextureAspect_All, ..Default::default() }
}
/// The device, asked for once and shared by all that load or draw.
async fn device() -> Result<Rc<Gpu>> {
    if let Some(g) = ready() {
        return Ok(g);
    }
    if REQUESTING.get() {
        let wait = Promise::new();
        WAITERS.with_borrow_mut(|w| w.push(Promise(wait.0.clone())));
        wait.await?;
        return ready().ok_or(Error(WEB_REFUSED));
    }
    REQUESTING.set(true);
    let made = request().await.map(Rc::new);
    REQUESTING.set(false);
    if let Ok(g) = &made {
        GPU.set(Some(g.clone()));
    }
    for w in WAITERS.take() {
        w.finish(Ok(()));
    }
    made
}

// ---- Ticker ------------------------------------------------------------------
pub const UPDATE_PRIORITY_INTERACTION: i32 = 50;
pub const UPDATE_PRIORITY_HIGH: i32 = 25;
pub const UPDATE_PRIORITY_NORMAL: i32 = 0;
pub const UPDATE_PRIORITY_LOW: i32 = -25;
pub const UPDATE_PRIORITY_UTILITY: i32 = -50;
struct Listener {
    id: u32,
    priority: i32,
    once: bool,
    alive: Cell<bool>,
    call: RefCell<Box<dyn FnMut(&Ticker)>>,
}
struct TickerState {
    delta_time: Cell<f32>,
    delta_ms: Cell<f32>,
    elapsed_ms: Cell<f32>,
    last_time: Cell<f64>,
    last_frame: Cell<f64>,
    speed: Cell<f32>,
    fps: Cell<f32>,
    min_fps: Cell<f32>,
    max_fps: Cell<f32>,
    started: Cell<bool>,
    auto_start: Cell<bool>,
    next: Cell<u32>,
    listeners: RefCell<Vec<Rc<Listener>>>,
}
/// What `add` returns, for `remove`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ListenerId(u32);
#[derive(Clone)]
pub struct Ticker(Rc<TickerState>);
impl Default for Ticker {
    fn default() -> Self {
        Self::new()
    }
}
impl Ticker {
    pub fn new() -> Self {
        Self(Rc::new(TickerState {
            delta_time: Cell::new(1.),
            delta_ms: Cell::new(1000. / 60.),
            elapsed_ms: Cell::new(1000. / 60.),
            last_time: Cell::new(-1.),
            last_frame: Cell::new(-1.),
            speed: Cell::new(1.),
            fps: Cell::new(60.),
            min_fps: Cell::new(10.),
            max_fps: Cell::new(0.),
            started: Cell::new(false),
            auto_start: Cell::new(false),
            next: Cell::new(1),
            listeners: RefCell::new(Vec::new()),
        }))
    }
    /// The one that animated sprites play on. It starts by itself.
    pub fn shared() -> Ticker {
        SHARED.with(Ticker::clone)
    }
    /// Frames of a sixtieth of a second since the last update.
    pub fn delta_time(&self) -> f32 {
        self.0.delta_time.get()
    }
    pub fn delta_ms(&self) -> f32 {
        self.0.delta_ms.get()
    }
    pub fn elapsed_ms(&self) -> f32 {
        self.0.elapsed_ms.get()
    }
    pub fn last_time(&self) -> f64 {
        self.0.last_time.get()
    }
    pub fn fps(&self) -> f32 {
        self.0.fps.get()
    }
    pub fn speed(&self) -> f32 {
        self.0.speed.get()
    }
    pub fn set_speed(&self, v: f32) {
        self.0.speed.set(v)
    }
    pub fn min_fps(&self) -> f32 {
        self.0.min_fps.get()
    }
    pub fn set_min_fps(&self, v: f32) {
        self.0.min_fps.set(v)
    }
    pub fn max_fps(&self) -> f32 {
        self.0.max_fps.get()
    }
    pub fn set_max_fps(&self, v: f32) {
        self.0.max_fps.set(v)
    }
    pub fn started(&self) -> bool {
        self.0.started.get()
    }
    pub fn add(&self, f: impl FnMut(&Ticker) + 'static) -> ListenerId {
        self.listen(Box::new(f), UPDATE_PRIORITY_NORMAL, false)
    }
    pub fn add_with_priority(&self, f: impl FnMut(&Ticker) + 'static, priority: i32) -> ListenerId {
        self.listen(Box::new(f), priority, false)
    }
    pub fn add_once(&self, f: impl FnMut(&Ticker) + 'static) -> ListenerId {
        self.listen(Box::new(f), UPDATE_PRIORITY_NORMAL, true)
    }
    fn listen(&self, call: Box<dyn FnMut(&Ticker)>, priority: i32, once: bool) -> ListenerId {
        let id = self.0.next.replace(self.0.next.get() + 1);
        let made = Rc::new(Listener { id, priority, once, alive: Cell::new(true), call: RefCell::new(call) });
        let mut all = self.0.listeners.borrow_mut();
        let at = all.iter().position(|l| l.priority < priority).unwrap_or(all.len());
        all.insert(at, made);
        drop(all);
        if self.0.auto_start.get() {
            self.start();
        }
        ListenerId(id)
    }
    pub fn remove(&self, id: ListenerId) {
        self.0.listeners.borrow_mut().retain(|l| {
            if l.id == id.0 {
                l.alive.set(false);
            }
            l.id != id.0
        });
    }
    pub fn start(&self) {
        if self.0.started.replace(true) {
            return;
        }
        self.0.last_time.set(-1.);
        // A started ticker lasts, as one with a frame requested does in a browser.
        TICKERS.with_borrow_mut(|all| all.push(self.0.clone()));
        schedule();
    }
    pub fn stop(&self) {
        if self.0.started.replace(false) {
            TICKERS.with_borrow_mut(|all| all.retain(|t| !Rc::ptr_eq(t, &self.0)));
        }
    }
    pub fn update(&self, now: f64) {
        let s = &self.0;
        if s.last_time.get() < 0. {
            s.last_time.set(now);
            s.last_frame.set(now);
        }
        let elapsed = (now - s.last_time.get()) as f32;
        if s.max_fps.get() > 0. {
            // No more often than asked, without drifting off the display's beat.
            let least = 1000. / s.max_fps.get();
            let since = (now - s.last_frame.get()) as f32;
            if since + 0.5 < least {
                return;
            }
            s.last_frame.set(now - f64::from(since % least));
        }
        if elapsed > 0. {
            s.fps.set(1000. / elapsed);
        }
        let most = if s.min_fps.get() > 0. { 1000. / s.min_fps.get() } else { elapsed };
        s.elapsed_ms.set(elapsed.min(most));
        s.delta_ms.set(s.elapsed_ms.get() * s.speed.get());
        s.delta_time.set(s.delta_ms.get() * 0.06);
        s.last_time.set(now);
        let all = s.listeners.borrow().clone(); // a listener may add or remove one
        for l in all {
            if !l.alive.get() {
                continue;
            }
            if l.once {
                self.remove(ListenerId(l.id));
            }
            if let Ok(mut call) = l.call.try_borrow_mut() {
                call(self);
            }
        }
    }
}
fn tickers() -> Vec<Ticker> {
    TICKERS.with_borrow(|all| all.iter().cloned().map(Ticker).collect())
}
fn schedule() {
    if !PLAYING.get() || LOOPING.get() || tickers().is_empty() {
        return;
    }
    LOOPING.set(true);
    crate::spawn_local(async {
        while let Ok(ms) = crate::next_animation_frame().await {
            for t in tickers() {
                if t.started() {
                    t.update(ms);
                }
            }
            if tickers().is_empty() {
                break;
            }
        }
        LOOPING.set(false);
    });
}
/// The game's `main`: tickers run from here on.
pub fn play() {
    PLAYING.set(true);
    for t in tickers() {
        t.0.last_time.set(-1.);
    }
    schedule();
}

// ---- Textures ----------------------------------------------------------------
struct Source {
    gpu: Option<gpu::Texture>,
    width: f32,
    height: f32,
    nearest: Cell<bool>,
    repeat: Cell<bool>,
    premultiplied: bool,
}
impl Source {
    fn flags(&self, blend: u8) -> u32 {
        (if self.nearest.get() { ZEUS_SPRITE_NEAREST } else { 0 })
            | (if self.repeat.get() { ZEUS_SPRITE_REPEAT } else { 0 })
            | (if self.premultiplied { ZEUS_SPRITE_PREMULTIPLIED } else { 0 })
            | u32::from(blend) << 4
    }
}
/// The pixels a texture is a rectangle of.
#[derive(Clone)]
pub struct TextureSource(Rc<Source>);
impl TextureSource {
    fn new(gpu: gpu::Texture, width: f32, height: f32, premultiplied: bool) -> Self {
        Self(Rc::new(Source { gpu: Some(gpu), width, height, nearest: Cell::new(false), repeat: Cell::new(false), premultiplied }))
    }
    pub fn width(&self) -> f32 {
        self.0.width
    }
    pub fn height(&self) -> f32 {
        self.0.height
    }
    pub fn scale_mode(&self) -> ScaleMode {
        if self.0.nearest.get() { ScaleMode::Nearest } else { ScaleMode::Linear }
    }
    pub fn set_scale_mode(&self, mode: ScaleMode) {
        self.0.nearest.set(mode == ScaleMode::Nearest)
    }
    pub fn address_mode(&self) -> AddressMode {
        if self.0.repeat.get() { AddressMode::Repeat } else { AddressMode::ClampToEdge }
    }
    pub fn set_address_mode(&self, mode: AddressMode) {
        self.0.repeat.set(mode == AddressMode::Repeat)
    }
    /// The WebGPU texture, for a pipeline of the game's own.
    pub fn gpu(&self) -> Option<&gpu::Texture> {
        self.0.gpu.as_ref()
    }
}
struct TextureData {
    source: Option<TextureSource>,
    frame: Rectangle,
    orig: Rectangle,
    trim: Option<Rectangle>,
    anchor: Point,
    rotated: bool,
}
#[derive(Default)]
pub struct TextureOptions {
    pub source: Option<TextureSource>,
    /// Its pixels in the source: all of it if none.
    pub frame: Option<Rectangle>,
    /// Its size before trimming.
    pub orig: Option<Rectangle>,
    /// Where its pixels sit in that.
    pub trim: Option<Rectangle>,
    pub default_anchor: Point,
    /// Turned a quarter clockwise in its source, as TexturePacker turns one.
    pub rotated: bool,
}
#[derive(Clone)]
pub struct Texture(Rc<TextureData>);
impl Texture {
    pub fn new(o: TextureOptions) -> Self {
        let frame = o.frame.unwrap_or_else(|| match &o.source {
            Some(s) => Rectangle::new(0., 0., s.width(), s.height()),
            None => Rectangle::default(),
        });
        let orig = o.orig.unwrap_or(if o.rotated { Rectangle::new(0., 0., frame.height, frame.width) } else { Rectangle::new(0., 0., frame.width, frame.height) });
        Self(Rc::new(TextureData { source: o.source, frame, orig, trim: o.trim, anchor: o.default_anchor, rotated: o.rotated }))
    }
    fn whole(source: TextureSource) -> Self {
        Self::new(TextureOptions { source: Some(source), ..Default::default() })
    }
    /// One white pixel. Empty before `app.init()` or a load has resolved.
    pub fn white() -> Self {
        ready().map_or_else(Self::empty, |g| g.white.clone())
    }
    pub fn empty() -> Self {
        Self::new(TextureOptions::default())
    }
    pub fn source(&self) -> Option<TextureSource> {
        self.0.source.clone()
    }
    pub fn frame(&self) -> Rectangle {
        self.0.frame
    }
    pub fn orig(&self) -> Rectangle {
        self.0.orig
    }
    pub fn trim(&self) -> Option<Rectangle> {
        self.0.trim
    }
    pub fn default_anchor(&self) -> Point {
        self.0.anchor
    }
    /// Turned a quarter clockwise in its source.
    pub fn rotated(&self) -> bool {
        self.0.rotated
    }
    pub fn width(&self) -> f32 {
        self.0.orig.width
    }
    pub fn height(&self) -> f32 {
        self.0.orig.height
    }
    fn drawn(&self) -> Option<&Source> {
        self.0.source.as_ref().map(|s| &*s.0).filter(|s| s.gpu.is_some())
    }
    /// Its rectangle in its source, from 0 to 1.
    fn uv(&self, s: &Source) -> [f32; 4] {
        let f = &self.0.frame;
        [f.x / s.width, f.y / s.height, f.width / s.width, f.height / s.height]
    }
}
/// The same texture, not one like it.
impl PartialEq for Texture {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
/// One that Assets has loaded, by the name it was loaded under.
impl From<&str> for Texture {
    fn from(id: &str) -> Self {
        Assets::get(id).unwrap_or_else(|| {
            eprintln!("pixi: Texture::from(\"{id}\") before Assets::load");
            Texture::empty()
        })
    }
}
/// A texture to draw into, with `Renderer::render_to`.
#[derive(Clone)]
pub struct RenderTexture(Texture);
impl Deref for RenderTexture {
    type Target = Texture;
    fn deref(&self) -> &Texture {
        &self.0
    }
}
impl RenderTexture {
    /// The device exists once `app.init()` has resolved.
    pub fn create(width: u32, height: u32) -> Result<Self> {
        let g = ready().ok_or(Error(WEB_INVALID))?;
        let (width, height) = (width.max(1), height.max(1));
        let made = g.device.texture(width, height, WGPUTextureFormat_RGBA8Unorm, WGPUTextureUsage_TextureBinding | WGPUTextureUsage_RenderAttachment)?;
        Ok(Self(Texture::whole(TextureSource::new(made, width as f32, height as f32, true))))
    }
}
struct Sheet {
    texture: Texture,
    data: String,
    textures: RefCell<HashMap<String, Texture>>,
    animations: RefCell<HashMap<String, Vec<Texture>>>,
}
/// The frames of a TexturePacker JSON sheet.
#[derive(Clone)]
pub struct Spritesheet(Rc<Sheet>);
impl Spritesheet {
    pub fn new(texture: &Texture, data: &str) -> Self {
        Self(Rc::new(Sheet { texture: texture.clone(), data: data.into(), textures: Default::default(), animations: Default::default() }))
    }
    pub async fn parse(&self) -> Result<()> {
        let sheet = unsafe { zeusSheetParse(self.0.data.as_ptr().cast(), self.0.data.len()) };
        if sheet.is_null() {
            return Err(Error(WEB_INVALID));
        }
        let s = unsafe { &*sheet };
        let k = 1. / s.scale;
        let mut made = Vec::new();
        for f in unsafe { parts(s.frames, s.frameCount) } {
            let texture = Texture::new(TextureOptions {
                source: self.0.texture.source(),
                frame: Some(if f.rotated { Rectangle::new(f.x, f.y, f.h, f.w) } else { Rectangle::new(f.x, f.y, f.w, f.h) }),
                orig: Some(Rectangle::new(0., 0., f.sourceW * k, f.sourceH * k)),
                trim: f.trimmed.then(|| Rectangle::new(f.sourceX * k, f.sourceY * k, f.w * k, f.h * k)),
                default_anchor: if f.anchorX >= 0. { Point::new(f.anchorX, f.anchorY) } else { Point::default() },
                rotated: f.rotated,
            });
            let name = unsafe { text(f.name) };
            ASSETS.with_borrow_mut(|a| a.textures.insert(name.clone(), texture.clone()));
            self.0.textures.borrow_mut().insert(name, texture.clone());
            made.push(texture);
        }
        for a in unsafe { parts(s.animations, s.animationCount) } {
            let frames = unsafe { parts(a.frames, a.count) }.iter().filter_map(|i| made.get(*i as usize).cloned()).collect();
            self.0.animations.borrow_mut().insert(unsafe { text(a.name) }, frames);
        }
        unsafe { zeusSheetFree(sheet) };
        Ok(())
    }
    pub fn texture(&self, name: &str) -> Option<Texture> {
        self.0.textures.borrow().get(name).cloned()
    }
    pub fn animation(&self, name: &str) -> Vec<Texture> {
        self.0.animations.borrow().get(name).cloned().unwrap_or_default()
    }
    pub fn texture_names(&self) -> Vec<String> {
        self.0.textures.borrow().keys().cloned().collect()
    }
}
unsafe fn parts<'a, T>(first: *const T, count: usize) -> &'a [T] {
    if first.is_null() || count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(first, count) } }
}
unsafe fn text(s: *const std::ffi::c_char) -> String {
    if s.is_null() { String::new() } else { unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned() }
}
struct Font {
    font: *const ZeusFont,
    pages: Vec<Texture>,
    family: String,
}
impl Drop for Font {
    fn drop(&mut self) {
        unsafe { zeusFontFree(self.font) }
    }
}
/// A packed bitmap font (BMFont `.fnt`, text or XML), used by its face name.
#[derive(Clone)]
pub struct BitmapFont(Rc<Font>);
impl BitmapFont {
    pub fn font_family(&self) -> &str {
        &self.0.family
    }
}
/// "art/sheet.json" and "sheet.png": "art/sheet.ktx2".
fn beside(file: &str, image: &str) -> String {
    let folder = file.rfind('/').map_or("", |at| &file[..=at]);
    let stem = image.rfind('.').map_or(image, |at| &image[..at]);
    format!("{folder}{stem}.ktx2")
}
async fn fetch_text(url: &str) -> Result<String> {
    let bytes = crate::fetch(url).await.inspect_err(|_| eprintln!("pixi: cannot fetch {url}"))?;
    String::from_utf8(bytes.to_vec()).map_err(|_| Error(WEB_INVALID))
}
pub struct Assets;
impl Assets {
    pub fn add(alias: &str, src: &str) {
        ASSETS.with_borrow_mut(|a| a.aliases.insert(alias.into(), src.into()));
    }
    fn resolve(id: &str) -> String {
        ASSETS.with_borrow(|a| a.aliases.get(id).cloned()).unwrap_or_else(|| id.into())
    }
    /// A texture from "name.ktx2". Loaded once: again gives the same one.
    pub async fn load(id: &str) -> Result<Texture> {
        if let Some(found) = Self::get(id) {
            return Ok(found);
        }
        let url = Self::resolve(id);
        let g = device().await?;
        let mut info = TextureInfo::default();
        let record = crate::fetch(&format!("{url}?info")).await.inspect_err(|_| eprintln!("pixi: {url} is not a texture of the manifest"))?;
        let bytes = unsafe { std::slice::from_raw_parts_mut((&raw mut info).cast::<u8>(), size_of::<TextureInfo>()) };
        if record.read(0, bytes) != bytes.len() {
            return Err(Error(WEB_INVALID));
        }
        let desc = WGPUTextureDescriptor {
            usage: WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst,
            dimension: WGPUTextureDimension_2D,
            size: WGPUExtent3D { width: info.width, height: info.height, depthOrArrayLayers: 1 },
            format: info.format,
            mipLevelCount: info.mipLevelCount,
            sampleCount: 1,
            ..Default::default()
        };
        let made = gpu::Texture::adopt(unsafe { wgpuDeviceCreateTexture(g.device.raw(), &desc) })?;
        let blocks = info.format >= WGPUTextureFormat_BC1RGBAUnorm;
        for level in 0..info.mipLevelCount {
            let image = crate::fetch(&format!("{url}?level={level}")).await?;
            let (w, h) = ((info.width >> level).max(1), (info.height >> level).max(1));
            // Blocks are 4 by 4 texels, and a part of one is a whole one.
            let (across, down) = if blocks { (w.div_ceil(4), h.div_ceil(4)) } else { (w, h) };
            let layout = WGPUTexelCopyBufferLayout { offset: 0, bytesPerRow: (image.len() / down as usize) as u32, rowsPerImage: down };
            let extent = WGPUExtent3D { width: if blocks { across * 4 } else { w }, height: if blocks { down * 4 } else { h }, depthOrArrayLayers: 1 };
            g.queue.write_texture_async(&made, copy_to(level), &image, layout, extent).await?;
        }
        let texture = Texture::whole(TextureSource::new(made, info.width as f32, info.height as f32, false));
        ASSETS.with_borrow_mut(|a| a.textures.insert(id.into(), texture.clone()));
        Ok(texture)
    }
    /// A sheet from its ".json", whose image is read with ".ktx2" in place of its extension.
    pub async fn load_spritesheet(id: &str) -> Result<Spritesheet> {
        if let Some(found) = ASSETS.with_borrow(|a| a.sheets.get(id).cloned()) {
            return Ok(found);
        }
        let url = Self::resolve(id);
        let json = fetch_text(&url).await?;
        let parsed = unsafe { zeusSheetParse(json.as_ptr().cast(), json.len()) };
        let image = if parsed.is_null() { String::new() } else { unsafe { text((*parsed).image) } };
        unsafe { zeusSheetFree(parsed) };
        if image.is_empty() {
            eprintln!("pixi: {url} is not a sprite sheet");
            return Err(Error(WEB_INVALID));
        }
        let texture = Box::pin(Self::load(&beside(&url, &image))).await?;
        let sheet = Spritesheet::new(&texture, &json);
        sheet.parse().await?;
        ASSETS.with_borrow_mut(|a| a.sheets.insert(id.into(), sheet.clone()));
        Ok(sheet)
    }
    /// A bitmap font from its ".fnt", for BitmapText by its face name.
    pub async fn load_bitmap_font(id: &str) -> Result<BitmapFont> {
        if let Some(found) = ASSETS.with_borrow(|a| a.fonts.get(id).cloned()) {
            return Ok(found);
        }
        let url = Self::resolve(id);
        let file = fetch_text(&url).await?;
        let font = unsafe { zeusFontParse(file.as_ptr().cast(), file.len()) };
        if font.is_null() {
            eprintln!("pixi: {url} is not a bitmap font");
            return Err(Error(WEB_INVALID));
        }
        let mut made = Font { font, pages: Vec::new(), family: unsafe { text((*font).face.as_ptr()) } };
        for page in unsafe { parts((*font).pages, (*font).pageCount) } {
            let name = unsafe { text(*page) };
            made.pages.push(Box::pin(Self::load(&beside(&url, &name))).await?);
        }
        let font = BitmapFont(Rc::new(made));
        ASSETS.with_borrow_mut(|a| {
            a.faces.insert(font.0.family.clone(), font.clone());
            a.fonts.insert(id.into(), font.clone());
        });
        Ok(font)
    }
    /// Each by its extension, for `get`, `Texture::from` and `Sprite::from`.
    pub async fn load_all(ids: &[&str]) -> Result<()> {
        for id in ids {
            let url = Self::resolve(id);
            if url.ends_with(".json") {
                Self::load_spritesheet(id).await?;
            } else if url.ends_with(".fnt") || url.ends_with(".xml") {
                Self::load_bitmap_font(id).await?;
            } else {
                Self::load(id).await?;
            }
        }
        Ok(())
    }
    pub fn get(id: &str) -> Option<Texture> {
        ASSETS.with_borrow(|a| a.textures.get(id).cloned())
    }
    pub fn get_spritesheet(id: &str) -> Option<Spritesheet> {
        ASSETS.with_borrow(|a| a.sheets.get(id).cloned())
    }
    pub async fn unload(id: &str) -> Result<()> {
        ASSETS.with_borrow_mut(|a| {
            if let Some(sheet) = a.sheets.remove(id) {
                for name in sheet.0.textures.borrow().keys() {
                    a.textures.remove(name);
                }
            }
            if let Some(font) = a.fonts.remove(id) {
                a.faces.remove(&font.0.family);
            }
            a.textures.remove(id);
        });
        Ok(())
    }
}

// ---- The scene ---------------------------------------------------------------
struct Animation {
    textures: Vec<Texture>,
    speed: f32,
    looping: bool,
    listener: Option<ListenerId>,
    frame: usize,
    time: f32,
    on_complete: Option<Box<dyn FnMut()>>,
    on_loop: Option<Box<dyn FnMut()>>,
    on_frame_change: Option<Box<dyn FnMut(usize)>>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub font_family: String,
    /// The font's own size if zero.
    pub font_size: f32,
    pub fill: u32,
    pub letter_spacing: f32,
    pub word_wrap: bool,
    pub word_wrap_width: f32,
    /// "left", "center" or "right"
    pub align: &'static str,
}
impl Default for TextStyle {
    fn default() -> Self {
        Self { font_family: String::new(), font_size: 0., fill: 0xffffff, letter_spacing: 0., word_wrap: false, word_wrap_width: 100., align: "left" }
    }
}
struct Label {
    text: String,
    style: TextStyle,
    glyphs: Vec<ZeusGlyph>,
    font: Option<BitmapFont>,
    width: f32,
    height: f32,
    fresh: bool,
}
impl Label {
    fn layout(&mut self) {
        if self.fresh && self.font.is_some() {
            return;
        }
        self.font = ASSETS.with_borrow(|a| a.faces.get(&self.style.font_family).cloned());
        self.fresh = true;
        self.glyphs.clear();
        (self.width, self.height) = (0., 0.);
        let Some(font) = &self.font else { return };
        let f = font.0.font;
        let scale = if self.style.font_size > 0. { self.style.font_size / unsafe { (*f).size } } else { 1. };
        let align = match self.style.align {
            "center" => 0.5,
            "right" => 1.,
            _ => 0.,
        };
        let wrap = if self.style.word_wrap { self.style.word_wrap_width } else { 0. };
        self.glyphs.reserve(self.text.len());
        let n = unsafe {
            zeusFontLayout(f, self.text.as_ptr().cast(), self.text.len(), scale, self.style.letter_spacing, wrap, align, self.glyphs.as_mut_ptr(), self.glyphs.capacity(), &mut self.width, &mut self.height)
        };
        unsafe { self.glyphs.set_len(n.min(self.glyphs.capacity())) };
    }
}
struct ParticleState {
    texture: RefCell<Texture>,
    pub x: Cell<f32>,
    pub y: Cell<f32>,
    pub scale_x: Cell<f32>,
    pub scale_y: Cell<f32>,
    pub anchor_x: Cell<f32>,
    pub anchor_y: Cell<f32>,
    pub rotation: Cell<f32>,
    pub alpha: Cell<f32>,
    pub tint: Cell<u32>,
}
/// A light sprite of a ParticleContainer, with no children of its own.
#[derive(Clone)]
pub struct Particle(Rc<ParticleState>);
macro_rules! cells {
    ($($get:ident $set:ident $ty:ty),*) => { $(
        pub fn $get(&self) -> $ty { self.0.$get.get() }
        pub fn $set(&self, v: $ty) { self.0.$get.set(v) }
    )* };
}
impl Particle {
    pub fn new(texture: &Texture) -> Self {
        Self(Rc::new(ParticleState {
            texture: RefCell::new(texture.clone()),
            x: Cell::new(0.),
            y: Cell::new(0.),
            scale_x: Cell::new(1.),
            scale_y: Cell::new(1.),
            anchor_x: Cell::new(0.),
            anchor_y: Cell::new(0.),
            rotation: Cell::new(0.),
            alpha: Cell::new(1.),
            tint: Cell::new(0xffffff),
        }))
    }
    cells!(x set_x f32, y set_y f32, scale_x set_scale_x f32, scale_y set_scale_y f32, anchor_x set_anchor_x f32, anchor_y set_anchor_y f32, rotation set_rotation f32, alpha set_alpha f32, tint set_tint u32);
    pub fn texture(&self) -> Texture {
        self.0.texture.borrow().clone()
    }
    pub fn set_texture(&self, t: &Texture) {
        *self.0.texture.borrow_mut() = t.clone()
    }
}
enum Kind {
    Plain,
    Sprite { texture: Texture, animation: Option<Box<Animation>> },
    Tiling { texture: Texture, width: f32, height: f32, tile_position: Point, tile_scale: Point },
    NineSlice { texture: Texture, width: f32, height: f32, left: f32, top: f32, right: f32, bottom: f32 },
    Particles(Vec<Particle>),
    Graphics(*mut ZeusGraphics),
    Text(Box<Label>),
}
struct Node {
    position: Point,
    scale: Point,
    pivot: Point,
    skew: Point,
    anchor: Point,
    rotation: f32,
    alpha: f32,
    tint: u32,
    visible: bool,
    renderable: bool,
    z_index: i32,
    sortable_children: bool,
    blend_mode: BlendMode,
    label: String,
    parent: Weak<RefCell<Node>>,
    children: Vec<Container>,
    world: Matrix,
    kind: Kind,
}
impl Drop for Node {
    fn drop(&mut self) {
        if let Kind::Graphics(g) = self.kind {
            unsafe { zeusGraphicsDestroy(g) }
        }
        if let Kind::Sprite { animation: Some(a), .. } = &self.kind
            && let Some(id) = a.listener
        {
            Ticker::shared().remove(id);
        }
    }
}
impl Node {
    fn local(&self) -> Matrix {
        let (cx, sx, cy, sy) = if self.skew.x == 0. && self.skew.y == 0. {
            if self.rotation == 0. {
                (1., 0., 0., 1.)
            } else {
                let (s, c) = self.rotation.sin_cos();
                (c, s, -s, c)
            }
        } else {
            let (sx, cx) = (self.rotation + self.skew.y).sin_cos();
            let (s, c) = (self.rotation - self.skew.x).sin_cos();
            (cx, sx, -s, c)
        };
        let (a, b, c, d) = (cx * self.scale.x, sx * self.scale.x, cy * self.scale.y, sy * self.scale.y);
        Matrix { a, b, c, d, tx: self.position.x - (self.pivot.x * a + self.pivot.y * c), ty: self.position.y - (self.pivot.x * b + self.pivot.y * d) }
    }
    /// What it draws itself, in its own space.
    fn content(&mut self) -> Rectangle {
        let anchor = self.anchor;
        let anchored = |w: f32, h: f32| Rectangle::new(-anchor.x * w, -anchor.y * h, w, h);
        match &mut self.kind {
            Kind::Plain | Kind::Particles(_) => Rectangle::default(),
            Kind::Sprite { texture, .. } => anchored(texture.width(), texture.height()),
            Kind::Tiling { width, height, .. } | Kind::NineSlice { width, height, .. } => anchored(*width, *height),
            Kind::Graphics(g) => {
                let mut b = [0f32; 4];
                unsafe { zeusGraphicsBounds(*g, b.as_mut_ptr()) };
                Rectangle::new(b[0], b[1], b[2], b[3])
            }
            Kind::Text(label) => {
                label.layout();
                anchored(label.width, label.height)
            }
        }
    }
    fn bounds(&mut self, m: &Matrix, b: &mut [f32; 4]) {
        let own = self.content();
        if own.width > 0. && own.height > 0. {
            for i in 0..4 {
                let p = m.apply(Point::new(own.x + if i & 1 != 0 { own.width } else { 0. }, own.y + if i & 2 != 0 { own.height } else { 0. }));
                *b = [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)];
            }
        }
        for c in &self.children {
            let mut child = c.0.borrow_mut();
            if child.visible {
                let within = m.append(&child.local());
                child.bounds(&within, b);
            }
        }
    }
}
fn rectangle(b: [f32; 4]) -> Rectangle {
    if b[2] >= b[0] { Rectangle::new(b[0], b[1], b[2] - b[0], b[3] - b[1]) } else { Rectangle::default() }
}
const NOTHING: [f32; 4] = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];

/// One of an object's points: `sprite.anchor().set(0.5)`.
pub struct PointRef {
    node: Rc<RefCell<Node>>,
    pick: fn(&mut Node) -> Option<&mut Point>,
}
impl PointRef {
    pub fn get(&self) -> Point {
        (self.pick)(&mut self.node.borrow_mut()).map(|p| *p).unwrap_or_default()
    }
    /// One number for both, or `(x, y)`.
    pub fn set(&self, to: impl Into<Point>) {
        if let Some(p) = (self.pick)(&mut self.node.borrow_mut()) {
            *p = to.into();
        }
    }
    pub fn x(&self) -> f32 {
        self.get().x
    }
    pub fn y(&self) -> f32 {
        self.get().y
    }
    pub fn set_x(&self, x: f32) {
        self.set((x, self.y()))
    }
    pub fn set_y(&self, y: f32) {
        self.set((self.x(), y))
    }
}
/// What `add_child` takes: an object or a reference to one.
pub trait Child {
    fn container(&self) -> &Container;
}
impl<T: Child> Child for &T {
    fn container(&self) -> &Container {
        (**self).container()
    }
}
#[derive(Clone)]
pub struct Container(Rc<RefCell<Node>>);
/// The same object, not one like it.
impl PartialEq for Container {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl Child for Container {
    fn container(&self) -> &Container {
        self
    }
}
impl Default for Container {
    fn default() -> Self {
        Self::new()
    }
}
macro_rules! properties {
    ($($get:ident $set:ident $ty:ty),*) => { $(
        pub fn $get(&self) -> $ty { self.0.borrow().$get }
        pub fn $set(&self, v: $ty) { self.0.borrow_mut().$get = v }
    )* };
}
macro_rules! points {
    ($($name:ident),*) => { $(
        pub fn $name(&self) -> PointRef { PointRef { node: self.node(), pick: |n| Some(&mut n.$name) } }
    )* };
}
impl Container {
    pub fn new() -> Self {
        Self::of(Kind::Plain)
    }
    fn node(&self) -> Rc<RefCell<Node>> {
        self.0.clone()
    }
    fn of(kind: Kind) -> Self {
        Self(Rc::new(RefCell::new(Node {
            position: Point::default(),
            scale: Point::new(1., 1.),
            pivot: Point::default(),
            skew: Point::default(),
            anchor: Point::default(),
            rotation: 0.,
            alpha: 1.,
            tint: 0xffffff,
            visible: true,
            renderable: true,
            z_index: 0,
            sortable_children: false,
            blend_mode: BlendMode::Inherit,
            label: String::new(),
            parent: Weak::new(),
            children: Vec::new(),
            world: Matrix::default(),
            kind,
        })))
    }
    properties!(rotation set_rotation f32, alpha set_alpha f32, tint set_tint u32, visible set_visible bool, renderable set_renderable bool, z_index set_z_index i32, sortable_children set_sortable_children bool, blend_mode set_blend_mode BlendMode);
    points!(position, scale, pivot, skew);
    pub fn x(&self) -> f32 {
        self.0.borrow().position.x
    }
    pub fn y(&self) -> f32 {
        self.0.borrow().position.y
    }
    pub fn set_x(&self, x: f32) {
        self.0.borrow_mut().position.x = x
    }
    pub fn set_y(&self, y: f32) {
        self.0.borrow_mut().position.y = y
    }
    /// The rotation in degrees.
    pub fn angle(&self) -> f32 {
        self.rotation().to_degrees()
    }
    pub fn set_angle(&self, degrees: f32) {
        self.set_rotation(degrees.to_radians())
    }
    pub fn label(&self) -> String {
        self.0.borrow().label.clone()
    }
    pub fn set_label(&self, label: &str) {
        self.0.borrow_mut().label = label.into()
    }
    pub fn width(&self) -> f32 {
        let mut n = self.0.borrow_mut();
        match n.kind {
            Kind::Tiling { width, .. } | Kind::NineSlice { width, .. } => width,
            _ => n.scale.x.abs() * Self::extent(&mut n).width,
        }
    }
    pub fn height(&self) -> f32 {
        let mut n = self.0.borrow_mut();
        match n.kind {
            Kind::Tiling { height, .. } | Kind::NineSlice { height, .. } => height,
            _ => n.scale.y.abs() * Self::extent(&mut n).height,
        }
    }
    pub fn set_width(&self, v: f32) {
        let mut n = self.0.borrow_mut();
        if let Kind::Tiling { width, .. } | Kind::NineSlice { width, .. } = &mut n.kind {
            *width = v;
            return;
        }
        let w = Self::extent(&mut n).width;
        if w != 0. {
            n.scale.x = v.copysign(n.scale.x) / w;
        }
    }
    pub fn set_height(&self, v: f32) {
        let mut n = self.0.borrow_mut();
        if let Kind::Tiling { height, .. } | Kind::NineSlice { height, .. } = &mut n.kind {
            *height = v;
            return;
        }
        let h = Self::extent(&mut n).height;
        if h != 0. {
            n.scale.y = v.copysign(n.scale.y) / h;
        }
    }
    pub fn set_size(&self, width: f32, height: f32) {
        self.set_width(width);
        self.set_height(height);
    }
    /// What `width` and `height` scale: a sprite's texture, whatever its children are.
    fn extent(n: &mut Node) -> Rectangle {
        match &n.kind {
            Kind::Sprite { texture, .. } => texture.orig(),
            _ => Self::size(n),
        }
    }
    fn size(n: &mut Node) -> Rectangle {
        let mut b = NOTHING;
        n.bounds(&Matrix::default(), &mut b);
        rectangle(b)
    }
    pub fn parent(&self) -> Option<Container> {
        self.0.borrow().parent.upgrade().map(Container)
    }
    pub fn children(&self) -> Vec<Container> {
        self.0.borrow().children.clone()
    }
    /// Adds it last, taking it out of the parent it had, and gives it back.
    pub fn add_child<T: Child>(&self, child: T) -> T {
        let at = self.0.borrow().children.len();
        self.add_child_at(child, at)
    }
    pub fn add_child_at<T: Child>(&self, child: T, index: usize) -> T {
        let c = child.container().clone();
        if !Rc::ptr_eq(&c.0, &self.0) {
            c.remove_from_parent();
            c.0.borrow_mut().parent = Rc::downgrade(&self.0);
            let mut n = self.0.borrow_mut();
            let at = index.min(n.children.len());
            n.children.insert(at, c);
        }
        child
    }
    pub fn remove_child<T: Child>(&self, child: T) -> T {
        let c = child.container();
        let mut n = self.0.borrow_mut();
        if let Some(at) = n.children.iter().position(|x| Rc::ptr_eq(&x.0, &c.0)) {
            n.children.remove(at);
            drop(n);
            c.0.borrow_mut().parent = Weak::new();
        }
        child
    }
    pub fn remove_child_at(&self, index: usize) -> Option<Container> {
        let child = self.get_child_at(index)?;
        Some(self.remove_child(child))
    }
    pub fn remove_children(&self) {
        for c in std::mem::take(&mut self.0.borrow_mut().children) {
            c.0.borrow_mut().parent = Weak::new();
        }
    }
    pub fn remove_from_parent(&self) {
        if let Some(p) = self.parent() {
            p.remove_child(self);
        }
    }
    pub fn get_child_at(&self, index: usize) -> Option<Container> {
        self.0.borrow().children.get(index).cloned()
    }
    pub fn get_child_index(&self, child: &Container) -> Option<usize> {
        self.0.borrow().children.iter().position(|x| Rc::ptr_eq(&x.0, &child.0))
    }
    pub fn set_child_index(&self, child: &Container, index: usize) {
        if self.get_child_index(child).is_some() {
            self.remove_child(child);
            self.add_child_at(child, index);
        }
    }
    pub fn get_child_by_label(&self, label: &str, deep: bool) -> Option<Container> {
        let children = self.children();
        children.iter().find(|c| c.0.borrow().label == label).cloned().or_else(|| if deep { children.iter().find_map(|c| c.get_child_by_label(label, true)) } else { None })
    }
    /// Out of its parent, and its children out of it. Whoever still holds it keeps it.
    pub fn destroy(&self) {
        self.remove_from_parent();
        self.remove_children();
    }
    fn world(&self) -> Matrix {
        let within = self.parent().map(|p| p.world()).unwrap_or_default();
        within.append(&self.0.borrow().local())
    }
    pub fn get_global_position(&self) -> Point {
        let at = self.0.borrow().position;
        self.parent().map_or(at, |p| p.world().apply(at))
    }
    pub fn to_global(&self, p: impl Into<Point>) -> Point {
        self.world().apply(p.into())
    }
    /// A point of the screen, or of `from`, in this object's own space.
    pub fn to_local(&self, p: impl Into<Point>, from: Option<&Container>) -> Point {
        let p = p.into();
        self.world().apply_inverse(from.map_or(p, |f| f.to_global(p)))
    }
    pub fn get_local_bounds(&self) -> Rectangle {
        Self::size(&mut self.0.borrow_mut())
    }
    pub fn get_bounds(&self) -> Rectangle {
        let m = self.world();
        let mut b = NOTHING;
        self.0.borrow_mut().bounds(&m, &mut b);
        rectangle(b)
    }
    fn render(&self, r: &mut Pass, within: &Matrix, alpha: f32, tint: u32, blend: u8) {
        let mut n = self.0.borrow_mut();
        if !n.visible {
            return;
        }
        n.world = within.append(&n.local());
        let alpha = alpha * n.alpha;
        if alpha.is_nan() || alpha <= 0. {
            return;
        }
        let tint = if n.tint == 0xffffff { tint } else { multiply(tint, n.tint) };
        let blend = match n.blend_mode {
            BlendMode::Inherit => blend,
            mode => mode as u8 - 1,
        };
        if n.renderable {
            draw(&mut n, r, tint << 8 | (alpha.min(1.) * 255. + 0.5) as u32, blend);
        }
        if n.sortable_children && !n.children.is_sorted_by_key(|c| c.z_index()) {
            n.children.sort_by_key(|c| c.z_index());
        }
        let world = n.world;
        for c in &n.children {
            c.render(r, &world, alpha, tint, blend);
        }
    }
}
fn frame_of(s: &mut ZeusSprite, uv: [f32; 4], tint: u32) {
    (s.u, s.v, s.w, s.h, s.tint) = (uv[0], uv[1], uv[2], uv[3], tint);
}
fn draw(n: &mut Node, r: &mut Pass, rgba: u32, blend: u8) {
    let (m, anchor) = (n.world, n.anchor);
    match &mut n.kind {
        Kind::Plain => {}
        Kind::Sprite { texture, .. } => {
            let Some(source) = texture.drawn() else { return };
            let t = &texture.0;
            let inner = t.trim.unwrap_or(t.orig);
            let (w, h) = (inner.width, inner.height);
            let (left, top) = (t.trim.map_or(0., |r| r.x) - anchor.x * t.orig.width, t.trim.map_or(0., |r| r.y) - anchor.y * t.orig.height);
            let mut s = if t.rotated {
                // The source holds it turned a quarter clockwise: its columns are our rows, upwards.
                let turned = Matrix { a: -m.c, b: -m.d, c: m.a, d: m.b, tx: m.tx + m.c * (top + h) + m.a * left, ty: m.ty + m.d * (top + h) + m.b * left };
                r.place(&turned, 0., 0., h, w)
            } else {
                r.place(&m, left, top, w, h)
            };
            frame_of(&mut s, texture.uv(source), rgba);
            r.sprites(source, source.flags(blend), &[s]);
        }
        Kind::Tiling { texture, width, height, tile_position, tile_scale } => {
            let Some(source) = texture.drawn() else { return };
            if !(*width > 0. && *height > 0.) {
                return;
            }
            let (tw, th) = (source.width * tile_scale.x, source.height * tile_scale.y);
            let mut s = r.place(&m, -anchor.x * *width, -anchor.y * *height, *width, *height);
            frame_of(&mut s, [-tile_position.x / tw, -tile_position.y / th, *width / tw, *height / th], rgba);
            r.sprites(source, source.flags(blend) | ZEUS_SPRITE_REPEAT, &[s]);
        }
        Kind::NineSlice { texture, width, height, left, top, right, bottom } => {
            let Some(source) = texture.drawn() else { return };
            let mut cells = [ZeusSprite::default(); 9];
            let world = [m.a * r.sx, m.b * r.sy, m.c * r.sx, m.d * r.sy, m.tx * r.sx, m.ty * r.sy];
            let uv = texture.uv(source);
            let made = unsafe {
                zeusSpriteNineSlice(cells.as_mut_ptr(), world.as_ptr(), -anchor.x * *width, -anchor.y * *height, *width, *height, uv.as_ptr(), texture.width(), texture.height(), *left, *top, *right, *bottom, rgba)
            };
            r.sprites(source, source.flags(blend), &cells[..made.min(9)]);
        }
        Kind::Particles(all) => {
            let mut run: Vec<ZeusSprite> = Vec::new();
            let mut of: Option<Texture> = None;
            for p in all.iter() {
                let p = &p.0;
                let texture = p.texture.borrow();
                let Some(source) = texture.drawn() else { continue };
                let same = of.as_ref().and_then(Texture::drawn).is_some_and(|s| std::ptr::eq(s, source));
                if !same || run.len() == 4096 {
                    if let Some(last) = of.as_ref().and_then(Texture::drawn) {
                        r.sprites(last, last.flags(blend), &run);
                    }
                    run.clear();
                    of = Some(texture.clone());
                }
                let (sx, sy, turn) = (p.scale_x.get(), p.scale_y.get(), p.rotation.get());
                let local = if turn == 0. {
                    Matrix { a: sx, b: 0., c: 0., d: sy, tx: p.x.get(), ty: p.y.get() }
                } else {
                    let (sn, cs) = turn.sin_cos();
                    Matrix { a: cs * sx, b: sn * sx, c: -sn * sy, d: cs * sy, tx: p.x.get(), ty: p.y.get() }
                };
                let (w, h) = (texture.width(), texture.height());
                let mut s = r.place(&m.append(&local), -p.anchor_x.get() * w, -p.anchor_y.get() * h, w, h);
                let colour = if p.tint.get() == 0xffffff { rgba >> 8 } else { multiply(rgba >> 8, p.tint.get()) };
                frame_of(&mut s, texture.uv(source), colour << 8 | ((rgba & 255) as f32 * p.alpha.get().clamp(0., 1.) + 0.5) as u32);
                run.push(s);
            }
            if let Some(last) = of.as_ref().and_then(Texture::drawn) {
                r.sprites(last, last.flags(blend), &run);
            }
        }
        Kind::Graphics(g) => {
            let scene = unsafe { zeusGraphicsScene(*g) };
            if scene != 0 {
                r.drawing(scene, &m, rgba);
            }
        }
        Kind::Text(label) => {
            label.layout();
            let Some(font) = &label.font else { return };
            let colour = if label.style.fill == 0xffffff { rgba } else { multiply(rgba >> 8, label.style.fill) << 8 | (rgba & 255) };
            let (left, top) = (-anchor.x * label.width, -anchor.y * label.height);
            for g in &label.glyphs {
                let Some(source) = font.0.pages.get(g.page as usize).and_then(Texture::drawn) else { continue };
                let mut s = r.place(&m, left + g.x, top + g.y, g.w, g.h);
                frame_of(&mut s, [g.u / source.width, g.v / source.height, g.uw / source.width, g.vh / source.height], colour);
                r.sprites(source, source.flags(blend), &[s]);
            }
        }
    }
}
macro_rules! object {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone)]
        pub struct $name(Container);
        impl Deref for $name {
            type Target = Container;
            fn deref(&self) -> &Container {
                &self.0
            }
        }
        impl Child for $name {
            fn container(&self) -> &Container {
                &self.0
            }
        }
    };
}
macro_rules! of_kind {
    ($self:ident, $pattern:pat => $value:expr) => {
        match &mut $self.node().borrow_mut().kind {
            $pattern => $value,
            _ => unreachable!(),
        }
    };
}
object!(Sprite);
impl Sprite {
    pub fn new(texture: &Texture) -> Self {
        let made = Self(Container::of(Kind::Sprite { texture: texture.clone(), animation: None }));
        made.anchor().set(texture.default_anchor());
        made
    }
    pub fn texture(&self) -> Texture {
        of_kind!(self, Kind::Sprite { texture, .. } => texture.clone())
    }
    pub fn set_texture(&self, t: &Texture) {
        of_kind!(self, Kind::Sprite { texture, .. } => *texture = t.clone())
    }
    points!(anchor);
}
impl From<&Texture> for Sprite {
    fn from(texture: &Texture) -> Self {
        Self::new(texture)
    }
}
/// Of a texture that Assets has loaded, by the name it was loaded under.
impl From<&str> for Sprite {
    fn from(id: &str) -> Self {
        Self::new(&Texture::from(id))
    }
}
object!(
    /// A sprite that plays its textures in turn, on `Ticker::shared()`.
    AnimatedSprite
);
impl AnimatedSprite {
    pub fn new(textures: &[Texture]) -> Self {
        let first = textures.first().cloned().unwrap_or_else(Texture::empty);
        let animation = Animation { textures: textures.to_vec(), speed: 1., looping: true, listener: None, frame: 0, time: 0., on_complete: None, on_loop: None, on_frame_change: None };
        let made = Self(Container::of(Kind::Sprite { texture: first.clone(), animation: Some(Box::new(animation)) }));
        made.anchor().set(first.default_anchor());
        made
    }
    points!(anchor);
    fn with<R>(&self, f: impl FnOnce(&mut Animation, &mut Texture) -> R) -> R {
        of_kind!(self, Kind::Sprite { texture, animation: Some(a) } => f(a, texture))
    }
    pub fn texture(&self) -> Texture {
        self.with(|_, t| t.clone())
    }
    /// Frames of it a ticker frame.
    pub fn animation_speed(&self) -> f32 {
        self.with(|a, _| a.speed)
    }
    pub fn set_animation_speed(&self, v: f32) {
        self.with(|a, _| a.speed = v)
    }
    pub fn looping(&self) -> bool {
        self.with(|a, _| a.looping)
    }
    /// PixiJS's `loop`.
    pub fn set_loop(&self, v: bool) {
        self.with(|a, _| a.looping = v)
    }
    pub fn playing(&self) -> bool {
        self.with(|a, _| a.listener.is_some())
    }
    pub fn current_frame(&self) -> usize {
        self.with(|a, _| a.frame)
    }
    pub fn total_frames(&self) -> usize {
        self.with(|a, _| a.textures.len())
    }
    pub fn set_on_complete(&self, f: impl FnMut() + 'static) {
        self.with(|a, _| a.on_complete = Some(Box::new(f)))
    }
    pub fn set_on_loop(&self, f: impl FnMut() + 'static) {
        self.with(|a, _| a.on_loop = Some(Box::new(f)))
    }
    pub fn set_on_frame_change(&self, f: impl FnMut(usize) + 'static) {
        self.with(|a, _| a.on_frame_change = Some(Box::new(f)))
    }
    pub fn play(&self) {
        if self.playing() || self.total_frames() == 0 {
            return;
        }
        let node = Rc::downgrade(&self.node());
        let id = Ticker::shared().add_with_priority(
            move |t| {
                if let Some(node) = node.upgrade() {
                    AnimatedSprite(Container(node)).update(t.delta_time());
                }
            },
            UPDATE_PRIORITY_HIGH,
        );
        self.with(|a, _| a.listener = Some(id));
    }
    pub fn stop(&self) {
        if let Some(id) = self.with(|a, _| a.listener.take()) {
            Ticker::shared().remove(id);
        }
    }
    pub fn goto_and_stop(&self, frame: usize) {
        self.stop();
        self.show(frame as f32);
    }
    pub fn goto_and_play(&self, frame: usize) {
        self.show(frame as f32);
        self.play();
    }
    fn update(&self, delta: f32) {
        let (next, n, looping) = self.with(|a, _| (a.time + a.speed * delta, a.textures.len() as f32, a.looping));
        let around = next < 0. || next >= n;
        if around && !looping {
            self.goto_and_stop(if next < 0. { 0 } else { n as usize - 1 });
            self.call(|a| &mut a.on_complete);
            return;
        }
        self.show(next - (next / n).floor() * n);
        if around {
            self.call(|a| &mut a.on_loop);
        }
    }
    fn show(&self, at: f32) {
        let changed = self.with(|a, texture| {
            a.time = at;
            let frame = (at.max(0.) as usize).min(a.textures.len().saturating_sub(1));
            if frame == a.frame || a.textures.is_empty() {
                return None;
            }
            a.frame = frame;
            *texture = a.textures[frame].clone();
            Some(frame)
        });
        if let Some(frame) = changed
            && let Some(mut f) = self.with(|a, _| a.on_frame_change.take())
        {
            f(frame);
            self.with(|a, _| a.on_frame_change = a.on_frame_change.take().or(Some(f)));
        }
    }
    /// Calls it with the object free, so that it may change the object.
    fn call(&self, which: fn(&mut Animation) -> &mut Option<Box<dyn FnMut()>>) {
        if let Some(mut f) = self.with(|a, _| which(a).take()) {
            f();
            self.with(|a, _| {
                let slot = which(a);
                *slot = slot.take().or(Some(f));
            });
        }
    }
}
object!(
    /// A whole texture repeated over a rectangle. (Not a frame of a sheet: a GPU repeats only whole textures.)
    TilingSprite
);
impl TilingSprite {
    pub fn new(texture: &Texture, width: f32, height: f32) -> Self {
        Self(Container::of(Kind::Tiling { texture: texture.clone(), width, height, tile_position: Point::default(), tile_scale: Point::new(1., 1.) }))
    }
    points!(anchor);
    pub fn tile_position(&self) -> PointRef {
        PointRef {
            node: self.node(),
            pick: |n| match &mut n.kind {
                Kind::Tiling { tile_position, .. } => Some(tile_position),
                _ => None,
            },
        }
    }
    pub fn tile_scale(&self) -> PointRef {
        PointRef {
            node: self.node(),
            pick: |n| match &mut n.kind {
                Kind::Tiling { tile_scale, .. } => Some(tile_scale),
                _ => None,
            },
        }
    }
}
pub struct NineSliceOptions {
    pub left_width: f32,
    pub top_height: f32,
    pub right_width: f32,
    pub bottom_height: f32,
    /// The texture's own if none.
    pub width: Option<f32>,
    pub height: Option<f32>,
}
impl Default for NineSliceOptions {
    fn default() -> Self {
        Self { left_width: 10., top_height: 10., right_width: 10., bottom_height: 10., width: None, height: None }
    }
}
object!(
    /// A texture whose border keeps its size as the middle stretches.
    NineSliceSprite
);
impl NineSliceSprite {
    pub fn new(texture: &Texture, o: NineSliceOptions) -> Self {
        Self(Container::of(Kind::NineSlice {
            texture: texture.clone(),
            width: o.width.unwrap_or(texture.width()),
            height: o.height.unwrap_or(texture.height()),
            left: o.left_width,
            top: o.top_height,
            right: o.right_width,
            bottom: o.bottom_height,
        }))
    }
    points!(anchor);
}
object!(
    /// Many light sprites with no children of their own.
    ParticleContainer
);
impl Default for ParticleContainer {
    fn default() -> Self {
        Self::new()
    }
}
impl ParticleContainer {
    pub fn new() -> Self {
        Self(Container::of(Kind::Particles(Vec::new())))
    }
    pub fn add_particle(&self, p: Particle) -> Particle {
        of_kind!(self, Kind::Particles(all) => all.push(p.clone()));
        p
    }
    pub fn remove_particle(&self, p: &Particle) {
        of_kind!(self, Kind::Particles(all) => all.retain(|q| !Rc::ptr_eq(&q.0, &p.0)))
    }
    pub fn remove_particles(&self) {
        of_kind!(self, Kind::Particles(all) => all.clear())
    }
    pub fn particle_children(&self) -> Vec<Particle> {
        of_kind!(self, Kind::Particles(all) => all.clone())
    }
}
#[derive(Copy, Clone, Debug)]
pub struct FillStyle {
    pub color: u32,
    pub alpha: f32,
}
impl From<u32> for FillStyle {
    fn from(color: u32) -> Self {
        Self { color, alpha: 1. }
    }
}
#[derive(Copy, Clone, Debug)]
pub struct StrokeStyle {
    pub color: u32,
    pub width: f32,
    pub alpha: f32,
}
impl Default for StrokeStyle {
    fn default() -> Self {
        Self { color: 0xffffff, width: 1., alpha: 1. }
    }
}
impl From<u32> for StrokeStyle {
    fn from(color: u32) -> Self {
        Self { color, ..Default::default() }
    }
}
fn rgba(color: u32, alpha: f32) -> u32 {
    (color & 0xffffff) << 8 | (alpha.clamp(0., 1.) * 255. + 0.5) as u32
}
object!(
    /// Shapes, kept as one drawing of the vector device and compiled when they change.
    Graphics
);
impl Default for Graphics {
    fn default() -> Self {
        Self::new()
    }
}
macro_rules! shapes {
    ($($name:ident => $call:ident($($arg:ident: $ty:ty),*)),* $(,)?) => { $(
        pub fn $name(&self, $($arg: $ty),*) -> &Self {
            unsafe { $call(self.raw() $(, $arg)*) };
            self
        }
    )* };
}
impl Graphics {
    pub fn new() -> Self {
        Self(Container::of(Kind::Graphics(unsafe { zeusGraphicsCreate() })))
    }
    fn raw(&self) -> *mut ZeusGraphics {
        of_kind!(self, Kind::Graphics(g) => *g)
    }
    shapes!(
        clear => zeusGraphicsClear(),
        move_to => zeusGraphicsMoveTo(x: f32, y: f32),
        line_to => zeusGraphicsLineTo(x: f32, y: f32),
        quadratic_curve_to => zeusGraphicsQuadTo(cpx: f32, cpy: f32, x: f32, y: f32),
        bezier_curve_to => zeusGraphicsCurveTo(x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32),
        arc => zeusGraphicsArc(x: f32, y: f32, radius: f32, start: f32, end: f32, counterclockwise: bool),
        close_path => zeusGraphicsClose(),
        rect => zeusGraphicsRect(x: f32, y: f32, width: f32, height: f32),
        round_rect => zeusGraphicsRoundRect(x: f32, y: f32, width: f32, height: f32, radius: f32),
        ellipse => zeusGraphicsEllipse(x: f32, y: f32, rx: f32, ry: f32),
    );
    pub fn circle(&self, x: f32, y: f32, radius: f32) -> &Self {
        self.ellipse(x, y, radius, radius)
    }
    /// `[x0, y0, x1, y1, ...]`, closed.
    pub fn poly(&self, xy: &[f32]) -> &Self {
        unsafe { zeusGraphicsPoly(self.raw(), xy.as_ptr(), xy.len() / 2, true) };
        self
    }
    /// A colour, or a `FillStyle` with an alpha.
    pub fn fill(&self, style: impl Into<FillStyle>) -> &Self {
        let s = style.into();
        unsafe { zeusGraphicsFill(self.raw(), rgba(s.color, s.alpha)) };
        self
    }
    /// A colour, or a `StrokeStyle` with a width and an alpha.
    pub fn stroke(&self, style: impl Into<StrokeStyle>) -> &Self {
        let s = style.into();
        unsafe { zeusGraphicsStroke(self.raw(), rgba(s.color, s.alpha), s.width) };
        self
    }
}
object!(
    /// Text in a bitmap font that Assets loaded, by the font's face name.
    BitmapText
);
impl BitmapText {
    pub fn new(text: &str, style: TextStyle) -> Self {
        Self(Container::of(Kind::Text(Box::new(Label { text: text.into(), style, glyphs: Vec::new(), font: None, width: 0., height: 0., fresh: false }))))
    }
    points!(anchor);
    pub fn text(&self) -> String {
        of_kind!(self, Kind::Text(l) => l.text.clone())
    }
    pub fn set_text(&self, text: &str) {
        of_kind!(self, Kind::Text(l) => if l.text != text {
            l.text = text.into();
            l.fresh = false;
        })
    }
    pub fn style(&self) -> TextStyle {
        of_kind!(self, Kind::Text(l) => l.style.clone())
    }
    pub fn set_style(&self, style: TextStyle) {
        of_kind!(self, Kind::Text(l) => {
            l.style = style;
            l.fresh = false;
        })
    }
}

// ---- Renderer and Application ------------------------------------------------
/// One batch being recorded for one target.
struct Pass {
    encoder: WGPUCommandEncoder,
    target: WGPUTexture,
    style: ZeusVectorStyle,
    /// Canvas units a pixel of the target.
    sx: f32,
    sy: f32,
}
impl Pass {
    fn place(&self, m: &Matrix, x: f32, y: f32, w: f32, h: f32) -> ZeusSprite {
        ZeusSprite {
            a: m.a * w * self.sx,
            b: m.b * w * self.sy,
            c: m.c * h * self.sx,
            d: m.d * h * self.sy,
            x: (m.a * x + m.c * y + m.tx) * self.sx,
            y: (m.b * x + m.d * y + m.ty) * self.sy,
            ..Default::default()
        }
    }
    fn sprites(&mut self, source: &Source, flags: u32, sprites: &[ZeusSprite]) {
        let Some(texture) = &source.gpu else { return };
        if sprites.is_empty() {
            return;
        }
        let mut room = unsafe { zeusSpriteAdd(texture.raw(), flags, sprites.len()) };
        if room.is_null() {
            self.flush();
            room = unsafe { zeusSpriteAdd(texture.raw(), flags, sprites.len()) };
        }
        if !room.is_null() {
            unsafe { std::ptr::copy_nonoverlapping(sprites.as_ptr(), room, sprites.len()) };
        }
    }
    fn drawing(&mut self, scene: ZeusVector, m: &Matrix, rgba: u32) {
        if unsafe { zeusVectorRoom() } < 9 {
            self.flush();
        }
        let t = ZeusVectorTransform { a: m.a * self.sx, b: m.b * self.sy, c: m.c * self.sx, d: m.d * self.sy, x: m.tx * self.sx, y: m.ty * self.sy };
        unsafe { zeusVectorDrawTransform(scene, &t, rgba) };
    }
    fn encode(&self) {
        if !unsafe { zeusVectorEncode(self.encoder, self.target) } {
            eprintln!("pixi: {}", crate::vector::error());
        }
    }
    /// A batch holds a megabyte: what is recorded is drawn, and the next goes over it.
    fn flush(&mut self) {
        self.encode();
        self.style.flags |= ZEUS_VECTOR_LOAD;
        unsafe { zeusVectorBeginBatch(&self.style, 0) };
    }
}
struct RendererState {
    surface: RefCell<Option<Rc<gpu::Surface>>>,
    width: Cell<f32>,
    height: Cell<f32>,
    background: Cell<(u32, f32)>,
    antialias: Cell<bool>,
    resizing: Cell<bool>,
    resized: Rc<Cell<bool>>,
    follow: Cell<bool>,
    resize: RefCell<Option<crate::Subscription>>,
}
#[derive(Clone)]
pub struct Renderer(Rc<RendererState>);
impl Renderer {
    pub fn width(&self) -> f32 {
        self.0.width.get()
    }
    pub fn height(&self) -> f32 {
        self.0.height.get()
    }
    pub fn screen(&self) -> Rectangle {
        Rectangle::new(0., 0., self.width(), self.height())
    }
    pub fn set_background(&self, color: u32, alpha: f32) {
        self.0.background.set((color, alpha))
    }
    fn pass(&self, root: &Container, to: WGPUTexture, w: f32, h: f32, clear: u32, keep: bool) -> Result<()> {
        let g = ready().ok_or(Error(WEB_INVALID))?;
        let encoder = gpu::CommandEncoder::adopt(unsafe { wgpuDeviceCreateCommandEncoder(g.device.raw(), null()) })?;
        let mut style = crate::vector::style();
        style.flags = (if self.0.antialias.get() { 0 } else { ZEUS_VECTOR_ALIASED }) | (if keep { ZEUS_VECTOR_LOAD } else { 0 });
        let mut pass = Pass { encoder: encoder.raw(), target: to, style, sx: 1280. / w, sy: 720. / h };
        unsafe { zeusVectorBeginBatch(&pass.style, clear) };
        root.render(&mut pass, &Matrix::default(), 1., 0xffffff, 0);
        pass.encode();
        let commands = gpu::CommandBuffer::adopt(unsafe { wgpuCommandEncoderFinish(encoder.raw(), null()) })?;
        unsafe { wgpuQueueSubmit(g.queue.raw(), 1, &commands.raw()) };
        Ok(())
    }
    /// Onto the screen, and shown.
    pub fn render(&self, container: &Container) {
        let Some(surface) = self.0.surface.borrow().clone() else { return };
        if self.0.follow.get() && self.0.resized.replace(false) {
            let (w, h) = crate::picture_size();
            self.resize(w, h);
        }
        let mut current = WGPUSurfaceTexture::default();
        unsafe { wgpuSurfaceGetCurrentTexture(surface.raw(), &mut current) };
        let Ok(picture) = gpu::Texture::adopt(current.texture) else { return };
        let (color, alpha) = self.0.background.get();
        if self.pass(container, picture.raw(), self.width(), self.height(), rgba(color, alpha), false).is_ok() {
            unsafe { wgpuSurfacePresent(surface.raw()) };
        }
    }
    /// Into a texture, over what it holds unless `clear`.
    pub fn render_to(&self, container: &Container, target: &RenderTexture, clear: bool) {
        if let Some(source) = target.0.drawn()
            && let Some(texture) = &source.gpu
        {
            let _ = self.pass(container, texture.raw(), source.width, source.height, 0, !clear);
        }
    }
    fn config(w: u32, h: u32) -> WGPUSurfaceConfiguration {
        WGPUSurfaceConfiguration { format: WGPUTextureFormat_RGBA8Unorm, usage: WGPUTextureUsage_RenderAttachment, width: w, height: h, presentMode: WGPUPresentMode_Fifo, ..Default::default() }
    }
    /// The old picture size is drawn until the new surface is ready.
    pub fn resize(&self, w: u32, h: u32) {
        let (Some(surface), Some(g)) = (self.0.surface.borrow().clone(), ready()) else { return };
        if self.0.resizing.get() || w == 0 || h == 0 || (w as f32 == self.width() && h as f32 == self.height()) {
            return;
        }
        self.0.resizing.set(true);
        let state = self.0.clone();
        crate::spawn_local(async move {
            let done = surface.configure_async(&g.device, Self::config(w, h), &[]).await;
            state.resizing.set(false);
            if done.is_ok() {
                state.width.set(w as f32);
                state.height.set(h as f32);
            }
        });
    }
}
pub struct ApplicationOptions {
    pub background: u32,
    pub background_alpha: f32,
    /// The console's suggested picture if zero, followed as it changes.
    pub width: u32,
    pub height: u32,
    /// Smooth edges for shapes, at four samples a pixel. Sprites do not need it.
    pub antialias: bool,
    pub auto_start: bool,
}
impl Default for ApplicationOptions {
    fn default() -> Self {
        Self { background: 0, background_alpha: 1., width: 0, height: 0, antialias: false, auto_start: true }
    }
}
struct App {
    stage: Container,
    renderer: Renderer,
    ticker: Ticker,
}
#[derive(Clone)]
pub struct Application(Rc<App>);
impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}
impl Application {
    pub fn new() -> Self {
        let renderer = Renderer(Rc::new(RendererState {
            surface: RefCell::new(None),
            width: Cell::new(0.),
            height: Cell::new(0.),
            background: Cell::new((0, 1.)),
            antialias: Cell::new(false),
            resizing: Cell::new(false),
            resized: Rc::new(Cell::new(false)),
            follow: Cell::new(false),
            resize: RefCell::new(None),
        }));
        Self(Rc::new(App { stage: Container::new(), renderer, ticker: Ticker::new() }))
    }
    pub async fn init(&self, o: ApplicationOptions) -> Result<()> {
        let g = device().await?;
        let r = &self.0.renderer.0;
        r.background.set((o.background, o.background_alpha));
        r.antialias.set(o.antialias);
        r.follow.set(o.width == 0 || o.height == 0);
        let (w, h) = if r.follow.get() { crate::picture_size() } else { (o.width, o.height) };
        let surface = Rc::new(g.instance.surface()?);
        surface.configure_async(&g.device, Renderer::config(w, h), &[]).await?;
        r.width.set(w as f32);
        r.height.set(h as f32);
        *r.surface.borrow_mut() = Some(surface);
        if !unsafe { zeusSpritePrepare(WGPUTextureFormat_RGBA8Unorm, if o.antialias { 0 } else { ZEUS_VECTOR_ALIASED }) } {
            eprintln!("pixi: {}", crate::vector::error());
            return Err(Error(WEB_REFUSED));
        }
        if r.follow.get() {
            let resized = r.resized.clone();
            *r.resize.borrow_mut() = Some(crate::listen(EVENT_RESIZE, move |_| resized.set(true)));
        }
        let (stage, renderer) = (self.0.stage.clone(), self.0.renderer.clone());
        self.0.ticker.add_with_priority(move |_| renderer.render(&stage), UPDATE_PRIORITY_LOW);
        if o.auto_start {
            self.0.ticker.start();
        }
        Ok(())
    }
    pub fn stage(&self) -> Container {
        self.0.stage.clone()
    }
    pub fn renderer(&self) -> Renderer {
        self.0.renderer.clone()
    }
    pub fn ticker(&self) -> Ticker {
        self.0.ticker.clone()
    }
    pub fn screen(&self) -> Rectangle {
        self.0.renderer.screen()
    }
    pub fn render(&self) {
        self.0.renderer.render(&self.0.stage)
    }
    pub fn start(&self) {
        self.0.ticker.start()
    }
    pub fn stop(&self) {
        self.0.ticker.stop()
    }
}
