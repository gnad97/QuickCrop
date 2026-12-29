use super::*;
pub(super) fn tool_icon(p: &Painter, r: Rect, c: Color32, tool: Tool) {
    let s = Stroke::new(1.8, c);
    let glyph = |t: &str, size: f32, c: Color32| {
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            t,
            FontId::proportional(size),
            c,
        );
    };
    match tool {
        Tool::Move => {
            let (m, h) = (r.center(), r.width() / 2.0);
            for d in [
                vec2(1.0, 0.0),
                vec2(-1.0, 0.0),
                vec2(0.0, 1.0),
                vec2(0.0, -1.0),
            ] {
                let tip = m + d * h;
                p.line_segment([m, tip], s);
                p.line_segment([tip, tip - d * 3.0 + d.rot90() * 3.0], s);
                p.line_segment([tip, tip - d * 3.0 - d.rot90() * 3.0], s);
            }
        }
        Tool::Rect => {
            p.rect_stroke(r.shrink2(vec2(0.0, 1.5)), 2.0, s, StrokeKind::Middle);
        }
        Tool::Ellipse => {
            p.circle_stroke(r.center(), r.width() / 2.0, s);
        }
        Tool::Arrow => {
            p.line_segment([r.left_bottom(), r.right_top()], s);
            p.line_segment([r.right_top(), r.right_top() + vec2(-7.0, 0.0)], s);
            p.line_segment([r.right_top(), r.right_top() + vec2(0.0, 7.0)], s);
        }
        Tool::Line => {
            p.line_segment([r.left_bottom(), r.right_top()], s);
        }
        Tool::Pen => {
            let at = |x, y| r.center() + vec2(x, y);
            let body = vec![
                at(-6.8, 6.8),
                at(-5., 1.5),
                at(3.8, -7.3),
                at(7.3, -3.8),
                at(-1.5, 5.),
            ];
            p.add(egui::Shape::closed_line(body, Stroke::new(1.5, c)));
            p.line_segment([at(1.5, -5.), at(5., -1.5)], Stroke::new(1.5, c));
            p.line_segment([at(-5., 1.5), at(-1.5, 5.)], Stroke::new(1.2, c));
        }
        Tool::Highlight => {
            let at = |x, y| r.center() + vec2(x, y);
            let barrel = vec![
                at(-4., -1.),
                at(2.5, -7.5),
                at(7.5, -2.5),
                at(1., 4.),
                at(-2., 3.),
                at(-3., 2.),
            ];
            p.add(egui::Shape::closed_line(barrel, Stroke::new(1.5, c)));
            p.line_segment([at(-4., -1.), at(1., 4.)], Stroke::new(1.3, c));
            p.add(egui::Shape::convex_polygon(
                vec![at(-3., 1.), at(-1., 3.), at(-3., 5.), at(-7., 5.)],
                c,
                Stroke::NONE,
            ));
            p.line_segment(
                [at(-7., 7.), at(6., 7.)],
                Stroke::new(2., Color32::from_rgb(255, 214, 60)),
            );
        }
        Tool::Text => {
            let at = |x, y| r.center() + vec2(x, y);
            p.add(egui::Shape::line(
                vec![at(-6., -3.5), at(-6., -6.), at(6., -6.), at(6., -3.5)],
                s,
            ));
            p.line_segment([at(0., -6.), at(0., 6.)], s);
            p.line_segment([at(-2.5, 6.), at(2.5, 6.)], s);
        }
        Tool::Number => {
            p.circle_filled(r.center(), 8.0, c);
            glyph("1", 12.0, Color32::from_gray(30));
        }
        Tool::Blur => {
            // Water drop with a shaded half for the blur brush.
            let at = |x, y| r.center() + vec2(x, y);
            let mut edge = vec![at(0., -7.5)];
            for i in 0..=24 {
                let angle = (-0.2 + i as f32 * 1.4 / 24.) * std::f32::consts::PI;
                edge.push(at(5.5 * angle.cos(), 1.5 + 5.5 * angle.sin()));
            }
            let mut half = edge[..14].to_vec();
            half.push(at(0., 1.5));
            p.add(egui::Shape::convex_polygon(half, c, Stroke::NONE));
            p.add(egui::Shape::closed_line(edge, Stroke::new(1.6, c)));
        }
    }
}

