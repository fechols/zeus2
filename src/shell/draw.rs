//! All the launcher draws with: rectangles, pictures and text on SDL's
//! renderer, and the rows a controller steps through.
mod art;
pub use art::Icon;
use super::T;
use crate::{input::View, library::Console};
use fontdue::{Font, FontSettings, Metrics};
use sdl3::{
    keyboard::Keycode,
    pixels::PixelFormat,
    rect::Rect,
    render::{BlendMode, Canvas, FRect, Texture, TextureCreator},
    video::{Window, WindowContext, WindowFlags},
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub type Rgb = (u8, u8, u8);
pub const CYAN: Rgb = (81, 237, 255);
pub const INK: Rgb = (7, 11, 26);
pub const WHITE: Rgb = (255, 255, 255);
pub const AMBER: Rgb = (255, 196, 123);
/// `zeus-logo.svg` at 512 pixels.
static LOGO: &[u8] = include_bytes!("../../assets/zeus-logo.png");
fn font(data: &[u8], collection_index: u32) -> Option<Font> {
    Font::from_bytes(data, FontSettings { collection_index, load_substitutions: false, ..Default::default() }).ok()
}

pub(super) fn fallback() -> &'static Font {
    static NOTO: std::sync::LazyLock<Font> = std::sync::LazyLock::new(|| font(zeus_runtime::fonts::bytes(), 0).expect("Noto Sans"));
    &NOTO
}

#[cfg(windows)]
fn installed(locale: &str) -> Option<(std::path::PathBuf, u32)> {
    let root = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    let files: &[&str] = match locale {
        "ja" => &["YuGothM.ttc", "msgothic.ttc"],
        "zh-Hans" => &["msyh.ttc", "simsun.ttc"],
        _ => &["segoeui.ttf"],
    };
    files.iter().map(|name| (root.join(name), 0)).find(|(path, _)| path.is_file())
}

#[cfg(target_os = "macos")]
fn installed(locale: &str) -> Option<(std::path::PathBuf, u32)> {
    let fonts = std::path::Path::new("/System/Library/Fonts");
    let names: &[&str] = match locale {
        "ja" => &["ヒラギノ角ゴシック W3.ttc", "Supplemental/Arial Unicode.ttf"],
        "zh-Hans" => &["PingFang.ttc", "Hiragino Sans GB.ttc", "Supplemental/Arial Unicode.ttf"],
        _ => &["Supplemental/Arial.ttf", "Helvetica.ttc"],
    };
    names.iter().map(|name| (fonts.join(name), 0)).find(|(path, _)| path.is_file())
}

#[cfg(target_os = "linux")]
fn installed(locale: &str) -> Option<(std::path::PathBuf, u32)> {
    let root = std::path::Path::new("/usr/share/fonts");
    let files: &[(&str, u32)] = match locale {
        "ja" | "zh-Hans" => &[
            ("opentype/noto/NotoSansCJK-Regular.ttc", if locale == "ja" { 0 } else { 2 }),
            ("truetype/droid/DroidSansFallbackFull.ttf", 0),
            ("truetype/wqy/wqy-zenhei.ttc", 0),
        ],
        _ => &[("truetype/dejavu/DejaVuSans.ttf", 0), ("truetype/noto/NotoSans-Regular.ttf", 0)],
    };
    files.iter().map(|(name, index)| (root.join(name), *index)).find(|(path, _)| path.is_file())
}

pub(super) fn load_font(locale: &str) -> Option<Font> {
    let (path, index) = installed(locale)?;
    font(&std::fs::read(path).ok()?, index)
}

