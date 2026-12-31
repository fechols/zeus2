//! Fit the game's last complete picture, independently of the console UI.
//! Shared images and copy uploads use the same SDL renderer and shaders.
use crate::input::View;
use sdl3::{
    pixels::PixelFormat,
    render::{BlendMode, Canvas, ScaleMode, Texture, TextureCreator},
    video::{Window, WindowContext},
};
use sdl3_sys::{
    rect::SDL_FRect,
    render::{SDL_RenderTexture, SDL_Renderer, SDL_SetTextureScaleMode, SDL_Texture},
};
use std::{
    ptr,
    time::{Duration, Instant},
};
use zeus_cart::{Manifest, Scaling};

type Size = (u32, u32);

/// Keep drawing the old picture during a window drag. Only a stable new
/// internal width warrants reallocating the game's surface and depth buffer.
pub struct Resize {
    pub width: u32,
    height: u32,
    pending: Option<(u32, Instant)>,
}

impl Resize {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pending: None,
        }
    }

    pub fn observe(&mut self, game: &Manifest, output: Size, now: Instant) {
        if output.0 == 0 || output.1 == 0 {
            self.pending = None;
            return;
        }
        let width = game.picture_size(self.height, output).0;
        match self.pending {
            _ if width == self.width => self.pending = None,
            Some((w, since)) if w == width => {
                if now.duration_since(since) >= Duration::from_millis(150) {
                    self.width = w;
                    self.pending = None;
                }
            }
            _ => self.pending = Some((width, now)),
        }
    }
}

fn placement((w, h): Size, (ow, oh): Size, mode: Scaling) -> (SDL_FRect, f32) {
    let fit = (ow as f64 / w as f64).min(oh as f64 / h as f64);
    let scale = if mode == Scaling::Integer && fit >= 1.0 {
        fit.floor()
    } else {
        fit
    };
    // Align the destination to physical pixels, including odd-sized bars.
    let width = (scale * w as f64).round().max(1.0) as u32;
    let height = (scale * h as f64).round().max(1.0) as u32;
    (
        SDL_FRect {
            x: ((ow - width) / 2) as f32,
            y: ((oh - height) / 2) as f32,
            w: width as f32,
            h: height as f32,
        },
        scale as f32,
    )
}

/// Fit inside a virtual monitor first, including when a game caps the
/// picture at a narrower aspect. Keep all positions in real output pixels.
fn viewport(input: Size, output: Size, simulated: Option<Size>, mode: Scaling) -> (SDL_FRect, f32) {
    let Some(shape) = simulated else {
        return placement(input, output, mode);
    };
    let (screen, _) = placement(shape, output, Scaling::Bilinear);
    let (mut rect, scale) = placement(input, (screen.w as u32, screen.h as u32), mode);
    rect.x += screen.x;
    rect.y += screen.y;
    (rect, scale)
}

unsafe extern "C" {
    fn Zeus_SDLFilter(
        renderer: *mut SDL_Renderer,
        input: *mut SDL_Texture,
        target: *mut SDL_Texture,
        pass: i32,
        code: *const u32,
        size: usize,
        sharpness: f32,
        width: i32,
        height: i32,
    ) -> bool;
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pass {
    Bicubic,
    Easu,
    Rcas,
}

impl Pass {
    fn code(self) -> &'static [u8] {
        // Vulkan requires the code pointer to be word-aligned.
        #[repr(align(4))]
        struct Words<const N: usize>([u8; N]);
        macro_rules! shader {
            ($file:literal) => {{
                static DATA: Words<{ include_bytes!($file).len() }> = Words(*include_bytes!($file));
                &DATA.0
            }};
        }
        match self {
            Pass::Bicubic => shader!("shaders/bicubic.spv"),
            Pass::Easu => shader!("shaders/easu.spv"),
            Pass::Rcas => shader!("shaders/rcas.spv"),
        }
    }
}

/// EASU always reconstructs directly at the fitted output resolution.
/// Sharpening, when enabled, reads that full-size image one-to-one.
fn passes(mode: Scaling, input: Size, output: Size, sharpness: f32) -> &'static [Pass] {
    use Pass::*;
    if output.0 <= input.0 && output.1 <= input.1 {
        return &[];
    }
    match mode {
        Scaling::Bicubic => &[Bicubic],
        Scaling::Fsr1 if sharpness > 0. => &[Easu, Rcas],
        Scaling::Fsr1 => &[Easu],
        _ => &[],
    }
}

