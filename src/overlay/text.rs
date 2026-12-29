use super::*;

pub(super) const MIN_WIDTH: f32 = 24.0;
const PAD: f32 = 4.0;

/// Keep the editable string separate from automatic line breaks. Use exactly
/// the same layout for the editor, hit testing and the committed annotation.
fn layout(
    ctx: &egui::Context,
    text: &str,
    font: &FontId,
    color: Color32,
    limit: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font.clone(), color, limit);
    job.keep_trailing_whitespace = true;
    ctx.fonts_mut(|f| f.layout_job(job))
}

fn reflow(block: &mut TextBlock, ctx: &egui::Context, px: f32, width: f32, color: Color32) {
    let font = FontId::proportional(annotate::text_size(width) / px);
    let limit = block.frame.map_or(f32::INFINITY, |f| f.x / px);
    let galley = layout(ctx, &block.text, &font, color, limit);
    block.size = galley.size() * px;
    if let Some(frame) = block.frame {
        block.size.x = frame.x;
        block.size.y = block.size.y.max(frame.y);
        block.wrapped = Some(
            galley
                .rows
                .iter()
                .map(|row| row.text())
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
}

impl TextEntry {
    pub(super) fn bounds(&self, px: f32) -> Rect {
        Rect::from_min_size(self.block.pos, self.block.size).expand(PAD * px)
    }

    pub(super) fn edge_at(&self, p: Pos2, px: f32) -> Option<bool> {
        let r = self.bounds(px);
        if (p.y - r.center().y).abs() > 9. * px {
            return None;
        }
        if (p.x - r.left()).abs() <= 6. * px {
            Some(true)
        } else if (p.x - r.right()).abs() <= 6. * px {
            Some(false)
        } else {
            None
        }
    }
}

impl Overlay {
    pub(super) fn reopen_text(&mut self, i: usize, px: f32) {
        self.doc.checkpoint();
        let shape = self.doc.shapes.remove(i);
        self.selected = None;
        self.color = shape.color;
        self.width = shape.width / px;
        if let Kind::Text(block) = shape.kind {
            self.text = Some(TextEntry {
                block,
                reopened: true,
                first_frame: true,
            });
        }
    }

    pub(super) fn is_text(&self, i: usize) -> bool {
        matches!(self.doc.shapes[i].kind, Kind::Text(..))
    }

    pub(super) fn reflow_selected(&mut self, ctx: &egui::Context, px: f32) {
        if let Some(shape) = self.selected.and_then(|i| self.doc.shapes.get_mut(i))
            && let Kind::Text(block) = &mut shape.kind
            && block.frame.is_some()
            && block.wrapped.is_none()
        {
            reflow(block, ctx, px, shape.width, shape.color);
        }
    }

    pub(super) fn commit_text(&mut self, ctx: &egui::Context, px: f32) {
        if let Some(mut entry) = self.text.take() {
            if matches!(self.drag, Drag::TextBox(_) | Drag::TextEdge(..)) {
                self.drag = Drag::None;
            }
            let width = self.width * px;
            reflow(&mut entry.block, ctx, px, width, self.color);
            let shape = Shape {
                kind: Kind::Text(entry.block),
                color: self.color,
                width,
            };
            if !entry.reopened {
                self.selected = self.doc.push(shape);
            } else if !shape.is_degenerate() {
                self.doc.shapes.push(shape);
                self.selected = Some(self.doc.shapes.len() - 1);
            }
        }
    }

    pub(super) fn text_editor(&mut self, ctx: &egui::Context, xf: Xform) {
        let Some(entry) = &mut self.text else { return };
        let scale = xf.scale;
        let font = FontId::proportional(annotate::text_size(self.width / scale) * scale);
        let color = self.color;
        let pos = xf.pos(entry.block.pos);
        let frame = entry.block.frame.map(|size| size * scale);
        let limit = frame.map_or(f32::INFINITY, |f| f.x);
        let width = frame.map_or_else(
            || (entry.block.size.x * scale).max(MIN_WIDTH) + font.size,
            |f| f.x,
        );
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _: f32| {
            layout(ui.ctx(), text.as_str(), &font, color, limit)
        };
        let resizing = matches!(self.drag, Drag::TextEdge(..));
        egui::Area::new(egui::Id::unique("text-entry"))
            .fixed_pos(pos)
            .movable(false)
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_width(width);
                let id = ui.make_persistent_id("annotation-text");
                // All annotations share a widget. Reset its cursor and undo history
                // once per session, leaving subsequent clicks free to move the caret.
                if std::mem::take(&mut entry.first_frame) {
                    use egui::text::{CCursor, CCursorRange};
                    let mut state = egui::text_edit::TextEditState::default();
                    let end = CCursor::new(entry.block.text.chars().count());
                    state.cursor.set_char_range(Some(CCursorRange::one(end)));
                    state.store(ctx, id);
                }
                ui.memory_mut(|memory| memory.request_focus(id));
                let edit = egui::TextEdit::multiline(&mut entry.block.text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .interactive(!resizing)
                    .desired_rows(1)
                    .desired_width(width)
                    .font(font.clone())
                    .layouter(&mut layouter)
                    .text_color(color);
                let output = edit.show(ui);
                let measured = output.galley.size();
                let size = match frame {
                    Some(f) => vec2(f.x, f.y.max(measured.y)),
                    None => vec2(measured.x.max(MIN_WIDTH), measured.y),
                };
                entry.block.size = size / scale;
                let r = xf.rect(entry.bounds(1. / scale));
                let painter = ui.painter().with_clip_rect(ctx.content_rect());
                painter.rect_stroke(r, 2., Stroke::new(1., ACCENT), StrokeKind::Outside);
                for side in [r.left_center(), r.right_center()] {
                    square(
                        &painter,
                        side,
                        Color32::WHITE,
                        Color32::from_black_alpha(135),
                    );
                }
            });
        if resizing
            || ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| {
                !self.toolbar.contains(p) && entry.edge_at(xf.inverse(p), 1. / scale).is_some()
            })
        {
            ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
    }
}
