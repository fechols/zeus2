use crate::{GradientStop, Mesh, Op, Result, Span, Vertex};
use std::collections::HashMap;
use tiny_skia_path::{Point, StrokeDash, Transform};
use usvg::{FillRule, Group, Node, Paint, PaintOrder, roxmltree as xml};

pub fn compile(bytes: &[u8]) -> Result<Mesh> {
    if bytes.len() > crate::SOURCE_MAX {
        return Err("SVG exceeds 2 MiB".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "SVG must be UTF-8")?;
    let doc = xml::Document::parse_with_options(
        text,
        xml::ParsingOptions { allow_dtd: false, nodes_limit: 32768, ..Default::default() },
    )
    .map_err(|e| e.to_string())?;
    preflight(&doc)?;
    // Never give the XML a file resolver, even in the offline packer.
    let opts = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            resolve_data: Box::new(|_, _, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&doc, &opts).map_err(|e| e.to_string())?;
    let mut mesh = Mesh::default();
    mesh.group(tree.root(), 0, Transform::default())?;
    mesh.check()?;
    Ok(mesh)
}

// Bound 'use' expansion BEFORE normalization. A very small DAG can unfold
// into a huge tree. Count repeated path data as well as repeated nodes.
fn preflight(doc: &xml::Document) -> Result<()> {
    if !doc.root_element().has_tag_name("svg") {
        return Err("expected an svg document".into());
    }
    let mut ids = HashMap::new();
    for n in doc.descendants().filter(xml::Node::is_element) {
        let tag = n.tag_name().name();
        if matches!(
            tag,
            "script"
                | "foreignObject"
                | "image"
                | "text"
                | "animate"
                | "animateTransform"
                | "animateMotion"
                | "set"
                | "filter"
                | "pattern"
                | "mask"
                | "marker"
        ) {
            return Err(format!("unsupported SVG element <{tag}>"));
        }
        if n.ancestors().take(66).count() > 64 {
            return Err("SVG nesting limit exceeded".into());
        }
        if let Some(id) = n.attribute("id") {
            if id.is_empty() || id.len() > 255 || ids.insert(id, n).is_some() {
                return Err("invalid or duplicate SVG id".into());
            }
        }
        for a in n.attributes() {
            if a.name().starts_with("on") || (a.name() == "href" && !a.value().starts_with('#')) {
                return Err("event handlers and external resources are unavailable".into());
            }
        }
    }
    fn visit<'a>(
        n: xml::Node<'a, 'a>,
        ids: &HashMap<&str, xml::Node<'a, 'a>>,
        depth: u32,
        nodes: &mut usize,
        bytes: &mut usize,
    ) -> Result<()> {
        if depth > 64 || *nodes == 0 {
            return Err("SVG reference or node limit exceeded".into());
        }
        *nodes -= 1;
        for attr in n.attributes() {
            *bytes = bytes.checked_sub(attr.value().len()).ok_or("SVG expansion limit exceeded")?;
            if attr.name() == "href" {
                let t = ids.get(&attr.value()[1..]).ok_or("unknown SVG reference")?;
                visit(*t, ids, depth + 1, nodes, bytes)?;
            }
        }
        for c in n.children().filter(xml::Node::is_element) {
            visit(c, ids, depth + 1, nodes, bytes)?;
        }
        Ok(())
    }
    visit(doc.root_element(), &ids, 0, &mut 32768, &mut (4 * 1024 * 1024))
}

fn rgba(c: usvg::Color, opacity: f32) -> u32 {
    u32::from_be_bytes([c.red, c.green, c.blue, (opacity * 255.).round() as u8])
}