/// Positions and sizes are layout units: the window is 720 of them high (or
/// 1280 wide, if it is narrower than that) at a text scale of 100%.
pub struct Ui<'a> {
    // Rust drops fields in declaration order. Release Vulkan wrappers
    // before destroying the renderer, including on an early error.
    pictures: Vec<crate::vulkan::Shown>,
    pub scaler: super::scale::Scaler<'a>,
    pub canvas: Canvas<Window>,
    creator: &'a TextureCreator<WindowContext>,
    latin: Option<Font>,
    bold: Option<Font>,
    strong: bool,
    art: HashMap<&'static str, Texture<'a>>,
    pub locales: Vec<(&'static str, &'static str)>,
    // The CJK faces are large: one is loaded, on another thread, only when a
    // character first needs it.
    cjk: Option<Font>,
    loading: Option<crossbeam_channel::Receiver<Option<Font>>>,
    japanese: bool,
    glyphs: HashMap<(char, u16, bool), (Option<Texture<'a>>, Metrics)>,
    images: HashMap<String, Texture<'a>>,
    mark_drawn: bool,
    /// The game's last picture.
    pub picture: Option<(Texture<'a>, u32, u32)>,
    /// The device shared by the console's renderer and its presentation ring.
    pub gpu: Option<&'a crate::vulkan::Gpu>,
    pub shown: Option<usize>,
    pub u: f32,
    pub w: f32,
    pub h: f32,
    pub contrast: bool,
    pub reduced: bool,
    pub live: bool,
    pub can_watch: bool,
    pub opacity: f32,
    pub hover: Option<(f32, f32)>,
    pub swipe: f32,
    pub click: Option<(f32, f32)>,
    /// Where the wheel turned, and how far.
    pub wheel: (f32, f32, f32),
    pub typed: String,
    clip: Option<(f32, f32, f32, f32)>,
    start: std::time::Instant,
}
impl<'a> Ui<'a> {
    pub fn new(mut canvas: Canvas<Window>, creator: &'a TextureCreator<WindowContext>, gpu: Option<&'a crate::vulkan::Gpu>) -> Self {
        canvas.set_blend_mode(BlendMode::Blend);
        let (latin, start) = (load_font("en"), std::time::Instant::now());
        let locales = super::LOCALES.into_iter().filter(|(id, _)| !matches!(*id, "ja" | "zh-Hans") || installed(id).is_some()).collect();
        let (glyphs, images, typed) = Default::default();
        let (cjk, loading, picture, click, clip, japanese, contrast) = Default::default();
        let bold = installed("en").and_then(|(path, index)| {
            let name = match path.file_name()?.to_str()? {
                "segoeui.ttf" => "segoeuib.ttf",
                "DejaVuSans.ttf" => "DejaVuSans-Bold.ttf",
                _ => "NotoSans-Bold.ttf",
            };
            font(&std::fs::read(path.with_file_name(name)).ok()?, index)
        });
        Self {
            art: HashMap::new(),
            strong: false,
            bold,
            live: false,
            can_watch: true,
            reduced: false,
            opacity: 1.,
            hover: None,
            swipe: 0.,
            gpu,
            pictures: vec![],
            scaler: Default::default(),
            shown: None,
            canvas,
            creator,
            latin,
            locales,
            cjk,
            loading,
            japanese,
            glyphs,
            images,
            mark_drawn: false,
            picture,
            u: 0.,
            w: 0.,
            h: 0.,
            contrast,
            click,
            wheel: (0., 0., 0.),
            typed,
            clip,
            start,
        }
    }
    /// Start a frame: measure the window and clear it.
    pub fn begin(&mut self, c: &Console, japanese: bool) {
        let (w, h) = self.canvas.output_size().unwrap_or((1280, 720));
        let (w, h) = (w.max(1), h.max(1));
        let u = f32::from(c.scale) / 100. * (w as f32 / 1280.).min(h as f32 / 720.);
        if u != self.u || japanese != self.japanese {
            self.glyphs.clear()
        }
        if japanese != self.japanese {
            (self.cjk, self.loading) = (None, None)
        }
        (self.u, self.w, self.h, self.contrast, self.japanese) = (u, w as f32 / u, h as f32 / u, c.contrast, japanese);
        (self.click, self.wheel.2) = (None, 0.);
        self.reduced = c.reduce_motion;
        self.mark_drawn = false;
        self.live = false;
        self.can_watch = true;
        self.opacity = 1.;
        self.hover = None;
        self.swipe = 0.;
        self.typed.clear();
        // Beside a game's picture the window is black, as a display's own bars are.
        let game = self.shown.is_some() || self.picture.is_some();
        self.canvas.set_draw_color(if c.contrast || game { (0, 0, 0) } else { INK });
        self.canvas.clear();
    }
    pub fn panel(&self) -> Rgb {
        if self.contrast { (0, 0, 0) } else { (27, 37, 62) }
    }
    pub fn dim(&self) -> Rgb {
        if self.contrast { WHITE } else { (178, 193, 219) }
    }
    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgb) {
        self.shade(x, y, w, h, c, 255)
    }
    pub fn shade(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgb, alpha: u8) {
        let u = self.u;
        self.canvas.set_draw_color((c.0, c.1, c.2, (f32::from(alpha) * self.opacity).round() as u8));
        let _ = self.canvas.fill_rect(FRect::new((x * u).round(), (y * u).round(), (w * u).round(), (h * u).round()));
    }
    /// The ground of a row, a key or a cover: outlined where contrast is wanted.
    pub fn plate(&mut self, x: f32, y: f32, w: f32, h: f32, lit: bool) {
        self.round(x, y, w, h, 9., if lit { CYAN } else { self.panel() }, 255);
        if self.contrast && !lit {
            self.frame(x, y, w, h, 2., WHITE)
        }
    }
    pub fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, c: Rgb) {
        for (x, y, w, h) in [(x, y, w, t), (x, y + h - t, w, t), (x, y, t, h), (x + w - t, y, t, h)] {
            self.fill(x, y, w, h, c)
        }
    }
    /// Three dots indicate work in progress.
    pub fn busy(&mut self, x: f32, y: f32, size: f32) {
        let lit = self.start.elapsed().as_millis() / 220 % 3;
        for i in 0..3 {
            self.round(
                x + i as f32 * size * 1.8,
                y,
                size,
                size,
                size / 2.,
                if self.reduced || i == lit { CYAN } else { self.dim() },
                255,
            )
        }
    }
    pub fn clip(&mut self, area: Option<(f32, f32, f32, f32)>) {
        let u = self.u;
        self.clip = area;
        self.canvas.set_clip_rect(area.map(|(x, y, w, h)| Rect::new((x * u) as i32, (y * u) as i32, (w * u) as u32, (h * u) as u32)));
    }
    /// Was this place clicked or touched?
    pub fn hit(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let inside = |p: (f32, f32), (x, y, w, h)| p.0 >= x && p.0 < x + w && p.1 >= y && p.1 < y + h;
        self.click.is_some_and(|p| inside(p, (x, y, w, h)) && self.clip.is_none_or(|c| inside(p, c)))
    }
    // A picture as large as fits in the box, its shape kept; in pixels.
    fn fit_box(&self, size: (u32, u32), x: f32, y: f32, w: f32, h: f32) -> (FRect, f32) {
        let (iw, ih) = (size.0 as f32, size.1 as f32);
        let scale = (w / iw).min(h / ih) * self.u;
        let (pw, ph) = (iw * scale, ih * scale);
        (FRect::new(x * self.u + (w * self.u - pw) / 2., y * self.u + (h * self.u - ph) / 2., pw, ph), scale)
    }
    pub fn image(&mut self, key: &str, image: &(u32, u32, Vec<u8>), x: f32, y: f32, w: f32, h: f32) {
        if !self.images.contains_key(key) {
            if self.images.len() >= 64 {
                self.images.clear()
            }
            let creator: &'a TextureCreator<WindowContext> = self.creator;
            let Ok(mut t) = creator.create_texture_static(PixelFormat::RGBA32, image.0, image.1) else {
                return;
            };
            let _ = t.update(None, &image.2, image.0 as usize * 4);
            self.images.insert(key.into(), t);
        }
        let to = self.fit_box((image.0, image.1), x, y, w, h).0;
        let texture = self.images.get_mut(key).unwrap();
        texture.set_blend_mode(BlendMode::Blend);
        texture.set_alpha_mod((self.opacity * 255.) as u8);
        let _ = self.canvas.copy(texture, None, to);
    }
    /// A cartridge with a small mirrored sprite on its label. The ID stays
    /// the same across updates and changes of language. Never use game art
    /// for a cover that the current player is too young to see.
    pub fn cartridge(&mut self, id: &str, x: f32, y: f32, w: f32, h: f32) {
        const COLORS: [Rgb; 8] = [
            CYAN, (255, 144, 161), (170, 166, 255), (125, 205, 255),
            AMBER, (159, 222, 130), (239, 158, 230), (255, 217, 114),
        ];
        let bits = id.bytes().fold(0u32, |n, c| n.wrapping_mul(31).wrapping_add(c.into()))
            .wrapping_mul(0x9e37_79b1);
        let (r, g, b) = if self.contrast { WHITE } else { COLORS[(bits >> 29) as usize] };
        if !self.contrast {
            self.fill(x, y, w, h, (12 + r / 7, 19 + g / 7, 32 + b / 7));
        }
        // Align the pixel grid to the actual output, including at fractional scales.
        let u = self.u;
        let px = (h * u / 19.).round().max(1.);
        let (left, top) = (((x + w / 2.) * u - px * 7.).round(), ((y + h / 2.) * u - px * 6.5).round());
        let ink = if self.contrast { (0, 0, 0) } else { INK };
        let mut rect = |x: u8, y: u8, w: u8, h: u8, color| {
            self.fill((left + f32::from(x) * px) / u, (top + f32::from(y) * px) / u,
                      f32::from(w) * px / u, f32::from(h) * px / u, color);
        };
        let color = (r, g, b);
        rect(0, 1, 14, 11, color);
        rect(1, 0, 12, 13, color);
        rect(2, 1, 10, 8, ink);
        rect(3, 11, 8, 2, ink);
        for x in [4, 6, 8, 10] {
            rect(x, 12, 1, 1, color);
        }
        for row in 0..6 {
            let pattern = ((bits >> (row * 4)) as u8 & 15) | [0, 3, 14, 5, 7, 0][row as usize];
            for col in 0..4 {
                if pattern & (1 << col) != 0 {
                    rect(6 - col, 2 + row, 1, 1, color);
                    rect(7 + col, 2 + row, 1, 1, color);
                }
            }
        }
        for x in [5, 8] {
            rect(x, 5, 1, 1, ink);
        }
    }
    /// The console's mark, `size` high with its top at `y`, in the middle.
    pub fn logo(&mut self, y: f32, size: f32, alpha: u8) {
        let x = (self.w - size) / 2.;
        self.mark(x, y, size, alpha);
        let badge = size * 0.40;
        self.draw_mark("v8", include_bytes!("../../assets/v8-logo.png"),
            (self.w - badge) / 2., y + size * 1.10, badge, alpha);
    }
    pub fn mark(&mut self, x: f32, y: f32, size: f32, alpha: u8) {
        self.draw_mark("logo", LOGO, x, y, size, alpha);
    }
    fn draw_mark(&mut self, key: &str, png: &[u8], x: f32, y: f32, size: f32, alpha: u8) {
        let alpha = (self.opacity * f32::from(alpha)) as u8;
        if alpha == 0 { return }
        if !self.images.contains_key(key) {
            let creator: &'a TextureCreator<WindowContext> = self.creator;
            let Some((width, height, rgba)) = crate::read_png(std::io::Cursor::new(png)) else { return };
            let Ok(mut t) = creator.create_texture_static(PixelFormat::RGBA32, width, height) else { return };
            if t.update(None, &rgba, width as usize * 4).is_err() { return }
            t.set_blend_mode(BlendMode::Blend);
            self.images.insert(key.into(), t);
        }
        let to = self.fit_box((1, 1), x, y, size, size).0;
        let t = self.images.get_mut(key).unwrap();
        t.set_alpha_mod(alpha);
        let drawn = self.canvas.copy(t, None, to).is_ok();
        self.mark_drawn |= key == "logo" && drawn;
    }
    /// Only meaningful after this frame has been presented successfully.
    pub fn mark_visible(&self) -> bool {
        self.mark_drawn && !WindowFlags::from(self.canvas.window().window_flags())
            .intersects(WindowFlags::HIDDEN | WindowFlags::MINIMIZED | WindowFlags::OCCLUDED)
    }
    pub fn allocate(&mut self, desc: zeus_runtime::ipc::Surface, generation: u64, budget: u64) -> anyhow::Result<zeus_gpu::share::Grant> {
        let gpu = anyhow::Context::context(self.gpu, "sharing disabled")?;
        // SAFETY: the canvas uses this GPU. Its textures stay in this Ui
        // and are dropped before the renderer.
        let (images, grant) = unsafe {
            gpu.ring(self.canvas.raw(), desc, generation, budget)?
        };
        self.pictures.extend(images);
        Ok(grant)
    }

    pub fn present_shared(&mut self, id: zeus_runtime::ipc::Picture) -> anyhow::Result<(u32, u32)> {
        use anyhow::Context;
        let gpu = self.gpu.context("shared picture without a GPU")?;
        let next = self.pictures.iter().find(|p| p.id == id).context("unknown or stale picture")?;
        gpu.handoff(self.shown.map(|i| &self.pictures[i]), Some(next))?;
        let size = (next.width, next.height);
        // FIFO means that a new generation retires all earlier rings.
        self.pictures.retain(|p| p.id.generation >= id.generation);
        self.shown = self.pictures.iter().position(|p| p.id == id);
        self.picture = None;
        Ok(size)
    }
    /// No game's picture any more.
    pub fn forget(&mut self) {
        (self.picture, self.shown) = (None, None);
        self.pictures.clear();
        self.scaler.release();
    }
    /// Take the game's new picture.
    pub fn show(&mut self, width: u32, height: u32, rgba: &[u8]) -> anyhow::Result<()> {
        if let Some(i) = self.shown.take() {
            let last = &self.pictures[i];
            anyhow::Context::context(self.gpu, "missing presenter")?.handoff(Some(last), None)?;
            // A copy retires the preceding shared surface. Another ring
            // might already have been granted for a later frame.
            let retired = last.id.generation;
            self.pictures.retain(|p| p.id.generation > retired);
        }
        if self.picture.as_ref().is_none_or(|p| (p.1, p.2) != (width, height)) {
            let creator: &'a TextureCreator<WindowContext> = self.creator;
            let mut t = creator.create_texture_streaming(PixelFormat::RGBA32, width, height)?;
            t.set_blend_mode(BlendMode::None);
            self.picture = Some((t, width, height));
        }
        self.picture.as_mut().unwrap().0.update(None, rgba, width as usize * 4)?;
        Ok(())
    }
    /// Draw the game's picture over the whole window; where it is, for the
    /// pointer, which SDL reports in window points.
    pub fn game(&mut self, scaling: zeus_cart::Scaling, sharpness: f32) -> Option<View> {
        let shared = self.shown.and_then(|i| self.pictures.get(i));
        let (source, size) = match (shared, &self.picture) {
            (Some(p), _) => (p.texture, (p.width, p.height)),
            (None, Some(p)) => (p.0.raw(), (p.1, p.2)),
            _ => return None,
        };
        // SAFETY: both paths own the texture until after presentation.
        unsafe { self.scaler.draw(&self.canvas, self.creator, source, size, scaling, sharpness) }
    }
    // Have `c` at `px` ready to draw; false while its font is still loading.
    fn ready(&mut self, c: char, px: u16) -> bool {
        if self.glyphs.contains_key(&(c, px, self.strong)) {
            return true;
        }
        let locale = if self.japanese { "ja" } else { "zh-Hans" };
        if let Some(f) = self.loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            if f.is_none() {
                self.locales.retain(|(id, _)| *id != locale);
            }
            (self.cjk, self.loading) = (f, None);
        }
        let face = if self.strong { self.bold.as_ref().or(self.latin.as_ref()) } else { self.latin.as_ref() };
        let font = if let Some(f) = face.filter(|f| f.has_glyph(c)) {
            f
        } else if fallback().has_glyph(c) || c.is_whitespace() {
            fallback()
        } else if let Some(f) = &self.cjk {
            f
        } else if self.locales.iter().any(|(id, _)| *id == locale) {
            if self.loading.is_none() {
                let (tx, rx) = crossbeam_channel::bounded(1);
                std::thread::spawn(move || tx.send(load_font(locale)));
                self.loading = Some(rx);
            }
            return false;
        } else {
            fallback()
        };
        let (m, cover) = font.rasterize(c, f32::from(px));
        let creator: &'a TextureCreator<WindowContext> = self.creator;
        let texture = (!cover.is_empty()).then(|| creator.create_texture_static(PixelFormat::RGBA32, m.width as u32, m.height as u32).ok()).flatten().map(|mut t| {
            let rgba: Vec<u8> = cover.iter().flat_map(|&a| [255, 255, 255, a]).collect();
            let _ = t.update(None, &rgba, m.width * 4);
            t.set_blend_mode(BlendMode::Blend);
            t
        });
        self.glyphs.insert((c, px, self.strong), (texture, m));
        true
    }
    // Measure a line, and draw it if told where.
    fn run(&mut self, s: &str, size: f32, at: Option<(f32, f32, Rgb)>) -> f32 {
        let px = (size * self.u).round().clamp(4., 400.) as u16;
        let mut pen = 0f32;
        for c in s.chars() {
            if !self.ready(c, px) {
                continue;
            }
            let (texture, m) = self.glyphs.get_mut(&(c, px, self.strong)).unwrap();
            if let (Some(t), Some((x, y, color))) = (texture, at) {
                t.set_color_mod(color.0, color.1, color.2);
                t.set_alpha_mod((self.opacity * 255.) as u8);
                let left = (x * self.u + pen).round() + m.xmin as f32;
                let top = (y * self.u).round() + f32::from(px) - (m.ymin + m.height as i32) as f32;
                let _ = self.canvas.copy(t, None, FRect::new(left, top, m.width as f32, m.height as f32));
            }
            pen += m.advance_width;
        }
        pen / self.u
    }
    pub fn heading(&mut self, s: &str, x: f32, y: f32, w: f32, size: f32, color: Rgb) -> f32 {
        self.strong = true;
        let title = self.fit(s, size, w);
        let width = self.text(&title, x, y, size, color);
        self.strong = false;
        width
    }
    pub fn width(&mut self, s: &str, size: f32) -> f32 {
        self.run(s, size, None)
    }
    /// One line with its top at `y`; lines are `1.36 * size` apart.
    pub fn text(&mut self, s: &str, x: f32, y: f32, size: f32, color: Rgb) -> f32 {
        self.run(s, size, Some((x, y, color)))
    }
    pub fn centered(&mut self, s: &str, x: f32, y: f32, w: f32, size: f32, color: Rgb) {
        let width = self.width(s, size);
        self.text(s, x + (w - width) / 2., y, size, color);
    }
    /// As much of a line as fits in `w`, with an ellipsis if not all does.
    pub fn fit(&mut self, s: &str, size: f32, w: f32) -> String {
        if self.width(s, size) <= w {
            return s.to_string();
        }
        let mut room = w - self.width("…", size);
        let mut out = String::new();
        for c in s.chars() {
            room -= self.width(c.encode_utf8(&mut [0; 4]), size);
            if room < 0. { break; }
            out.push(c);
        }
        out + "…"
    }
    /// A paragraph broken at spaces, path separators and CJK characters; the `y` after it.
    pub fn wrap(&mut self, s: &str, x: f32, mut y: f32, w: f32, size: f32, color: Rgb) -> f32 {
        for paragraph in s.lines() {
            let mut line = String::new();
            let mut used = 0.;
            for word in paragraph.split_inclusive(|c: char| matches!(c, ' ' | '/' | '\\') || c >= '\u{2e80}') {
                let width = self.width(word, size);
                if !line.is_empty() && used + width > w {
                    self.text(&line, x, y, size, color);
                    y += size * 1.36;
                    used = 0.;
                    line.clear()
                }
                if width > w {
                    // Long file names and error codes have no natural breaks.
                    for c in word.chars() {
                        let glyph = self.width(c.encode_utf8(&mut [0; 4]), size);
                        if !line.is_empty() && used + glyph > w {
                            self.text(&line, x, y, size, color);
                            y += size * 1.36;
                            used = 0.;
                            line.clear()
                        }
                        used += glyph;
                        line.push(c)
                    }
                } else {
                    used += width;
                    line += word
                }
            }
            self.text(&line, x, y, size, color);
            y += size * 1.36
        }
        y
    }
}

