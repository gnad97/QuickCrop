//! Annotations, stored in image pixel coordinates so preview and export share one drawing path.

use egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Shape as Ink, Stroke, StrokeKind, TextureId,
    Vec2, pos2, vec2,
};

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Rect(Rect),
    Ellipse(Rect),
    Line(Pos2, Pos2),
    Arrow(Pos2, Pos2),
    Pen(Vec<Pos2>),
    Highlight(Rect),
    Blur(Rect),
    Number(Pos2, u32),
    Text(TextBlock),
}

/// All dimensions are in image pixels. A click creates auto-sized text. Dragging
/// creates a fixed width and minimum height, with room to grow downwards.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextBlock {
    pub pos: Pos2,
    pub text: String,
    pub size: Vec2,
    pub frame: Option<Vec2>,
    // Preserve the preview's line breaks when exporting at another pixel density.
    pub wrapped: Option<String>,
}

impl TextBlock {
    pub fn resize_side(&mut self, left: bool, x: f32, min_width: f32) {
        let right = self.pos.x + self.size.x;
        self.size.x = if left {
            self.pos.x = x.min(right - min_width);
            right - self.pos.x
        } else {
            (x - self.pos.x).max(min_width)
        };
        let height = self.frame.map_or(0., |f| f.y);
        self.frame = Some(vec2(self.size.x, height));
        self.wrapped = None;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    pub color: Color32,
    /// Stroke width in image pixels.
    pub width: f32,
}

/// Font size used for text drawn with a given stroke width.
pub fn text_size(width: f32) -> f32 {
    width * 4.0 + 12.0 * (width / 4.0).max(0.5)
}

/// Inverse of `text_size`.
fn width_for_text(size: f32) -> f32 {
    if size >= 14.0 {
        size / 7.0
    } else {
        ((size - 6.0) / 4.0).max(0.1)
    }
}

/// The eight corners and edges of a rectangle, as -1/0/1 per axis.
pub const EDGES: [(i8, i8); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

pub fn edge_point(r: Rect, (x, y): (i8, i8)) -> Pos2 {
    r.center() + vec2(x as f32 * r.width() / 2.0, y as f32 * r.height() / 2.0)
}

fn badge_radius(width: f32) -> f32 {
    text_size(width) * 0.75
}

impl Shape {
    pub fn bounds(&self) -> Rect {
        match &self.kind {
            Kind::Rect(r) | Kind::Ellipse(r) | Kind::Highlight(r) | Kind::Blur(r) => *r,
            Kind::Line(a, b) | Kind::Arrow(a, b) => Rect::from_two_pos(*a, *b),
            Kind::Pen(points) => Rect::from_points(points),
            Kind::Number(c, _) => {
                Rect::from_center_size(*c, Vec2::splat(badge_radius(self.width) * 2.0))
            }
            Kind::Text(block) => Rect::from_min_size(block.pos, block.size),
        }
    }

    pub fn hit(&self, p: Pos2, slop: f32) -> bool {
        let reach = slop + self.width / 2.0;
        match &self.kind {
            Kind::Line(a, b) | Kind::Arrow(a, b) => segment_distance(p, *a, *b) <= reach,
            Kind::Pen(points) => points
                .windows(2)
                .any(|s| segment_distance(p, s[0], s[1]) <= reach),
            Kind::Rect(r) => r.expand(reach).contains(p) && !r.shrink(reach).contains(p),
            Kind::Ellipse(r) => {
                let radii = (r.size() / 2.0).max(Vec2::splat(1.0));
                let from_edge = ((p - r.center()) / radii).length() - 1.0;
                from_edge.abs() * radii.min_elem() <= reach
            }
            _ => self.bounds().expand(slop).contains(p),
        }
    }

    /// Points that can be dragged to change the shape.
    pub fn grips(&self) -> Vec<Pos2> {
        match &self.kind {
            Kind::Line(a, b) | Kind::Arrow(a, b) => vec![*a, *b],
            Kind::Number(c, _) => {
                vec![*c + Vec2::splat(badge_radius(self.width) * std::f32::consts::FRAC_1_SQRT_2)]
            }
            Kind::Text(..) => {
                let r = self.bounds();
                vec![r.max, r.left_center(), r.right_center()]
            }
            _ => EDGES.map(|e| edge_point(self.bounds(), e)).to_vec(),
        }
    }

    /// This shape with one of its grips dragged to `to`. Sizes stay within `widths`.
    pub fn with_grip_at(&self, grip: usize, to: Pos2, widths: (f32, f32)) -> Shape {
        let mut shape = self.clone();
        match &mut shape.kind {
            Kind::Line(a, b) | Kind::Arrow(a, b) => *(if grip == 0 { a } else { b }) = to,
            Kind::Rect(r) | Kind::Ellipse(r) | Kind::Highlight(r) | Kind::Blur(r) => {
                let (min, max) = stretch(*r, EDGES[grip], to);
                *r = Rect::from_two_pos(min, max);
            }
            Kind::Pen(points) => {
                let old = self.bounds();
                let (min, max) = stretch(old, EDGES[grip], to);
                let size = old.size().max(Vec2::splat(1.0));
                for p in points {
                    *p = min + (*p - old.min) / size * (max - min);
                }
            }
            Kind::Number(c, _) => {
                let width = width_for_text(to.distance(*c) / 0.75);
                shape.set_width(width.clamp(widths.0, widths.1));
            }
            Kind::Text(block) if grip != 0 => block.resize_side(grip == 1, to.x, 1.),
            Kind::Text(block) => {
                let scale = (to - block.pos).dot(block.size) / block.size.length_sq().max(1.0);
                let width = width_for_text(text_size(self.width) * scale.max(0.0))
                    .clamp(widths.0, widths.1);
                if let Some(frame) = &mut block.frame {
                    *frame *= text_size(width) / text_size(self.width);
                }
                shape.set_width(width);
            }
        }
        shape
    }

    /// Change the stroke width, which also sets the size of text and number badges.
    pub fn set_width(&mut self, width: f32) {
        if let Kind::Text(block) = &mut self.kind {
            block.size *= text_size(width) / text_size(self.width);
            if let Some(frame) = block.frame {
                block.size.x = frame.x;
                block.wrapped = None;
            }
        }
        self.width = width;
    }

    pub fn translate(&mut self, d: Vec2) {
        match &mut self.kind {
            Kind::Rect(r) | Kind::Ellipse(r) | Kind::Highlight(r) | Kind::Blur(r) => {
                *r = r.translate(d)
            }
            Kind::Line(a, b) | Kind::Arrow(a, b) => {
                *a += d;
                *b += d;
            }
            Kind::Pen(points) => points.iter_mut().for_each(|p| *p += d),
            Kind::Number(p, _) => *p += d,
            Kind::Text(block) => block.pos += d,
        }
    }

    /// True for a click without a drag, which should not leave an invisible shape behind.
    pub fn is_degenerate(&self) -> bool {
        match &self.kind {
            Kind::Number(..) => false,
            Kind::Text(block) => block.text.trim().is_empty(),
            Kind::Pen(points) => points.len() < 2,
            Kind::Line(a, b) | Kind::Arrow(a, b) => a.distance(*b) < 4.0,
            _ => self.bounds().width() < 4.0 || self.bounds().height() < 4.0,
        }
    }
}

/// Move one corner or edge of a rectangle. The result may be flipped.
fn stretch(r: Rect, (x, y): (i8, i8), to: Pos2) -> (Pos2, Pos2) {
    let (mut min, mut max) = (r.min, r.max);
    match x {
        -1 => min.x = to.x,
        1 => max.x = to.x,
        _ => {}
    }
    match y {
        -1 => min.y = to.y,
        1 => max.y = to.y,
        _ => {}
    }
    (min, max)
}

fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Shapes plus snapshot-based undo/redo.
#[derive(Default)]
pub struct Document {
    pub shapes: Vec<Shape>,
    undo: Vec<Vec<Shape>>,
    redo: Vec<Vec<Shape>>,
}

impl Document {
    /// Record the current state; call before changing `shapes`.
    pub fn checkpoint(&mut self) {
        self.undo.push(self.shapes.clone());
        self.redo.clear();
    }
    /// Add a shape. Returns its index, or nothing if it was too small to keep.
    pub fn push(&mut self, shape: Shape) -> Option<usize> {
        if shape.is_degenerate() {
            return None;
        }
        self.checkpoint();
        self.shapes.push(shape);
        Some(self.shapes.len() - 1)
    }
    pub fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            self.redo
                .push(std::mem::replace(&mut self.shapes, previous));
        }
    }
    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.shapes, next));
        }
    }
    /// Number of undo steps recorded.
    pub fn steps(&self) -> usize {
        self.undo.len()
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn next_number(&self) -> u32 {
        let used = self.shapes.iter().filter_map(|s| match s.kind {
            Kind::Number(_, n) => Some(n),
            _ => None,
        });
        used.max().unwrap_or(0) + 1
    }
}