impl Mesh {
    fn clip_geometry(&mut self, g: &Group, transform: Transform) -> Result<()> {
        let t = transform.pre_concat(g.transform());
        if g.clip_path().is_some() {
            return Err("clip inside clip geometry".into());
        }
        for child in g.children() {
            match child {
                Node::Path(p) if p.is_visible() => {
                    self.outline(p.data(), t, p.fill().is_some_and(|f| f.rule() == FillRule::EvenOdd), |_| Vertex::default())?
                }
                Node::Group(g) => self.clip_geometry(g, t)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn group(&mut self, g: &Group, parent: u32, transform: Transform) -> Result<()> {
        if !g.filters().is_empty() || g.mask().is_some() || g.blend_mode() != usvg::BlendMode::Normal {
            return Err("unsupported SVG filter, mask or blend mode".into());
        }
        // SVG applies opacity to the result of the group, once. A single
        // fill or stroke can fold that factor into its paint for free.
        let opacity = g.opacity().get();
        let isolate = opacity < 1. && !matches!(g.children(), [Node::Path(p)] if p.stroke().is_none() || p.fill().is_none());
        let alpha = if isolate { 1. } else { opacity };
        let part = self.part(parent, g.id(), if isolate { opacity } else { 1. })?;
        if isolate {
            self.spans.push(Span { part, start: 0, end: 0, op: Op::Layer });
        }
        let t = transform.pre_concat(g.transform());
        let mut close = Vec::new();
        let mut clip = g.clip_path();
        while let Some(c) = clip {
            if close.len() >= 32 {
                return Err("too many SVG clips".into());
            }
            let start = self.indices.len() as u32;
            self.clip_geometry(c.root(), t.pre_concat(c.transform()))?;
            let span = Span { part, start, end: self.indices.len() as u32, op: Op::Push };
            self.spans.push(span);
            close.push(Span { op: Op::Pop, ..span });
            clip = c.clip_path();
        }
        for child in g.children() {
            match child {
                Node::Group(group) => self.group(group, part, t)?,
                Node::Path(p) if p.is_visible() => {
                    let id = self.part(part, p.id(), 1.)?;
                    let start = self.indices.len() as u32;
                    for stroke in [p.paint_order() == PaintOrder::StrokeAndFill, p.paint_order() == PaintOrder::FillAndStroke] {
                        if stroke {
                            let Some(s) = p.stroke() else { continue };
                            let mut path = p.data().clone();
                            let (sx, sy) = t.get_scale();
                            let scale = (3. * sx.max(sy)).clamp(0.25, 16.);
                            if let Some(d) = s.dasharray() {
                                let dash = StrokeDash::new(d.to_vec(), s.dashoffset()).ok_or("invalid stroke dash")?;
                                let Some(dashed) = path.dash(&dash, scale) else { continue };
                                path = dashed;
                            }
                            if let Some(outline) = path.stroke(&s.to_tiny_skia(), scale) {
                                self.paint(&outline, s.paint(), s.opacity().get() * alpha, false, t)?;
                            }
                        } else if let Some(f) = p.fill() {
                            self.paint(p.data(), f.paint(), f.opacity().get() * alpha, f.rule() == FillRule::EvenOdd, t)?;
                        }
                    }
                    let end = self.indices.len() as u32;
                    if start != end {
                        if let Some(last) = self.spans.last_mut().filter(|s| s.part == id && s.op == Op::Paint && s.end == start)
                        {
                            last.end = end;
                        } else {
                            self.spans.push(Span { part: id, start, end, op: Op::Paint });
                        }
                    }
                }
                Node::Path(_) => {}
                _ => return Err("unsupported SVG node".into()),
            }
        }
        self.spans.extend(close.into_iter().rev());
        if isolate {
            self.spans.push(Span { part, start: 0, end: 0, op: Op::End });
        }
        Ok(())
    }

    fn paint(&mut self, path: &tiny_skia_path::Path, paint: &Paint, opacity: f32, even: bool, t: Transform) -> Result<()> {
        let (base, origin, dir, focus, radial): (&usvg::BaseGradient, _, _, _, _) = match paint {
            Paint::Color(c) => return self.outline(path, t, even, |_| Vertex { rgba: rgba(*c, opacity), ..Default::default() }),
            Paint::LinearGradient(g) => (g, [g.x1(), g.y1()], [g.x2() - g.x1(), g.y2() - g.y1()], 0., false),
            Paint::RadialGradient(g) => {
                let (dx, dy) = (g.fx() - g.cx(), g.fy() - g.cy());
                let d = dx.hypot(dy);
                let r = g.r().get();
                let v = if d > 0. { [r * dx / d, r * dy / d] } else { [r, 0.] };
                (g, [g.cx(), g.cy()], v, (d / r).min(0.9999), true)
            }
            Paint::Pattern(_) => return Err("SVG patterns are unavailable".into()),
        };
        let inv = base.transform().invert().ok_or("degenerate gradient")?;
        let denom = dir[0] * dir[0] + dir[1] * dir[1];
        let n = base.stops().len();
        if !(2..=255).contains(&n) || self.stops.len() + n > 65535 {
            return Err("SVG gradient stop limit exceeded".into());
        }
        let spread = match base.spread_method() {
            usvg::SpreadMethod::Pad => 0,
            usvg::SpreadMethod::Repeat => 1,
            usvg::SpreadMethod::Reflect => 2,
        };
        let gradient = self.stops.len() as u32 | (n as u32) << 16 | spread << 24 | (radial as u32) << 26;
        self.stops
            .extend(base.stops().iter().map(|s| GradientStop { at: s.offset().get(), rgba: rgba(s.color(), s.opacity().get()) }));
        self.outline(path, t, even, |p| {
            let mut q = Point::from_xy(p[0], p[1]);
            inv.map_point(&mut q);
            let (x, y) = (q.x - origin[0], q.y - origin[1]);
            Vertex {
                rgba: 0xffffff00 | (opacity * 255.).round() as u32,
                gradient,
                uv: [(x * dir[0] + y * dir[1]) / denom, (y * dir[0] - x * dir[1]) / denom],
                focus,
                ..Default::default()
            }
        })
    }
}
