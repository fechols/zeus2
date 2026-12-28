//! SVG Vector Graphics Co-Processor. One batch per calling thread. A drawing
//! must live until its batch is encoded. Look up parts again after replacing
//! an SVG. The canvas is 1280 by 720 with y down, angles are radians and
//! colours are 0xRRGGBBAA.
use crate::{gpu, sys::*};
use std::ffi::{CStr, CString};

pub const ADDITIVE: u32 = ZEUS_VECTOR_ADDITIVE;
/// Draw over what the texture holds, in place of clearing it.
pub const LOAD: u32 = ZEUS_VECTOR_LOAD;
/// Forget the phosphor image, as at a cut between scenes.
pub const RESET: u32 = ZEUS_VECTOR_RESET;
pub const RGB: u32 = ZEUS_VECTOR_RGB;
pub const GREEN: u32 = ZEUS_VECTOR_GREEN;
pub const AMBER: u32 = ZEUS_VECTOR_AMBER;
pub const WHITE: u32 = ZEUS_VECTOR_WHITE;

pub type Style = ZeusVectorStyle;
/// `ZEUS_VECTOR_STYLE_INIT`: plain drawing with no glow.
pub fn style() -> Style {
    Style { flags: 0, seed: 0, width: 1., intensity: 1., persistence: 0., bloom: 0., jitter: 0., falloff: 0. }
}

/// `[a, b, c, d, x, y]` takes `(u, v)` to `(a*u + c*v + x, b*u + d*v + y)`.
pub type Transform = [f32; 6];
pub const IDENTITY: Transform = [1., 0., 0., 1., 0., 0.];
fn raw(t: &Transform) -> ZeusVectorTransform {
    ZeusVectorTransform { a: t[0], b: t[1], c: t[2], d: t[3], x: t[4], y: t[5] }
}

/// Why the last call on this thread failed.
pub fn error() -> String {
    unsafe { CStr::from_ptr(zeusVectorError()).to_string_lossy().into_owned() }
}

/// A drawing. Released when dropped.
pub struct Scene(ZeusVector);
impl Scene {
    /// A drawing compiled by `zeus-cart vector`, as fetched from the cartridge.
    pub fn from_file(bytes: &[u8]) -> Option<Self> {
        let h = unsafe { zeusVectorFromFile(bytes.as_ptr().cast(), bytes.len()) };
        (h != 0).then(|| Self(h))
    }
    /// Compiles SVG now, on the calling thread.
    pub fn from_svg(svg: &str) -> Option<Self> {
        let h = unsafe { zeusVectorFromSVG(svg.as_ptr().cast(), svg.len()) };
        (h != 0).then(|| Self(h))
    }
    /// The last good drawing stays if this fails.
    pub fn replace_svg(&mut self, svg: &str) -> bool {
        unsafe { zeusVectorReplaceSVG(self.0, svg.as_ptr().cast(), svg.len()) }
    }
    pub fn find_part(&self, id: &str) -> Option<u32> {
        let id = CString::new(id).ok()?;
        let h = unsafe { zeusVectorFindPart(self.0, id.as_ptr()) };
        (h != 0).then_some(h)
    }
    /// Moves or tints one part for the next draw of this drawing.
    pub fn part(&self, part: u32, t: &Transform, tint: u32) -> bool {
        unsafe { zeusVectorPart(self.0, part, &raw(t), tint) }
    }
    pub fn draw_transform(&self, t: &Transform, tint: u32) -> bool {
        unsafe { zeusVectorDrawTransform(self.0, &raw(t), tint) }
    }
    pub fn draw(&self, x: f32, y: f32, radians: f32, scale: f32) -> bool {
        unsafe { zeusVectorDraw(self.0, x, y, radians, scale) }
    }
}
impl Drop for Scene {
    fn drop(&mut self) {
        unsafe { zeusVectorRelease(self.0) }
    }
}

/// Makes the device's pipelines for a target format before play.
pub fn prepare(format: WGPUTextureFormat) -> bool {
    unsafe { zeusVectorPrepare(format) }
}
pub fn begin_batch(style: &Style, clear: u32) -> bool {
    unsafe { zeusVectorBeginBatch(style, clear) }
}
/// Records the batch into an encoder with no open pass. The game submits.
pub fn encode(encoder: &gpu::CommandEncoder, texture: &gpu::Texture) -> bool {
    unsafe { zeusVectorEncode(encoder.raw(), texture.raw()) }
}
pub fn line(x: f32, y: f32, u: f32, v: f32, w: f32, rgba: u32) -> bool {
    unsafe { zeusVectorLine(x, y, u, v, w, rgba) }
}
pub fn polyline(pts: &[[f32; 2]], w: f32, rgba: u32) -> bool {
    unsafe { zeusVectorPolyline(pts.as_ptr().cast(), pts.len(), w, rgba) }
}
pub fn polygon(pts: &[[f32; 2]], rgba: u32) -> bool {
    unsafe { zeusVectorPolygon(pts.as_ptr().cast(), pts.len(), rgba) }
}
/// A width of zero fills the circle.
pub fn circle(x: f32, y: f32, r: f32, w: f32, rgba: u32) -> bool {
    unsafe { zeusVectorCircle(x, y, r, w, rgba) }
}
pub fn bezier([[x, y], [a, b], [c, d], [u, v]]: [[f32; 2]; 4], w: f32, rgba: u32) -> bool {
    unsafe { zeusVectorBezier(x, y, a, b, c, d, u, v, w, rgba) }
}
pub fn path() -> bool {
    unsafe { zeusVectorPath() }
}
pub fn move_to(x: f32, y: f32) -> bool {
    unsafe { zeusVectorMoveTo(x, y) }
}
pub fn line_to(x: f32, y: f32) -> bool {
    unsafe { zeusVectorLineTo(x, y) }
}
pub fn quad_to(a: f32, b: f32, x: f32, y: f32) -> bool {
    unsafe { zeusVectorQuadTo(a, b, x, y) }
}
pub fn curve_to(a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) -> bool {
    unsafe { zeusVectorCurveTo(a, b, c, d, x, y) }
}
pub fn close() -> bool {
    unsafe { zeusVectorClose() }
}
pub fn stroke(width: f32, color: u32) -> bool {
    unsafe { zeusVectorStroke(width, color) }
}
pub fn fill(color: u32, even_odd: bool) -> bool {
    unsafe { zeusVectorFill(color, even_odd) }
}
