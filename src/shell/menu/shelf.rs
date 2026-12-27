//! The carousel is laid out once per frame. Only an actual pointer movement
//! can choose a passing tile, never movement of the shelf underneath it.
use super::*;

#[derive(Clone, Copy)]
struct Rail {
    width: f32,
    mid: f32,
    height: f32,
    pitch: f32,
}
impl Rail {
    fn new(w: f32, h: f32, top: f32) -> Self {
        let height = (h * 0.22).min((h - top - 194.).max(52.)).min(202.);
        let mid = h - if h < 510. { 64. } else { 85. } - height * 0.5;
        Self {
            width: w,
            mid,
            height,
            pitch: height * 1.22 + 19.,
        }
    }
    fn tile(self, offset: f32) -> (f32, f32, f32, f32) {
        let emphasis = 1. - offset.abs().min(1.);
        let h = self.height * (0.8 + 0.2 * emphasis);
        let w = h * 1.42;
        let x = self.width * 0.5 + offset * self.pitch + offset.clamp(-1., 1.) * self.height * 0.14;
        (x - w * 0.5, self.mid - h * 0.5, w, h)
    }
}

pub(super) fn tile(ui: &mut Ui, game: &Item, p: &crate::library::Profile, rect: (f32, f32, f32, f32), selected: bool) {
    let (x, y, w, h) = rect;
    let r = h * 0.09;
    let line = (2.5 / ui.u).max(2.);
    if selected {
        ui.glow(x + w * 0.5, y + h * 0.5, w * 2.1, h * 2.35, CYAN, 155);
        ui.round(
            x - line - 3.,
            y - line - 3.,
            w + 6. + line * 2.,
            h + 6. + line * 2.,
            r + 5.,
            CYAN,
            255,
        );
        ui.round(x - 3., y - 3., w + 6., h + 6., r + 3., INK, 255);
    }
    let edge = if ui.contrast {
        WHITE
    } else if selected {
        (114, 149, 184)
    } else {
        (74, 88, 119)
    };
    ui.round(x, y, w, h, r, edge, 255);
    ui.round(
        x + 1.,
        y + 1.,
        w - 2.,
        h - 2.,
        r - 1.,
        if ui.contrast { (0, 0, 0) } else { (25, 34, 57) },
        255,
    );
    let (u, v, a, b) = (x + 0.06 * w, y + 0.074 * h, w * 0.88, h * 0.76);
    ui.round(u - 2., v - 2., a + 4., b + 4., 4., INK, 255);
    match &game.cover {
        Some(cover) if game.meta.age <= p.age => ui.image(&game.digest, cover, u, v, a, b),
        _ => ui.cartridge(&game.meta.id, u, v, a, b),
    }
    // Recessed connector and the ribs to either side.
    ui.round(x + w * 0.28, y + h * 0.88, w * 0.44, h * 0.095, 3., INK, 255);
    for i in 0..12 {
        ui.fill(
            x + w * (0.305 + 0.034 * i as f32),
            y + h * 0.91,
            w * 0.017,
            h * 0.055,
            if selected { (246, 191, 94) } else { (137, 118, 99) },
        );
    }
    for i in 0..4 {
        for dx in [0.085 + 0.032 * i as f32, 0.905 - 0.032 * i as f32] {
            ui.fill(x + w * dx, y + h * 0.893, w * 0.011, h * 0.063, edge);
        }
    }
    let icon = if !p.can_play(&game.meta) {
        Some(Icon::Lock)
    } else if p.favorites.contains(&game.meta.id) {
        Some(Icon::Star)
    } else {
        None
    };
    if let Some(i) = icon {
        ui.round(u + a - 28., v + 3., 25., 25., 12., INK, 235);
        ui.icon(i, u + a - 25., v + 6., 19., AMBER);
    }
}