/// What the player asked for this frame, whichever device it came from:
/// bits in the order of the web's gamepad buttons, and after them the
/// keyboard's own Enter and Backspace, for text being typed.
#[derive(Default, Clone, Copy)]
pub struct Keys(pub u32);
pub const ACCEPT: u32 = 1;
pub const BACK: u32 = 2;
pub const SEARCH: u32 = 4;
pub const MORE: u32 = 8;
pub const START: u32 = 1 << 9;
pub const ENTER: u32 = 1 << 17;
pub const ERASE: u32 = 1 << 18;
pub const WATCH: u32 = 1 << 20;
pub const REFRESH: u32 = 1 << 19;
impl Keys {
    pub fn key(&mut self, k: Keycode, repeat: bool) {
        self.0 |= match k {
            Keycode::Up => 1 << 12,
            Keycode::Down => 1 << 13,
            Keycode::Left => 1 << 14,
            Keycode::Right => 1 << 15,
            Keycode::Backspace => ERASE,
            _ if repeat => 0,
            Keycode::Return => ACCEPT | ENTER,
            Keycode::Escape => BACK,
            Keycode::PageUp => 1 << 4,
            Keycode::PageDown => 1 << 5,
            Keycode::Space => WATCH,
            Keycode::F2 => MORE,
            Keycode::F3 => SEARCH,
            Keycode::F5 => REFRESH,
            _ => 0,
        }
    }
    pub fn on(self, bits: u32) -> bool {
        self.0 & bits != 0
    }
    // One of a pair of bits against the other: -1, 0 or 1.
    fn step(self, n: u32) -> i32 {
        (self.0 >> (n + 1) & 1) as i32 - (self.0 >> n & 1) as i32
    }
    pub fn dx(self) -> i32 {
        self.step(14)
    }
    pub fn dy(self) -> i32 {
        self.step(12)
    }
    pub fn tab(self) -> i32 {
        self.step(4)
    }
}
pub fn cycle(index: usize, step: i32, len: usize) -> usize {
    (index as i32 + step).rem_euclid(len.max(1) as i32) as usize
}