/// Maps image pixels to the units of a painter.
#[derive(Clone, Copy)]
pub struct Xform {
    pub scale: f32,
    pub offset: Vec2,
}

impl Xform {
    pub fn pos(&self, p: Pos2) -> Pos2 {
        (p.to_vec2() * self.scale + self.offset).to_pos2()
    }
    pub fn rect(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.pos(r.min), self.pos(r.max))
    }
    pub fn inverse(&self, p: Pos2) -> Pos2 {
        ((p.to_vec2() - self.offset) / self.scale).to_pos2()
    }
}

/// The small, blurred copy of the screenshot used by the blur tool.
#[derive(Clone, Copy)]
pub struct Blurred {
    pub texture: TextureId,
    /// Image pixels covered by the whole blurred texture.
    pub covers: Vec2,
}

pub fn contrast(color: Color32) -> Color32 {
    let luma = 0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32;
    if luma > 160.0 {
        Color32::from_gray(20)
    } else {
        Color32::WHITE
    }
}

pub fn draw(painter: &Painter, shape: &Shape, xf: Xform, blurred: Blurred) {
    let width = shape.width * xf.scale;
    let stroke = Stroke::new(width, shape.color);
    match &shape.kind {
        Kind::Rect(r) => {
            painter.rect_stroke(xf.rect(*r), width, stroke, StrokeKind::Middle);
        }
        Kind::Ellipse(r) => {
            let r = xf.rect(*r);
            painter.add(egui::epaint::EllipseShape::stroke(
                r.center(),
                r.size() / 2.0,
                stroke,
            ));
        }
        Kind::Line(a, b) => {
            round_line(painter, &[xf.pos(*a), xf.pos(*b)], stroke);
        }
        Kind::Arrow(a, b) => {
            let (a, b) = (xf.pos(*a), xf.pos(*b));
            let dir = (b - a).normalized();
            let head = (width * 4.5).min((b - a).length());
            let base = b - dir * head;
            let side = dir.rot90() * head * 0.42;
            round_line(painter, &[a, base + dir * head * 0.2], stroke);
            painter.add(Ink::convex_polygon(
                vec![b, base + side, base - side],
                shape.color,
                Stroke::NONE,
            ));
        }
        Kind::Pen(points) => {
            let points: Vec<_> = points.iter().map(|p| xf.pos(*p)).collect();
            round_line(painter, &points, stroke);
        }
        Kind::Highlight(r) => {
            painter.rect_filled(xf.rect(*r), 0.0, shape.color.gamma_multiply(0.35));
        }
        Kind::Blur(r) => {
            let uv = Rect::from_min_max(
                pos2(r.min.x / blurred.covers.x, r.min.y / blurred.covers.y),
                pos2(r.max.x / blurred.covers.x, r.max.y / blurred.covers.y),
            );
            let r = xf.rect(*r);
            let radius = (shape.width * xf.scale * 1.5).min(r.size().min_elem() / 4.0);
            painter.add(
                egui::epaint::RectShape::filled(r, radius, Color32::WHITE)
                    .with_texture(blurred.texture, uv),
            );
        }
        Kind::Number(c, n) => {
            let c = xf.pos(*c);
            let radius = badge_radius(shape.width) * xf.scale;
            painter.circle(
                c,
                radius,
                shape.color,
                Stroke::new(radius * 0.12, contrast(shape.color)),
            );
            let font = FontId::proportional(radius * 1.2);
            painter.text(c, Align2::CENTER_CENTER, n, font, contrast(shape.color));
        }
        Kind::Text(block) => {
            let font = FontId::proportional(text_size(shape.width) * xf.scale);
            let text = block.wrapped.as_ref().unwrap_or(&block.text);
            painter.text(xf.pos(block.pos), Align2::LEFT_TOP, text, font, shape.color);
        }
    }
}