pub(super) fn hints(ui: &mut Ui, labels: &[(&str, &str)]) -> Option<usize> {
    let room = ui.w - 92.;
    let total = labels
        .iter()
        .map(|(key, label)| ui.width(key, 14.) + ui.width(label, 15.) + 52.)
        .sum::<f32>();
    let s = (room / total).min(1.);
    let mut x = 36.;
    let y = ui.h - 39.;
    let mut pressed = None;
    for (i, (key, label)) in labels.iter().enumerate() {
        let start = x;
        let w = ui.width(key, 14. * s) + 17. * s;
        ui.round(x, y, w, 26., 6., if ui.contrast { WHITE } else { (46, 60, 89) }, 255);
        ui.centered(key, x, y + 12. - 9. * s, w, 14. * s, if ui.contrast { INK } else { WHITE });
        x += w + 9. * s;
        x += ui.text(label, x, y + 12. - 10. * s, 15. * s, ui.dim());
        if ui.hit(start - 5., y - 7., x - start + 10., 40.) {
            pressed = Some(i);
        }
        x += 26. * s;
    }
    pressed
}

impl Menu {
    pub(super) fn rail(&mut self, ui: &mut Ui, s: &Settings, list: &[(usize, &Item)], k: Keys, top: f32) -> bool {
        let p = s.player();
        let n = list.len();
        let rail = Rail::new(ui.w, ui.h, top);
        let now = Instant::now();
        let offset = self.last_move.map_or(0., |at| {
            self.shift * (1. - now.duration_since(at).as_secs_f32() / 0.18).clamp(0., 1.).powi(3)
        });
        let near = ((rail.width / rail.pitch * 0.5).ceil() as i32 + 2).min(n as i32);
        let mut step = k.dx();
        if ui.swipe != 0. {
            self.scroll -= ui.swipe / (rail.pitch * 0.56);
        } else if ui.wheel.2 != 0. {
            self.scroll -= ui.wheel.2;
        }
        if self.scroll.abs() >= 1. {
            step = (self.scroll as i32).clamp(-near, near);
            self.scroll = self.scroll.fract();
        }
        let mut tapped = false;
        // Each item appears once, even in a two-game library. Wrap both
        // directions on longer shelves, and virtualize the invisible tiles.
        let left = near.min((n as i32 - 1) / 2);
        let right = near.min(n as i32 - 1 - left);
        let start = if n <= 2 { -(self.index as i32) } else { -left };
        let end = if n <= 2 { n as i32 - 1 - self.index as i32 } else { right };
        for d in start..=end {
            let (x, y, w, h) = rail.tile(d as f32 + offset);
            let inside = |(px, py)| px >= x && px < x + w && py >= y && py < y + h + 22.;
            let clicked = ui.click.is_some_and(inside);
            if clicked || ui.hover.is_some_and(inside) {
                tapped = clicked && d == 0 && self.engaged;
                step = d;
                self.engaged = true;
            }
        }
        if step != 0 {
            self.engaged = true;
            let previous = self.index;
            self.index = cycle(self.index, step, n);
            if n == 2 {
                step = self.index as i32 - previous as i32;
            }
            self.shift = if ui.reduced || n == 1 {
                0.
            } else {
                (offset + step as f32).clamp(-near as f32, near as f32)
            };
            self.last_move = Some(now);
        }
        let position = if step != 0 { self.shift } else { offset };
        let label_size = if ui.h < 510. { 12. } else { 15. };
        let bottom = rail.mid + rail.height * 0.5;
        let (a, b) = if n <= 2 {
            (-(self.index as i32), n as i32 - 1 - self.index as i32)
        } else {
            (-left, right)
        };
        for d in a..=b {
            let g = list[cycle(self.index, d, n)].1;
            let rect = rail.tile(d as f32 + position);
            let (x, _, w, _) = rect;
            if x + w < -8. || x > ui.w + 8. {
                continue;
            }
            tile(ui, g, p, rect, d == 0);
            let label = ui.fit(g.meta.localized(&s.locale).0, label_size, w);
            ui.centered(&label, x, bottom + 10., w, label_size, if d == 0 { WHITE } else { ui.dim() });
        }
        tapped
    }

