//! Measure the contiguous run of similar pixels under the cursor on each axis.
use super::*;
use image::RgbaImage;

pub(crate) struct Ruler {
    pub(super) pinned: Option<Pos2>,
}

impl Overlay {
    pub(crate) fn toggle_ruler(&mut self, ctx: &egui::Context, px: f32) {
        if self.ruler.take().is_some() || self.is_dragging() {
            return;
        }
        if self.selection.is_none() {
            return;
        }
        self.commit_text(ctx, px);
        self.selected = None;
        self.ruler = Some(Ruler { pinned: None });
    }
}

impl Ruler {
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        painter: &Painter,
        xf: Xform,
        pixels: &color::CropPixels,
        toolbar: Rect,
    ) {
        let sel = pixels.crop;
        let hover = ctx
            .input(|i| i.pointer.hover_pos())
            .filter(|p| !toolbar.contains(*p) && xf.rect(sel).contains(*p));
        if let Some(pos) = hover {
            ctx.set_cursor_icon(CursorIcon::Crosshair);
            if ctx.input(|i| i.pointer.primary_clicked()) {
                self.pinned = if self.pinned.is_some() {
                    None
                } else {
                    Some(xf.inverse(pos))
                };
                ctx.request_repaint();
            }
        }
        let Some(at) = self.pinned.or_else(|| hover.map(|p| xf.inverse(p))) else {
            return;
        };
        let Some(result) = pixels.image() else {
            return;
        };
        let Ok(image) = result else {
            painter.text(
                xf.pos(at),
                Align2::CENTER_BOTTOM,
                t("Không thể đo", "Measurement unavailable"),
                FontId::proportional(13.),
                Color32::RED,
            );
            return;
        };
        let local = at - sel.min;
        let x = (local.x as u32).min(image.width() - 1);
        let y = (local.y as u32).min(image.height() - 1);
        let bounds = measure(image, x, y).translate(sel.min.to_vec2());
        let r = xf.rect(bounds);
        let center = xf.pos(sel.min + vec2(x as f32 + 0.5, y as f32 + 0.5));
        let color = if self.pinned.is_some() {
            Color32::from_rgb(255, 195, 35)
        } else {
            Color32::from_rgb(255, 57, 109)
        };
        let line = |a: Pos2, b: Pos2| {
            let cap = (b - a).normalized().rot90() * 4.;
            for stroke in [
                Stroke::new(3., Color32::from_black_alpha(155)),
                Stroke::new(1.5, color),
            ] {
                for segment in [[a, b], [a - cap, a + cap], [b - cap, b + cap]] {
                    painter.line_segment(segment, stroke);
                }
            }
        };
        line(pos2(r.left(), center.y), pos2(r.right(), center.y));
        line(pos2(center.x, r.top()), pos2(center.x, r.bottom()));
        // Keep both values together even when the gap is just one pixel wide.
        let label = format!("{:.0} × {:.0} px", bounds.width(), bounds.height());
        let text = painter.layout_no_wrap(label, FontId::proportional(13.), Color32::WHITE);
        let size = text.size() + vec2(16., 8.);
        let screen = ctx.content_rect().shrink(4.);
        let mut badge = Rect::NOTHING;
        for offset in [
            vec2(14., -size.y - 14.),
            vec2(-size.x - 14., -size.y - 14.),
            vec2(14., 14.),
            vec2(-size.x - 14., 14.),
        ] {
            badge = Rect::from_min_size(center + offset, size);
            if screen.contains_rect(badge) && !toolbar.intersects(badge) {
                break;
            }
        }
        let pos = badge
            .min
            .clamp(screen.min, (screen.max - size).max(screen.min));
        let badge = Rect::from_min_size(pos, size);
        painter.rect_filled(badge, 5., Color32::from_rgb(28, 28, 32));
        painter.rect_stroke(badge, 5., Stroke::new(1., color), StrokeKind::Inside);
        painter.galley(pos + vec2(8., 4.), text, Color32::WHITE);
    }
}

// Compare against the seed, not the preceding pixel, to avoid drifting across
// a soft edge. The far bounds are exclusive so a one-pixel gap measures 1.
fn measure(image: &RgbaImage, x: u32, y: u32) -> Rect {
    let seed = image.get_pixel(x, y);
    let same = |x, y| {
        let p = image.get_pixel(x, y);
        (0..3).all(|c| seed[c].abs_diff(p[c]) <= 8)
    };
    let (mut left, mut right, mut top, mut bottom) = (x, x + 1, y, y + 1);
    while left > 0 && same(left - 1, y) {
        left -= 1;
    }
    while right < image.width() && same(right, y) {
        right += 1;
    }
    while top > 0 && same(x, top - 1) {
        top -= 1;
    }
    while bottom < image.height() && same(x, bottom) {
        bottom += 1;
    }
    Rect::from_min_max(
        pos2(left as f32, top as f32),
        pos2(right as f32, bottom as f32),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn finds_both_gaps_even_when_the_edges_are_different_colors() {
        let image = RgbaImage::from_fn(70, 50, |x, y| {
            let v = match (x, y) {
                (0..=9, _) => 0,
                (34.., _) => 220,
                (_, 0..=4) => 90,
                (_, 21..) => 140,
                (23, _) => 251,
                _ => 255,
            };
            Rgba([v, v, v, 255])
        });
        assert_eq!(
            measure(&image, 18, 8),
            Rect::from_min_max(pos2(10., 5.), pos2(34., 21.))
        );
    }

    #[test]
    fn counts_single_pixels_and_stops_at_the_crop_edges() {
        let mut image = RgbaImage::from_pixel(10, 7, Rgba([240, 240, 240, 255]));
        image.put_pixel(0, 0, Rgba([240, 0, 240, 255]));
        assert_eq!(measure(&image, 0, 0).size(), vec2(1., 1.));
        assert_eq!(measure(&image, 9, 6).size(), vec2(10., 7.));
    }
}