/// Curved arrow; `flip` is 1 for undo and -1 for redo.
pub(super) fn history_icon(p: &Painter, r: Rect, c: Color32, flip: f32) {
    let s = Stroke::new(1.8, c);
    let at = |x: f32, y: f32| r.center() + vec2(x * flip, y);
    let arc = (0..=12).map(|i| {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 / 12.0 * std::f32::consts::PI;
        at(1.5 + a.cos() * 4.5, 1.0 + a.sin() * 4.5)
    });
    let mut points = vec![at(-6.0, -3.5)];
    points.extend(arc);
    points.push(at(-4.0, 5.5));
    p.add(egui::Shape::line(points, s));
    p.line_segment([at(-6.0, -3.5), at(-2.5, -7.0)], s);
    p.line_segment([at(-6.0, -3.5), at(-2.5, 0.0)], s);
}

pub(super) fn close_icon(p: &Painter, r: Rect, c: Color32) {
    let (r, s) = (r.shrink(2.0), Stroke::new(1.8, c));
    p.line_segment([r.left_top(), r.right_bottom()], s);
    p.line_segment([r.right_top(), r.left_bottom()], s);
}

pub(super) fn save_icon(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.8, c);
    let m = r.center();
    p.line_segment([pos2(m.x, r.min.y), pos2(m.x, m.y + 3.0)], s);
    p.line_segment([pos2(m.x, m.y + 3.0), m + vec2(-4.0, -1.0)], s);
    p.line_segment([pos2(m.x, m.y + 3.0), m + vec2(4.0, -1.0)], s);
    p.add(egui::Shape::line(
        vec![
            pos2(r.min.x, m.y + 3.0),
            r.left_bottom(),
            r.right_bottom(),
            pos2(r.max.x, m.y + 3.0),
        ],
        s,
    ));
}

/// Scan corners around text lines.
pub(super) fn ocr_icon(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.6, c);
    for (corner, x, y) in [
        (r.left_top(), 1.0, 1.0),
        (r.right_top(), -1.0, 1.0),
        (r.left_bottom(), 1.0, -1.0),
        (r.right_bottom(), -1.0, -1.0),
    ] {
        p.add(egui::Shape::line(
            vec![
                corner + vec2(4.0 * x, 0.0),
                corner,
                corner + vec2(0.0, 4.0 * y),
            ],
            s,
        ));
    }
    for (y, w) in [(-2.5, 3.5), (0.5, 3.5), (3.5, 1.5)] {
        p.line_segment([r.center() + vec2(-3.5, y), r.center() + vec2(w, y)], s);
    }
}

pub(super) fn copy_icon(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.6, c);
    let size = r.size() * 0.68;
    p.rect_stroke(
        Rect::from_min_size(r.max - size, size),
        2.0,
        s,
        StrokeKind::Middle,
    );
    p.add(egui::Shape::line(
        vec![
            pos2(r.min.x + size.x, r.min.y),
            r.min,
            pos2(r.min.x, r.min.y + size.y),
        ],
        s,
    ));
}

pub(super) fn ruler_icon(p: &Painter, r: Rect, c: Color32) {
    let along = vec2(1., -1.).normalized();
    let across = along.rot90();
    let at = |x: f32, y: f32| r.center() + along * x + across * y;
    let outline = vec![at(-8., -3.5), at(8., -3.5), at(8., 3.5), at(-8., 3.5)];
    p.add(egui::Shape::closed_line(outline, Stroke::new(1.5, c)));
    for i in -2..=2 {
        let x = i as f32 * 2.6;
        let end = if i % 2 == 0 { 0. } else { -1.6 };
        p.line_segment([at(x, -3.5), at(x, end)], Stroke::new(1., c));
    }
}
