//! Small, reusable SDL textures. The landscape is drawn once on a 640×360
//! pixel grid. Keep its cost independent of the size of the window.
use super::*;

#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Eye,
    Star,
    Lock,
    Search,
    User,
    Power,
    Back,
    Right,
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let f = |x, y| (x as f32 + (y as f32 - x as f32) * t.clamp(0., 1.)) as u8;
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

// A mountain lake, in the last light of a striped arcade sun.
fn landscape() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(640 * 360 * 4);
    let mut seed = 93817u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    let mut peaks = [[0.; 640]; 3];
    for (layer, ridge) in peaks.iter_mut().enumerate() {
        for step in [64, 32, 16, 8, 4, 2, 1] {
            let mut a = noise() - 0.5;
            for block in ridge.chunks_mut(step) {
                let b = noise() - 0.5;
                for (i, h) in block.iter_mut().enumerate() {
                    *h += (a * step as f32 + (b - a) * i as f32) * 0.63;
                }
                a = b;
            }
        }
        for (i, h) in ridge.iter_mut().enumerate() {
            let x = (i as f32 - 468.).abs();
            *h = 180. + 24. * layer as f32 + *h - (0.42 * x).min(74.);
        }
    }
    for j in 0..360 {
        let y = j as f32;
        let offset = noise() * 13.;
        for i in 0..640 {
            let x = i as f32;
            let dx = x - 461.;
            let dy = y - 128.;
            let r = dx.hypot(dy);
            let mut c = mix((7, 11, 30), (38, 44, 121), (y / 150.).powi(2));
            c = mix(c, (132, 83, 234), (y - 88.) / 110.);
            c = mix(c, (255, 107, 164), (1. - r / 175.).max(0.).powi(2));
            if noise() > 0.997 && j < 147 {
                c = mix(c, (203, 245, 255), noise());
            }
            if r < 57. && (dy < 1. || j % 7 > ((dy / 16.) as usize)) {
                c = mix((255, 231, 151), (255, 72, 153), (dy + 57.) / 97.);
            }
            for (layer, ridge) in peaks.iter().enumerate() {
                let h = ridge[i].floor();
                if y >= h {
                    let base = [(74, 60, 165), (32, 36, 103), (12, 20, 57)][layer];
                    let lit = ridge[(i + 2).min(639)] - h;
                    c = mix(base, (168, 133, 255), if y < h + 2. && lit * dx < 0. { 0.30 } else { 0. });
                    c = mix(c, (114, 89, 216), (y - h) / 145.);
                }
            }
            if j >= 196 {
                let wave = ((x + offset) / (2. + (y - 196.) * 0.08)).floor();
                let f = (wave * 31. + y * 71.).sin() * 0.5 + 0.5;
                c = mix((78, 71, 188), (9, 15, 48), (y - 196.) / 53. + f * 0.35);
                let shine = 1. - (dx + offset - 6.).abs() / (30. + 56. * f);
                c = mix(c, (255, 127, 187), shine * f * (1. - (y - 196.) / 65.).max(0.));
            }
            if y > peaks[2][i] + 5. + (105. - dx.abs()).max(0.) * 0.73 {
                c = (10, 16, 45);
            }
            c = mix(c, INK, ((y - 192.) / 114.).clamp(0., 1.));
            c = mix(c, INK, (1. - (x - 100.) / 335.).clamp(0., 1.) * 0.88);
            rgba.extend([c.0, c.1, c.2, 255]);
        }
    }
    rgba
}

fn mask(n: usize, mut coverage: impl FnMut(f32, f32) -> f32) -> Vec<u8> {
    let mut out = Vec::with_capacity(n * n * 4);
    for j in 0..n {
        for i in 0..n {
            let at = |v| (v as f32 + 0.5) * 2. / n as f32 - 1.;
            out.extend([255, 255, 255, (coverage(at(i), at(j)).clamp(0., 1.) * 255.) as u8]);
        }
    }
    out
}

impl<'a> Ui<'a> {
    fn paint(&mut self, name: &'static str, w: u32, h: u32, build: impl FnOnce() -> Vec<u8>) -> bool {
        if self.art.contains_key(name) {
            return true;
        }
        let creator: &'a TextureCreator<WindowContext> = self.creator;
        let Ok(mut texture) = creator.create_texture_static(PixelFormat::RGBA32, w, h) else {
            return false;
        };
        if texture.update(None, &build(), w as usize * 4).is_err() {
            return false;
        }
        texture.set_blend_mode(BlendMode::Blend);
        if name == "lake" {
            texture.set_scale_mode(sdl3::render::ScaleMode::Nearest);
        }
        self.art.insert(name, texture);
        true
    }

    fn stamp(&mut self, name: &str, [x, y, w, h]: [f32; 4], c: Rgb, alpha: u8) {
        let Some(t) = self.art.get_mut(name) else { return };
        t.set_alpha_mod((self.opacity * alpha as f32) as u8);
        t.set_color_mod(c.0, c.1, c.2);
        let u = self.u;
        let _ = self.canvas.copy(t, None, FRect::new(x * u, y * u, w * u, h * u));
    }