#[derive(Default)]
pub struct Scaler<'a> {
    scratch: Option<Texture<'a>>,
    size: Size,
    pub simulated: Option<Size>,
    /// Last successfully drawn destination in physical output pixels.
    pub last_viewport: Option<[u32; 4]>,
    pub effective: Scaling,
    pub fallbacks: u64,
}

impl<'a> Scaler<'a> {
    pub fn release(&mut self) {
        self.scratch = None;
    }

    fn reserve(
        &mut self,
        creator: &'a TextureCreator<WindowContext>,
        size: Size,
        needed: bool,
    ) -> bool {
        if !needed || self.size != size {
            self.scratch = None;
        }
        if needed && self.scratch.is_none() {
            // The size comes from the drawable. This is a private output
            // texture, independent of the shared input's cartridge budget.
            let Ok(mut target) = creator.create_texture_target(PixelFormat::RGBA32, size.0, size.1)
            else {
                return false;
            };
            target.set_blend_mode(BlendMode::None);
            target.set_scale_mode(ScaleMode::Linear);
            self.scratch = Some(target);
            self.size = size;
        }
        true
    }

    /// SAFETY: source is a live texture belonging to this canvas. The game
    /// and scratch textures are each queued at most once per presentation.
    pub unsafe fn draw(
        &mut self,
        canvas: &Canvas<Window>,
        creator: &'a TextureCreator<WindowContext>,
        source: *mut SDL_Texture,
        input: Size,
        mode: Scaling,
        sharpness: f32,
    ) -> Option<View> {
        let output = canvas.output_size().ok()?;
        if output.0 == 0 || output.1 == 0 {
            return None;
        }
        let (to, _) = viewport(input, output, self.simulated, mode);
        let size = (to.w as u32, to.h as u32);
        let chain = passes(mode, input, size, sharpness);
        let renderer = canvas.raw();
        let nearest = matches!(mode, Scaling::Integer | Scaling::Point);
        self.effective = if chain.is_empty() && !nearest {
            Scaling::Bilinear
        } else {
            mode
        };
        // SAFETY: the creator and input are tied to this renderer by Ui.
        // Preflight back to front so failure never queues half a chain.
        unsafe {
            let filter = if nearest {
                ScaleMode::Nearest
            } else {
                ScaleMode::Linear
            };
            SDL_SetTextureScaleMode(source, filter.into());
            let ready = self.reserve(creator, size, chain.len() == 2) && {
                let middle = self.scratch.as_ref().map_or(ptr::null_mut(), Texture::raw);
                let textures = [source, middle, ptr::null_mut()];
                chain.iter().enumerate().rev().all(|(i, &pass)| {
                    let bytes = pass.code();
                    Zeus_SDLFilter(
                        renderer,
                        textures[i],
                        textures[i + 1],
                        pass as i32,
                        bytes.as_ptr().cast(),
                        bytes.len(),
                        sharpness,
                        size.0 as i32,
                        size.1 as i32,
                    )
                })
            };
            let mut last = source;
            if chain.is_empty() || !ready {
                Zeus_SDLFilter(
                    renderer,
                    source,
                    ptr::null_mut(),
                    -1,
                    ptr::null(),
                    0,
                    0.,
                    0,
                    0,
                );
                if !ready {
                    self.fallbacks += 1;
                    self.effective = Scaling::Bilinear;
                    if self.fallbacks == 1 {
                        eprintln!(
                            "Zeus scaling unavailable, using bilinear ({})",
                            sdl3::get_error()
                        );
                    }
                }
            } else {
                let rect = SDL_FRect {
                    x: 0.,
                    y: 0.,
                    w: size.0 as f32,
                    h: size.1 as f32,
                };
                if let Some(texture) = &self.scratch {
                    if !SDL_RenderTexture(renderer, last, ptr::null(), &rect) {
                        return None;
                    }
                    last = texture.raw();
                }
            }
            if !SDL_RenderTexture(renderer, last, ptr::null(), &to) {
                return None;
            }
        }
        self.last_viewport = Some([to.x as u32, to.y as u32, size.0, size.1]);
        let density = canvas.window().pixel_density().max(0.01);
        Some(input_view(to, input, output, density))
    }
}

