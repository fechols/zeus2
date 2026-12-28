use crate::Result;
use lyon_tessellation::{
    FillOptions, FillRule, FillTessellator, FillVertex, GeometryBuilderError, VertexId,
    geometry_builder::{FillGeometryBuilder, GeometryBuilder},
    math::point,
    path::Path as Outline,
};
use serde::{Deserialize, Serialize};
use tiny_skia_path::{Path, PathSegment, Transform};

/// Logical pixels. Gradient coordinates stay in the paint's local space
/// when an instance moves. A nonzero gradient packs stop offset, count,
/// spread method and radial flag. All ones denotes a soft beam segment.
#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Vertex {
    pub xy: [f32; 2],
    pub rgba: u32,
    pub gradient: u32,
    pub uv: [f32; 2],
    pub focus: f32,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct GradientStop {
    pub at: f32,
    pub rgba: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Op {
    Paint,
    Push,
    Pop,
    Layer,
    End,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Span {
    pub part: u32,
    pub start: u32,
    pub end: u32,
    pub op: Op,
}
#[derive(Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub parent: u32,
    pub opacity: f32,
}
#[derive(Default, Serialize, Deserialize)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub stops: Vec<GradientStop>,
    pub spans: Vec<Span>,
    pub parts: Vec<Part>,
}
const MAX_VERTICES: usize = 500_000;
const MAX_INDICES: usize = 1_500_000;
const MAX_PARTS: usize = 16_384;
const TOO_BIG: &str = "vector geometry limit exceeded";

// Write directly into the scene. Stop a self-intersecting path from
// allocating an unbounded temporary mesh before checking the limits.
struct Output<'a, V> {
    mesh: &'a mut Mesh,
    vertex: V,
    full: bool,
}
impl<V> GeometryBuilder for Output<'_, V> {
    fn add_triangle(&mut self, a: VertexId, b: VertexId, c: VertexId) {
        if self.mesh.indices.len() + 3 > MAX_INDICES {
            self.full = true;
            return;
        }
        self.mesh.indices.extend([a.0, b.0, c.0]);
    }
}
impl<V: Fn([f32; 2]) -> Vertex> FillGeometryBuilder for Output<'_, V> {
    fn add_fill_vertex(&mut self, v: FillVertex) -> std::result::Result<VertexId, GeometryBuilderError> {
        if self.full || self.mesh.vertices.len() >= MAX_VERTICES {
            return Err(GeometryBuilderError::TooManyVertices);
        }
        let id = VertexId(self.mesh.vertices.len() as u32);
        let pos = v.position();
        self.mesh.vertices.push((self.vertex)([pos.x, pos.y]));
        Ok(id)
    }
}

impl Mesh {
    pub fn bytes(&self) -> usize {
        self.vertices.len() * size_of::<Vertex>()
            + self.indices.len() * 4
            + self.stops.len() * size_of::<GradientStop>()
            + self.spans.len() * size_of::<Span>()
            + self.parts.iter().map(|p| size_of::<Part>() + p.name.len()).sum::<usize>()
    }

    pub(crate) fn part(&mut self, parent: u32, name: &str, opacity: f32) -> Result<u32> {
        if name.is_empty() && opacity == 1. {
            return Ok(parent);
        }
        if name.len() > 255 || self.parts.len() >= MAX_PARTS {
            return Err(TOO_BIG.into());
        }
        self.parts.push(Part { parent, name: name.to_owned(), opacity });
        Ok(self.parts.len() as u32)
    }
    pub fn find(&self, name: &str) -> Option<u32> {
        self.parts.iter().position(|p| !name.is_empty() && p.name == name).map(|i| i as u32 + 1)
    }

    pub fn check(&self) -> Result<()> {
        if self.vertices.len() > MAX_VERTICES
            || self.indices.len() > MAX_INDICES
            || self.stops.len() > 65535
            || self.parts.len() > MAX_PARTS
            || self.spans.len() > 65536
        {
            return Err(TOO_BIG.into());
        }
        let bad = "invalid SVG geometry";
        for (i, p) in self.parts.iter().enumerate() {
            if p.parent as usize > i || p.name.len() > 255 || !(0.0..=1.0).contains(&p.opacity) {
                return Err(bad.into());
            }
        }
        if self.indices.iter().any(|&i| i as usize >= self.vertices.len())
            || self.stops.iter().any(|s| !(0.0..=1.0).contains(&s.at))
        {
            return Err(bad.into());
        }
        for v in &self.vertices {
            let n = (v.gradient >> 16) & 0xff;
            if v.xy.iter().chain(&v.uv).any(|c| c.abs() > 1e9 || !c.is_finite())
                || !v.focus.is_finite()
                || (v.gradient != 0 && (n < 2 || ((v.gradient & 65535) + n) as usize > self.stops.len()))
            {
                return Err(bad.into());
            }
        }
        let mut stack = Vec::new();
        let mut work = 0u64;
        for s in &self.spans {
            if s.part as usize > self.parts.len()
                || s.start > s.end
                || s.end as usize > self.indices.len()
                || s.end % 3 != 0
                || s.start % 3 != 0
            {
                return Err(bad.into());
            }
            work += (s.end - s.start) as u64;
            if work > 2 * MAX_INDICES as u64 {
                return Err(TOO_BIG.into());
            }
            match s.op {
                Op::Push if stack.len() < 32 => stack.push((Op::Pop, s.start, s.end, s.part)),
                Op::Layer if stack.len() < 32 && s.part != 0 && s.start == 0 && s.end == 0 => stack.push((Op::End, 0, 0, s.part)),
                Op::Pop | Op::End if stack.pop() == Some((s.op, s.start, s.end, s.part)) => (),
                Op::Paint => (),
                _ => return Err("invalid SVG clip stack".into()),
            }
        }
        if !stack.is_empty() {
            return Err(bad.into());
        }
        Ok(())
    }

