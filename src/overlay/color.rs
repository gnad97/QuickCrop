//! Source pixels shared by the color picker and the ruler.
use super::*;
use image::RgbaImage;
use std::sync::mpsc;
use std::time::Duration;

type Pixels = Result<RgbaImage, String>;

enum Source {
    Empty,
    Pending(mpsc::Receiver<Pixels>),
    Ready(Pixels),
}

pub(super) struct CropPixels {
    pub(super) crop: Rect,
    source: Source,
}

impl CropPixels {
    pub(super) fn image(&self) -> Option<&Pixels> {
        match &self.source {
            Source::Ready(result) => Some(result),
            _ => None,
        }
    }

    fn sample(&self, point: Pos2) -> Option<[u8; 3]> {
        let local = point - self.crop.min;
        if local.x < 0. || local.y < 0. {
            return None;
        }
        let image = self.image()?.as_ref().ok()?;
        let [r, g, b, _] = image.get_pixel_checked(local.x as u32, local.y as u32)?.0;
        Some([r, g, b])
    }
}

impl Overlay {
    // Dropping the receiver discards any late readback from an earlier crop.
    pub(crate) fn request_pixels(&mut self) -> Option<(Rect, mpsc::Sender<Pixels>)> {
        let pixels = self.pixels.as_mut()?;
        if !matches!(pixels.source, Source::Empty) {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        pixels.source = Source::Pending(rx);
        Some((pixels.crop, tx))
    }

    pub(super) fn update_pixels(&mut self, ctx: &egui::Context, sel: Rect) {
        let crop = sel
            .round()
            .intersect(Rect::from_min_size(Pos2::ZERO, self.size));
        if self.parked || matches!(self.drag, Drag::Resize(..) | Drag::MoveSelection(_)) {
            return;
        }
        if self.pixels.as_ref().is_none_or(|p| p.crop != crop) {
            self.pixels = Some(CropPixels {
                crop,
                source: Source::Empty,
            });
        }
        if let Some(pixels) = &mut self.pixels
            && let Source::Pending(rx) = &pixels.source
        {
            match rx.try_recv() {
                Ok(result) => pixels.source = Source::Ready(result),
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(5))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    pixels.source = Source::Ready(Err("readback failed".into()))
                }
            }
        }
    }

    pub(super) fn hover_color(&self, ctx: &egui::Context, xf: Xform) -> Option<[u8; 3]> {
        if self.parked || self.is_dragging() {
            return None;
        }
        let pos = ctx.input(|i| i.pointer.hover_pos())?;
        if self.toolbar.contains(pos) {
            return None;
        }
        self.pixels.as_ref()?.sample(xf.inverse(pos))
    }
}

pub(crate) fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}