fn input_view(to: SDL_FRect, input: Size, output: Size, density: f32) -> View {
    View {
        x: to.x / density,
        y: to.y / density,
        // Invert the actual pixel-aligned rectangle on each axis.
        scale_x: to.w / input.0 as f32 / density,
        scale_y: to.h / input.1 as f32 / density,
        window_width: output.0 as f32 / density,
        window_height: output.1 as f32 / density,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_whole_pixels_or_fit_when_shrinking() {
        let input = (640, 360);
        let (to, scale) = placement(input, (1601, 901), Scaling::Integer);
        assert_eq!(
            (to.x, to.y, to.w, to.h, scale),
            (160., 90., 1280., 720., 2.)
        );
        let (to, scale) = placement(input, (1600, 900), Scaling::Point);
        assert_eq!((to.x, to.y, scale), (0., 0., 2.5));
        let (to, scale) = placement(input, (320, 240), Scaling::Integer);
        assert_eq!((to.x, to.y, scale), (0., 30., 0.5));
        let (to, _) = placement(input, (3440, 1440), Scaling::Bilinear);
        assert_eq!((to.x, to.w), (440., 2560.));
    }

    #[test]
    fn fit_fixed_pictures_and_map_input_across_both_axes() {
        for (input, output, expected) in [
            ((1280, 720), (3440, 1440), (440., 0., 2560., 1440.)),
            ((2560, 720), (1920, 1080), (0., 270., 1920., 540.)),
            ((1720, 720), (3440, 1440), (0., 0., 3440., 1440.)),
            ((1280, 720), (1920, 1200), (0., 60., 1920., 1080.)),
        ] {
            let to = viewport(input, output, None, Scaling::Bilinear).0;
            assert_eq!((to.x, to.y, to.w, to.h), expected);
            for density in [1., 2.] {
                let view = input_view(to, input, output, density);
                assert_eq!(view.picture_position((to.x / density, to.y / density)), (0., 0.));
                assert_eq!(
                    view.picture_position((view.window_width / 2., view.window_height / 2.)),
                    (input.0 as f32 / 2., input.1 as f32 / 2.)
                );
            }
        }
    }

    #[test]
    fn simulate_wider_and_narrower_monitors() {
        let wide = viewport((1280, 360), (1920, 1080), Some((32, 9)), Scaling::Point).0;
        assert_eq!((wide.x, wide.y, wide.w, wide.h), (0., 270., 1920., 540.));
        let narrow = viewport((640, 360), (3440, 1440), Some((16, 9)), Scaling::Point).0;
        assert_eq!(
            (narrow.x, narrow.y, narrow.w, narrow.h),
            (440., 0., 2560., 1440.)
        );
        let capped = viewport((640, 360), (1920, 1080), Some((32, 9)), Scaling::Integer).0;
        assert_eq!(
            (capped.x, capped.y, capped.w, capped.h),
            (640., 360., 640., 360.)
        );
    }

    #[test]
    fn filter_order_and_bypass() {
        use Pass::*;
        let fsr = |k: u32, gain| passes(Scaling::Fsr1, (640, 360), (640 * k, 360 * k), gain);
        assert!(fsr(1, 1.).is_empty());
        assert!(passes(Scaling::Bicubic, (640, 360), (320, 180), 1.).is_empty());
        for k in [2, 3, 6] {
            assert_eq!(fsr(k, 0.), &[Easu]);
            assert_eq!(fsr(k, 0.5), &[Easu, Rcas]);
        }
    }

    #[test]
    fn resize_only_after_a_stable_width() {
        let game = serde_json::from_str(r#"{"version":3,"id":"wide","title":"Wide","entry":"game.wasm","age":0,"maxAspectRatio":"32:9"}"#).unwrap();
        let mut r = Resize::new(1280, 720);
        let at = Instant::now();
        for (ms, output, width) in [
            (0, (3440, 1440), 1280),
            (140, (5120, 1440), 1280),
            (200, (5120, 1440), 1280),
            (290, (2560, 720), 2560),
            (500, (0, 0), 2560),
        ] {
            r.observe(&game, output, at + Duration::from_millis(ms));
            assert_eq!(r.width, width);
        }
    }
}