    pub(super) fn feature(
        &mut self,
        ui: &mut Ui,
        s: &Settings,
        t: &T,
        list: &[(usize, &Item)],
        top: f32,
        [play, watch]: [&str; 2],
    ) -> Keys {
        let rail = Rail::new(ui.w, ui.h, top);
        let end = rail.mid - rail.height * 0.5 - 14.;
        let space = (end - top).max(88.);
        let compact = space < 185.;
        let x = if compact { 36. } else { 56. };
        let mut y = top + (space - if compact { 104. } else { 224. }).max(0.) * 0.45;
        let player = s.player();
        let game = list[self.index].1;
        let title = game.meta.localized(&s.locale).0;
        let mut result = Keys::default();
        if !compact {
            ui.round(x, y + 6., 6., 6., 3., CYAN, 255);
            let count = format!("{:02}   /   {:02}", self.index + 1, list.len());
            let w = ui.text(&count, x + 16., y - 1., 15., CYAN);
            let age = format!("{}+", game.meta.age);
            ui.text(&age, x + 40. + w, y - 1., 15., ui.dim());
            y += 24.;
        }
        let size = if compact {
            (space * 0.29).clamp(23., 36.)
        } else {
            (space * 0.19).clamp(38., 64.)
        };
        let width = if ui.live { 0.58 } else { 0.64 } * ui.w;
        ui.heading(title, x - 2., y, width, size, WHITE);
        y += size * 1.35 + if compact { 3. } else { 16. };
        if player.can_play(&game.meta) {
            let h = if compact { 36. } else { 48. };
            let fs = if compact { 16. } else { 18. };
            let hint = ui.width(play, 13.) + 16.;
            let w = ui.width(&t["play"], fs) + 74. + hint;
            ui.round(x, y, w, h, h / 2., CYAN, 255);
            ui.icon(Icon::Play, x + 19., y + h / 2. - 10., 20., INK);
            ui.text(&t["play"], x + 46., y + h / 2. - fs * 0.68, fs, INK);
            ui.round(x + w - hint - 14., y + h / 2. - 11., hint, 22., 5., (18, 190, 216), 255);
            ui.centered(play, x + w - hint - 14., y + h / 2. - 9., hint, 13., INK);
            if ui.hit(x, y, w, h) {
                result.0 |= ACCEPT;
            }
            if !ui.can_watch {
                return result;
            }
            let x = x + w + 13.;
            let cap = &t["spectate"];
            let hint = ui.width(watch, 13.) + 16.;
            let w = (ui.width(cap, fs) + 78. + hint).min(ui.w - x - 24.);
            ui.round(x, y, w, h, h / 2., if ui.contrast { WHITE } else { (113, 134, 174) }, 231);
            ui.round(x + 1.5, y + 1.5, w - 3., h - 3., h / 2. - 1., INK, 241);
            if self.engaged && !ui.live {
                ui.busy(x + 17., y + h / 2. - 2.5, 5.);
            } else {
                ui.icon(Icon::Eye, x + 17., y + h / 2. - 11., 22., CYAN);
            }
            let cap = ui.fit(cap, fs, w - 74. - hint);
            ui.round(x + w - hint - 14., y + h / 2. - 11., hint, 22., 5., (54, 69, 94), 255);
            ui.centered(watch, x + w - hint - 14., y + h / 2. - 9., hint, 13., WHITE);
            ui.text(&cap, x + 46., y + h / 2. - fs * 0.68, fs, WHITE);
            if ui.hit(x, y, w, h) {
                result.0 |= WATCH;
            }
        } else {
            ui.icon(Icon::Lock, x, y + 3., 23., AMBER);
            ui.text(&t[if player.expired() { "timeUp" } else { "locked" }], x + 32., y, 18., AMBER);
        }
        result
    }
}