/// A soft border around a shape, drawn beneath it.
pub fn draw_halo(painter: &Painter, shape: &Shape, xf: Xform, color: Color32) {
    const BORDER: f32 = 2.5;
    let width = shape.width * xf.scale;
    let around = |points: &[Pos2]| {
        let points: Vec<_> = points.iter().map(|p| xf.pos(*p)).collect();
        // One translucent stroke, without end caps that would overlap it.
        painter.add(Ink::line(points, Stroke::new(width + 2.0 * BORDER, color)));
    };
    let edge = Stroke::new(BORDER, color);
    match &shape.kind {
        Kind::Line(a, b) | Kind::Arrow(a, b) => around(&[*a, *b]),
        Kind::Pen(points) => around(points),
        Kind::Number(c, _) => {
            let radius = badge_radius(shape.width) * xf.scale;
            painter.circle_stroke(xf.pos(*c), radius + BORDER, edge);
        }
        Kind::Ellipse(r) => {
            let r = xf.rect(*r);
            let stroke = Stroke::new(width + 2.0 * BORDER, color);
            painter.add(egui::epaint::EllipseShape::stroke(
                r.center(),
                r.size() / 2.0,
                stroke,
            ));
        }
        Kind::Rect(r) => {
            let stroke = Stroke::new(width + 2.0 * BORDER, color);
            painter.rect_stroke(xf.rect(*r), width, stroke, StrokeKind::Middle);
        }
        Kind::Highlight(_) | Kind::Blur(_) | Kind::Text(..) => {
            painter.rect_stroke(xf.rect(shape.bounds()), 3.0, edge, StrokeKind::Outside);
        }
    }
}