    /// Convert an outline, including holes and self-intersections, to
    /// non-overlapping triangles. Do this once, before instancing.
    pub(crate) fn outline(
        &mut self,
        path: &Path,
        transform: Transform,
        even_odd: bool,
        vertex: impl Fn([f32; 2]) -> Vertex,
    ) -> Result<()> {
        let mut b = Outline::builder();
        let mut open = false;
        let mut length = 0.;
        let mut last = point(0., 0.);
        let mut add = |p: tiny_skia_path::Point| -> Result<_> {
            if !p.x.is_finite() || !p.y.is_finite() || p.x.abs().max(p.y.abs()) > 1e6 {
                return Err("invalid SVG coordinates".into());
            }
            let v = point(p.x, p.y);
            length += (v - last).length();
            last = v;
            if length > 1e7 {
                return Err(TOO_BIG.into());
            }
            Ok(v)
        };
        for seg in path.segments() {
            match seg {
                PathSegment::MoveTo(p) => {
                    if open {
                        b.end(false);
                    }
                    b.begin(add(p)?);
                    open = true;
                }
                PathSegment::LineTo(p) => {
                    b.line_to(add(p)?);
                }
                PathSegment::QuadTo(p, q) => {
                    b.quadratic_bezier_to(add(p)?, add(q)?);
                }
                PathSegment::CubicTo(p, q, r) => {
                    b.cubic_bezier_to(add(p)?, add(q)?, add(r)?);
                }
                PathSegment::Close => {
                    if open {
                        b.end(true);
                        open = false;
                    }
                }
            }
        }
        if open {
            b.end(false);
        }
        let path = b.build();
        let scale = transform.get_scale();
        let tolerance = (0.10 / scale.0.max(scale.1).max(0.01)).clamp(0.005, 2.);
        let opts = FillOptions::default().with_tolerance(tolerance).with_fill_rule(if even_odd {
            FillRule::EvenOdd
        } else {
            FillRule::NonZero
        });
        let mut out = Output {
            mesh: self,
            full: false,
            vertex: |pos: [f32; 2]| {
                let mut p = tiny_skia_path::Point::from_xy(pos[0], pos[1]);
                transform.map_point(&mut p);
                Vertex { xy: [p.x, p.y], ..vertex(pos) }
            },
        };
        FillTessellator::new().tessellate_path(&path, &opts, &mut out).map_err(|e| format!("path tessellation: {e:?}"))?;
        if out.full {
            return Err(TOO_BIG.into());
        }
        Ok(())
    }

    /// Immediate path verbs are M/L/Q/C/Z = 0..4 followed by f32 coordinates.
    pub fn path(&mut self, mut input: &[u32], color: u32, width: f32, even_odd: bool) -> Result<()> {
        if !width.is_finite() || !(0.0..=4096.).contains(&width) {
            return Err("invalid stroke width".into());
        }
        let mut b = tiny_skia_path::PathBuilder::new();
        let mut begun = false;
        while let Some((&verb, rest)) = input.split_first() {
            input = rest;
            let mut coord = || -> Result<f32> {
                let (&v, rest) = input.split_first().ok_or("short path")?;
                input = rest;
                let f = f32::from_bits(v);
                if f.abs() <= 1e6 { Ok(f) } else { Err("invalid path coordinate".into()) }
            };
            if !begun && verb != 0 {
                return Err("path must start with move".into());
            }
            match verb {
                0 => {
                    b.move_to(coord()?, coord()?);
                    begun = true;
                }
                1 => b.line_to(coord()?, coord()?),
                2 => b.quad_to(coord()?, coord()?, coord()?, coord()?),
                3 => b.cubic_to(coord()?, coord()?, coord()?, coord()?, coord()?, coord()?),
                4 => {
                    b.close();
                    begun = false;
                }
                _ => return Err("unknown path verb".into()),
            }
        }
        let mut path = b.finish().ok_or("empty vector path")?;
        if width > 0. {
            path = path
                .stroke(
                    &tiny_skia_path::Stroke {
                        width,
                        line_cap: tiny_skia_path::LineCap::Round,
                        line_join: tiny_skia_path::LineJoin::Round,
                        ..Default::default()
                    },
                    3.,
                )
                .ok_or("invalid stroke")?;
        }
        self.outline(&path, Transform::default(), even_odd && width == 0., |_| Vertex { rgba: color, ..Default::default() })
    }

    /// A capsule. Interpolated coordinates are relative to the segment's
    /// radius so the fragment shader can apply a Gaussian across the beam.
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, rgba: u32) -> Result<()> {
        if a.iter().chain(&b).any(|v| !v.is_finite() || v.abs() > 1e6)
            || !(0.001..=4096.).contains(&width)
            || self.vertices.len() + 4 > MAX_VERTICES
        {
            return Err("invalid line".into());
        }
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        let (x, y) = if len > 0. { (dx / len, dy / len) } else { (1., 0.) };
        let r = width * 0.5;
        let pad = r + 1.;
        let first = self.vertices.len() as u32;
        for (u, v) in [(-pad, -pad), (len + pad, -pad), (-pad, pad), (len + pad, pad)] {
            self.vertices.push(Vertex {
                xy: [a[0] + x * u - y * v, a[1] + y * u + x * v],
                rgba,
                gradient: u32::MAX,
                uv: [u / r, v / r],
                focus: len / r,
            });
        }
        self.indices.extend([first, first + 1, first + 2, first + 2, first + 1, first + 3]);
        Ok(())
    }
}