/// A scrolling column of rows, one of them the controller's.
#[derive(Default)]
pub struct Nav {
    pub(super) editing_layout: bool,
    pub(super) port: usize,
    pub(super) button: usize,
    index: usize,
    count: usize,
    keys: Keys,
    scroll: f32,
    x: f32,
    pub y: f32,
    w: f32,
    top: f32,
    bottom: f32,
    reveal: bool,
    switches: HashMap<usize, (bool, Instant)>,
    focus: Option<(usize, Instant)>,
}
impl Nav {
    pub fn begin(&mut self, ui: &mut Ui, keys: Keys, x: f32, y: f32, w: f32, bottom: f32) {
        // Rows may have gone since the last frame.
        self.index = cycle(self.index.min(self.count.saturating_sub(1)), keys.dy(), self.count);
        self.count = 0;
        self.reveal = keys.dy() != 0 || self.bottom != bottom || self.w != w || self.top != y;
        self.keys = keys;
        if ui.wheel.0 >= x && ui.wheel.0 < x + w {
            self.scroll -= ui.wheel.2 * 48.
        }
        (self.x, self.w, self.top, self.bottom, self.y) = (x, w, y, bottom, y - self.scroll);
        ui.clip(Some((x, y, w, bottom - y)));
    }
    pub fn end(&mut self, ui: &mut Ui) {
        ui.clip(None);
        let (view, all) = (self.bottom - self.top, self.y + self.scroll - self.top);
        self.scroll = self.scroll.clamp(0., (all - view).max(0.));
        if all > view {
            ui.fill(self.x + self.w + 5., self.top + self.scroll / all * view, 3., view / all * view, ui.dim())
        }
    }
    pub fn label(&mut self, ui: &mut Ui, text: &str, size: f32, color: Rgb) {
        self.y = ui.wrap(text, self.x, self.y, self.w, size, color) + 7.
    }
    pub fn section(&mut self, ui: &mut Ui, label: &str) {
        self.y += 9.;
        let w = ui.heading(label, self.x + 4., self.y, self.w - 8., 16., CYAN);
        let room = self.w - w - 26.;
        if room > 0. {
            ui.shade(self.x + w + 18., self.y + 13., room, 1., ui.dim(), 63);
        }
        self.y += 32.;
    }
    // A row, with a value to step through if it has one: -1, 0 or 1.
    fn row(&mut self, ui: &mut Ui, label: &str, value: Option<&str>) -> i32 {
        let (i, x, y, w, h) = (self.count, self.x, self.y, self.w, 40.);
        self.count += 1;
        self.y += h + 7.;
        let active = i == self.index;
        if active && self.reveal {
            self.scroll += (y + h - self.bottom).max(0.) - (self.top - y).max(0.)
        }
        let ink = if active { INK } else { WHITE };
        let t = if active {
            if self.focus.is_none_or(|(n, _)| i != n) {
                self.focus = Some((i, Instant::now()));
            }
            if ui.reduced { 1. } else { (self.focus.unwrap().1.elapsed().as_secs_f32() / 0.15).min(1.) }
        } else {
            0.
        };
        ui.plate(x, y, w, h, active);
        let inset = 16. + 5. * t * (2. - t);
        let room = if let Some(v) = value {
            let text = ui.fit(v, 17., w * 0.49);
            let width = ui.width(&text, 17.);
            ui.icon(Icon::Back, x + w - width - 65., y + 12., 16., ink);
            ui.text(&text, x + w - width - 41., y + 8.5, 17., ink);
            ui.icon(Icon::Right, x + w - 31., y + 12., 16., ink);
            width + 84.
        } else {
            74.
        };
        let label = ui.fit(label, 17., w - inset - room);
        ui.text(&label, x + inset, y + 8.5, 17., ink);
        if ui.hit(x, y, w, h) {
            self.index = i;
            return if value.is_some() && ui.click.unwrap().0 < x + w - room / 2. { -1 } else { 1 };
        }
        if !active {
            0
        } else if self.keys.on(ACCEPT) {
            1
        } else {
            self.keys.dx()
        }
    }
    pub fn press(&mut self, ui: &mut Ui, label: &str) -> bool {
        self.row(ui, label, None) > 0 && self.keys.dx() == 0
    }
    pub fn choice(&mut self, ui: &mut Ui, label: &str, values: &[impl AsRef<str>], index: &mut usize) {
        let step = self.row(ui, label, Some(values[*index].as_ref()));
        *index = cycle(*index, step, values.len());
    }
    pub fn number(&mut self, ui: &mut Ui, label: &str, value: u32, max: u32, unit: u32) -> u32 {
        let step = self.row(ui, label, Some(&value.to_string()));
        value.saturating_add_signed(step * unit as i32).min(max)
    }
    pub fn toggle(&mut self, ui: &mut Ui, label: &str, on: &mut bool) {
        let (y, active) = (self.y, self.count == self.index);
        if self.row(ui, label, None) != 0 {
            *on = !*on
        }
        let x = self.x + self.w - 62.;
        let now = Instant::now();
        let state = self.switches.entry(self.count - 1).or_insert((*on, now - Duration::from_secs(1)));
        if state.0 != *on {
            *state = (*on, now);
        }
        let f = if ui.reduced { 1. } else { (now.duration_since(state.1).as_secs_f32() / 0.15).min(1.) };
        let slide = if *on { f } else { 1. - f };
        let color = if active {
            INK
        } else if *on {
            CYAN
        } else {
            (91, 108, 137)
        };
        ui.round(x, y + 8., 46., 24., 12., color, 255);
        ui.round(x + 3. + 22. * slide, y + 11., 18., 18., 9., if !active && *on { INK } else { WHITE }, 255);
    }
    /// Sound and picture: in the settings and in a paused game.
    pub fn av(&mut self, ui: &mut Ui, t: &T, c: &mut Console) {
        self.section(ui, &t["audioSection"]);
        c.volume = self.number(ui, &t["volume"], c.volume.into(), 100, 5) as u8;
        self.toggle(ui, &t["mute"], &mut c.mute);
        self.toggle(ui, &t["mono"], &mut c.mono);
        self.toggle(ui, &t["vibration"], &mut c.vibration);
        self.section(ui, &t["displaySection"]);
        self.choice(ui, &t["window"], &[&t["windowed"], &t["borderless"], &t["fullscreen"], &t["fullscreenWindowed"]], &mut c.mode);
        let rates = [0, 30, 60, 120];
        let mut rate = rates.iter().position(|n| *n == c.fps).unwrap_or(2);
        self.choice(ui, "FPS", &[t["displayRefresh"].as_str(), "30", "60", "120"], &mut rate);
        c.fps = rates[rate];
        self.toggle(ui, &t["stats"], &mut c.stats);
        let aspects = crate::library::ASPECTS.map(|(w, h)| match w {
            0 => t["aspectAuto"].clone(),
            1..=32 => format!("{w}:{h}"),
            _ => format!("{w} \u{d7} {h}"),
        });
        self.choice(ui, &t["aspect"], &aspects, &mut c.aspect);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrap_focus() {
        assert_eq!(cycle(0, -1, 4), 3);
        assert_eq!(cycle(3, 1, 4), 0);
        assert_eq!(cycle(0, 1, 0), 0)
    }
    #[test]
    fn fonts() {
        let latin = fallback();
        assert!("Żółć Русский ‹›×·•…—".chars().all(|c| c == ' ' || latin.has_glyph(c)));
        let (m, cover) = latin.rasterize('g', 17.);
        assert!(m.ymin < 0 && cover.len() == m.width * m.height && cover.iter().any(|&a| a > 128));
    }
    #[test]
    fn keys() {
        let mut k = Keys(1 << 13 | 1 << 5);
        k.key(Keycode::Return, false);
        k.key(Keycode::Escape, true);
        assert!(k.on(ACCEPT | ENTER) && k.dy() == 1 && k.dx() == 0 && k.tab() == 1 && !k.on(BACK));
    }
}