fn round_line(painter: &Painter, points: &[Pos2], stroke: Stroke) {
    painter.add(Ink::line(points.to_vec(), stroke));
    for end in [points.first(), points.last()].into_iter().flatten() {
        painter.circle_filled(*end, stroke.width / 2.0, stroke.color);
    }
}

/// Average the image into `block`-sized cells. Returns width, height and BGRA pixels.
pub fn downsample(bgra: &[u8], w: u32, h: u32, block: u32) -> (u32, u32, Vec<u8>) {
    let (mw, mh) = (w.div_ceil(block), h.div_ceil(block));
    let mut out = Vec::with_capacity((mw * mh * 4) as usize);
    for my in 0..mh {
        let rows = my * block..((my + 1) * block).min(h);
        for mx in 0..mw {
            let (x0, x1) = (mx * block, ((mx + 1) * block).min(w));
            let mut sum = [0u32; 3];
            for y in rows.clone() {
                let row = &bgra[((y * w + x0) * 4) as usize..((y * w + x1) * 4) as usize];
                for px in row.as_chunks::<4>().0 {
                    for c in 0..3 {
                        sum[c] += px[c] as u32;
                    }
                }
            }
            let count = (x1 - x0) * rows.len() as u32;
            out.extend(sum.map(|s| (s / count) as u8));
            out.push(255);
        }
    }
    (mw, mh, out)
}

/// Gaussian blur of BGRA pixels, clamping at the edges.
pub fn gaussian(pixels: &[u8], w: u32, h: u32, sigma: f32) -> Vec<u8> {
    let radius = (sigma * 3.0).ceil() as i32;
    let weights: Vec<f32> = (-radius..=radius)
        .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f32 = weights.iter().sum();
    let (w, h) = (w as i32, h as i32);
    let pass = |source: &[[f32; 3]], dx: i32, dy: i32| -> Vec<[f32; 3]> {
        let mut out = Vec::with_capacity(source.len());
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0.0; 3];
                for (weight, i) in weights.iter().zip(-radius..) {
                    let sx = (x + i * dx).clamp(0, w - 1);
                    let sy = (y + i * dy).clamp(0, h - 1);
                    let p = source[(sy * w + sx) as usize];
                    for c in 0..3 {
                        sum[c] += p[c] * weight;
                    }
                }
                out.push(sum.map(|s| s / total));
            }
        }
        out
    };
    let source: Vec<[f32; 3]> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect();
    pass(&pass(&source, 1, 0), 0, 1)
        .into_iter()
        .flat_map(|[b, g, r]| [b.round() as u8, g.round() as u8, r.round() as u8, 255])
        .collect()
}