    pub fn toast(&mut self, message: &str) {
        let message = self.fit(message, 15., self.w - 108.);
        let w = self.width(&message, 15.) + 38.;
        self.round((self.w - w) / 2., self.h - 56., w, 38., 19., INK, 244);
        self.centered(&message, 0., self.h - 47., self.w, 15., WHITE);
    }

    pub fn backdrop(&mut self, quiet: bool) {
        if self.contrast {
            self.shade(0., 0., self.w, self.h, (0, 0, 0), if self.live && !quiet { 195 } else { 255 });
            return;
        }
        if self.live && !quiet {
            // Preserve the centre of a game's picture.
            for (name, vertical) in [("edges", true), ("left", false)] {
                self.paint(name, 128, 128, || {
                    mask(128, |x, y| {
                        if vertical {
                            0.94 * ((y.abs() - 0.18) / 0.82).max(0.).powf(0.65)
                        } else {
                            0.80 * (0.35 - x).clamp(0., 1.)
                        }
                    })
                });
                self.stamp(name, [0., 0., self.w, self.h], INK, 255);
            }
        } else {
            self.paint("lake", 640, 360, landscape);
            let w = self.h * 16. / 9.;
            let x = self.w - w;
            self.stamp("lake", [x, 0., w, self.h], WHITE, 255);
            if x > 0. {
                self.fill(0., 0., x, self.h, INK);
            }
            if quiet {
                self.shade(0., 0., self.w, self.h, INK, 218);
            }
        }
    }

    pub fn panel_box(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.round(
            x - 1.,
            y - 1.,
            w + 2.,
            h + 2.,
            20.,
            if self.contrast { WHITE } else { (56, 77, 111) },
            255,
        );
        self.round(x, y, w, h, 19., if self.contrast { (0, 0, 0) } else { (12, 19, 37) }, 255);
    }

    pub fn glow(&mut self, x: f32, y: f32, w: f32, h: f32, c: Rgb, alpha: u8) {
        if self.contrast {
            return;
        }
        self.paint("glow", 96, 96, || mask(96, |x, y| (1. - x.hypot(y)).max(0.).powi(2)));
        self.stamp("glow", [x - w * 0.5, y - h * 0.5, w, h], c, alpha);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn round(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, alpha: u8) {
        let u = self.u;
        let radius = (r.min(w * 0.5).min(h * 0.5) * u).floor();
        if radius < 1. || self.contrast || !self.paint("round", 65, 65, || mask(65, |x, y| 32.7 - 32.5 * x.hypot(y))) {
            return self.shade(x, y, w, h, c, alpha);
        }
        let texture = self.art.get_mut("round").unwrap();
        texture.set_color_mod(c.0, c.1, c.2);
        texture.set_alpha_mod((self.opacity * alpha as f32) as u8);
        let dst = sdl3_sys::rect::SDL_FRect {
            x: (x * u).round(),
            y: (y * u).round(),
            w: (w * u).round(),
            h: (h * u).round(),
        };
        // SAFETY: the cached mask belongs to this renderer and outlives the call.
        unsafe {
            sdl3_sys::render::SDL_RenderTexture9Grid(
                self.canvas.raw(),
                texture.raw(),
                std::ptr::null(),
                32.,
                32.,
                32.,
                32.,
                radius / 32.,
                &dst,
            );
        }
    }

    pub fn icon(&mut self, icon: Icon, x: f32, y: f32, size: f32, color: Rgb) {
        use Icon::*;
        let name = match icon {
            Play => "play",
            Eye => "eye",
            Star => "star",
            Lock => "lock",
            Search => "find",
            User => "user",
            Power => "power",
            Back => "back",
            Right => "right",
        };
        self.paint(name, 64, 64, || {
            mask(64, |x, y| {
                let d = x.hypot(y);
                let v = match icon {
                    Play => x > -0.56 && x + 1.62 * y.abs() < 0.91,
                    Eye => ((y.abs() + 0.38).hypot(x * 0.92) - 0.9).abs() < 0.085 || d < 0.25,
                    Star => d < 0.62 + 0.23 * (5. * x.atan2(-y)).cos(),
                    Lock => (y > -0.12 && y < 0.78 && x.abs() < 0.64) || (y < -0.1 && (x.hypot(y + 0.29) - 0.40).abs() < 0.105),
                    Search => ((x + 0.19).hypot(y + 0.19) - 0.55).abs() < 0.1 || ((x - y).abs() < 0.15 && x > 0.2 && x < 0.83),
                    User => x.hypot(y + 0.39) < 0.35 || (x.hypot(y - 0.92) < 0.74 && y < 0.67),
                    Power => {
                        ((d - 0.71).abs() < 0.095 && (y > 0. || x.abs() > 0.33)) || (x.abs() < 0.10 && y < 0.03 && y > -0.86)
                    }
                    Back => (x + 0.45 - y.abs()).abs() < 0.14 && y.abs() < 0.75,
                    Right => (x - 0.45 + y.abs()).abs() < 0.14 && y.abs() < 0.75,
                };
                f32::from(v)
            })
        });
        self.stamp(name, [x, y, size, size], color, 255);
    }
}