/// One of every annotation, for tests and the headless demo.
#[cfg(any(test, feature = "tools"))]
pub fn samples(w: f32, h: f32) -> Vec<Shape> {
    let colors = [
        Color32::from_rgb(255, 59, 48),
        Color32::from_rgb(255, 204, 0),
        Color32::from_rgb(0, 122, 255),
    ];
    let at = |x: f32, y: f32| pos2(w * x, h * y);
    let area = |x: f32, y: f32| Rect::from_min_size(at(x, y), vec2(w * 0.18, h * 0.18));
    let wave = (0..60)
        .map(|i| {
            at(
                0.55 + i as f32 * 0.003,
                0.2 + (i as f32 * 0.25).sin() * 0.05,
            )
        })
        .collect();
    let kinds = vec![
        (Kind::Rect(area(0.05, 0.1)), 0, 8.0),
        (Kind::Ellipse(area(0.3, 0.1)), 2, 8.0),
        (Kind::Pen(wave), 0, 8.0),
        (Kind::Arrow(at(0.1, 0.75), at(0.25, 0.45)), 0, 8.0),
        (Kind::Line(at(0.3, 0.45), at(0.45, 0.7)), 2, 4.0),
        (Kind::Highlight(area(0.5, 0.4)), 1, 8.0),
        (
            Kind::Blur(Rect::from_min_max(at(0.2, 0.15), at(0.29, 0.6))),
            0,
            8.0,
        ),
        (
            Kind::Blur(Rect::from_min_max(at(0.68, 0.46), at(0.94, 0.56))),
            0,
            8.0,
        ),
        (Kind::Number(at(0.8, 0.2), 1), 0, 8.0),
        (Kind::Number(at(0.88, 0.2), 2), 1, 8.0),
        (
            Kind::Text(TextBlock {
                pos: at(0.3, 0.8),
                text: "Tiếng Việt: ạ ấ ữ ợ ằ ỹ Đ".into(),
                ..Default::default()
            }),
            0,
            8.0,
        ),
    ];
    kinds
        .into_iter()
        .map(|(kind, c, width)| Shape {
            kind,
            color: colors[c],
            width,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(n: u32) -> Shape {
        Shape {
            kind: Kind::Number(pos2(0.0, 0.0), n),
            color: Color32::RED,
            width: 4.0,
        }
    }

    #[test]
    fn undo_and_redo() {
        let mut doc = Document::default();
        doc.push(number(1));
        doc.push(number(2));
        assert_eq!(doc.next_number(), 3);
        doc.undo();
        assert_eq!(doc.shapes, vec![number(1)]);
        doc.redo();
        assert_eq!(doc.shapes.len(), 2);
        doc.undo();
        doc.push(number(9));
        assert!(!doc.can_redo(), "a new edit discards the redo branch");
        doc.undo();
        doc.undo();
        doc.undo();
        assert!(doc.shapes.is_empty() && !doc.can_undo());
    }

    #[test]
    fn every_grip_follows_the_pointer() {
        for shape in samples(2000.0, 1000.0) {
            let mut shape = shape;
            if let Kind::Text(block) = &mut shape.kind {
                block.size = vec2(300.0, 60.0);
            }
            for (i, grip) in shape.grips().into_iter().enumerate() {
                let same = shape.with_grip_at(i, grip, (0.1, 100.0));
                assert!(same.grips()[i].distance(grip) < 0.5, "{shape:?} grip {i}");
                // Outward along the diagonal, which every kind of grip can follow.
                let away = shape.grips()[i] + (grip - shape.bounds().center()) * 0.5;
                let moved = shape.with_grip_at(i, away, (0.1, 1000.0));
                assert_ne!(moved, shape, "grip {i} did nothing");
            }
        }
        let r = Shape {
            kind: Kind::Rect(Rect::from_min_max(pos2(10.0, 10.0), pos2(50.0, 40.0))),
            color: Color32::RED,
            width: 4.0,
        };
        // Pulling the top-left corner past the bottom-right one flips the rectangle.
        let flipped = r.with_grip_at(0, pos2(80.0, 60.0), (1.0, 9.0));
        assert_eq!(
            flipped.bounds(),
            Rect::from_min_max(pos2(50.0, 40.0), pos2(80.0, 60.0))
        );
    }

    #[test]
    fn a_click_without_drag_adds_nothing() {
        let mut doc = Document::default();
        let p = pos2(5.0, 5.0);
        doc.push(Shape {
            kind: Kind::Rect(Rect::from_two_pos(p, p)),
            color: Color32::RED,
            width: 4.0,
        });
        doc.push(Shape {
            kind: Kind::Arrow(p, p),
            color: Color32::RED,
            width: 4.0,
        });
        assert!(doc.shapes.is_empty() && !doc.can_undo());
    }

    #[test]
    fn xform_round_trips() {
        let xf = Xform {
            scale: 0.5,
            offset: vec2(10.0, -4.0),
        };
        let p = pos2(301.0, 77.0);
        assert!(xf.inverse(xf.pos(p)).distance(p) < 1e-3);
    }

    #[test]
    fn downsample_averages_and_handles_partial_blocks() {
        let (w, h) = (5u32, 3u32);
        let bgra: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                if i % w == 4 {
                    [200, 0, 0, 255]
                } else {
                    [10, 20, 30, 255]
                }
            })
            .collect();
        let (mw, mh, px) = downsample(&bgra, w, h, 2);
        assert_eq!((mw, mh), (3, 2));
        assert_eq!(&px[0..4], &[10, 20, 30, 255]);
        assert_eq!(&px[8..12], &[200, 0, 0, 255]);
    }
}
