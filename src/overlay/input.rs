use super::selection::{handle_at, resize_cursor};
use super::*;

impl Overlay {
    // A drag holds indices into the current shape list only.
    fn cancel_shape_drag(&mut self) {
        if matches!(self.drag, Drag::MoveShape(..) | Drag::Grip(..)) {
            self.drag = Drag::None;
        }
        self.grabbed = None;
        self.resizing = None;
    }

    pub(super) fn history(&mut self, step: fn(&mut Document)) {
        self.cancel_shape_drag();
        self.selected = None;
        step(&mut self.doc);
    }

    /// Set the size, in points, for new shapes and for `target` if there is one.
    pub(super) fn set_size(&mut self, target: Option<usize>, size: f32, px: f32) {
        self.width = size.clamp(*WIDTH_RANGE.start(), *WIDTH_RANGE.end());
        let Some(i) = target else { return };
        if self.resizing != Some((i, self.doc.steps())) {
            self.doc.checkpoint();
            self.resizing = Some((i, self.doc.steps()));
        }
        self.doc.shapes[i].set_width(self.width * px);
    }

    /// Grow or shrink `target` from its own size, or the size of the next shape.
    pub(super) fn scale_size(&mut self, target: Option<usize>, factor: f32, px: f32) {
        let size = target.map_or(self.width, |i| self.doc.shapes[i].width / px);
        self.set_size(target, size * factor, px);
    }

    fn number_at(&self, p: Pos2) -> Option<usize> {
        let is_number = |s: &Shape| matches!(s.kind, Kind::Number(..));
        self.doc
            .shapes
            .iter()
            .rposition(|s| is_number(s) && s.hit(p, 0.0))
    }

    pub(super) fn set_tool(&mut self, ctx: &egui::Context, tool: Tool, px: f32) {
        self.commit_text(ctx, px);
        self.selected = None;
        self.ruler = None;
        self.tool = tool;
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context, px: f32) -> Option<Action> {
        let typing = self.text.is_some();
        let hit = |mods, key| ctx.input_mut(|i| i.consume_key(mods, key));
        // Escape must still work if a modifier from the opening shortcut is down.
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.ruler.take().is_some() {
                return None;
            }
            if typing {
                self.commit_text(ctx, px);
                return None;
            }
            return Some(if self.editing {
                Action::Copy
            } else {
                Action::Cancel
            });
        }
        if !self.editing {
            if hit(Modifiers::NONE, Key::Enter) {
                self.edit(Rect::from_min_size(Pos2::ZERO, self.size));
            }
            return None;
        }
        if hit(Modifiers::COMMAND, Key::S) {
            return Some(Action::Save);
        }
        if typing {
            return None;
        }
        if hit(Modifiers::NONE, Key::M) {
            self.toggle_ruler(ctx, px);
            return None;
        }
        // egui-winit turns Cmd/Ctrl+C into a dedicated copy event.
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
            || hit(Modifiers::NONE, Key::Enter)
        {
            return Some(Action::Copy);
        }
        if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || hit(Modifiers::COMMAND, Key::Y) {
            self.history(Document::redo);
        } else if hit(Modifiers::COMMAND, Key::Z) {
            self.history(Document::undo);
        }
        if (hit(Modifiers::NONE, Key::Backspace) || hit(Modifiers::NONE, Key::Delete))
            && let Some(i) = self.selected.take()
        {
            self.cancel_shape_drag();
            self.doc.checkpoint();
            self.doc.shapes.remove(i);
        }
        if hit(Modifiers::NONE, Key::C) {
            return Some(Action::Ocr);
        }
        for (key, factor) in [
            (Key::OpenBracket, 1.0 / SIZE_STEP),
            (Key::Minus, 1.0 / SIZE_STEP),
            (Key::CloseBracket, SIZE_STEP),
            (Key::Equals, SIZE_STEP),
            (Key::Plus, SIZE_STEP),
        ] {
            if hit(Modifiers::NONE, key) {
                self.scale_size(self.selected, factor, px);
            }
        }
        // consume_key permits extra Shift/Alt. Match exactly so B and Shift+B
        // stay distinct regardless of the order of the buttons.
        let tool = ctx.input(|i| {
            i.events.iter().rev().find_map(|event| {
                let egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } = event
                else {
                    return None;
                };
                TOOLS
                    .iter()
                    .find(|button| {
                        button.keys.iter().any(|shortcut| {
                            *key == shortcut.logical_key
                                && modifiers.matches_exact(shortcut.modifiers)
                        })
                    })
                    .map(|button| button.tool)
            })
        });
        if let Some(tool) = tool {
            self.set_tool(ctx, tool, px);
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
        }
        None
    }

    pub(super) fn pointer(&mut self, ctx: &egui::Context, xf: Xform, px: f32) {
        // A complete gesture can arrive between two redraws. Keep both endpoints
        // and intermediate moves (especially pen strokes) in event order.
        let (events, pos, shift) = ctx.input(|i| {
            let events = i
                .events
                .iter()
                .filter_map(|event| match *event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        ..
                    } => Some((pos, Some(pressed))),
                    egui::Event::PointerMoved(pos) => Some((pos, None)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            (events, i.pointer.latest_pos(), i.modifiers.shift)
        });
        for (at, button) in events {
            let over_toolbar = self.editing && self.toolbar.contains(at);
            let p = xf.inverse(at);
            match button {
                Some(true) if !over_toolbar => {
                    self.resizing = None;
                    self.press(ctx, at, p, xf, px);
                }
                Some(true) => {}
                Some(false) => {
                    self.drag_to(p, shift, px);
                    self.release(px);
                    if !over_toolbar
                        && ctx.input(|i| {
                            i.pointer
                                .button_double_clicked(egui::PointerButton::Primary)
                        })
                        && let Some(i) = self.selected
                        && self.is_text(i)
                    {
                        self.reopen_text(i, px);
                    }
                }
                None => self.drag_to(p, shift, px),
            }
        }
        let Some(screen_pos) = pos else { return };
        let over_toolbar = self.editing && self.toolbar.contains(screen_pos);
        let p = xf.inverse(screen_pos);

        let scroll = ctx.input(|i| i.smooth_scroll_delta().y);
        if self.editing && scroll != 0.0 && !over_toolbar && self.drag == Drag::None {
            let target = match self.tool {
                Tool::Number => self.number_at(p),
                _ => self.selected,
            };
            self.scale_size(target, (scroll * 0.006).exp(), px);
        }
    }

    // Hit-test handles and existing shapes in the same order for hover and press.
    fn target_at(&self, pos: Pos2, xf: Xform, px: f32) -> Drag {
        if let Some((i, grip)) = self.grip_at(pos, xf) {
            return Drag::Grip(i, grip, false);
        }
        if let Some(sel) = self.selection
            && let Some((x, y)) = handle_at(xf.rect(sel), pos)
        {
            return Drag::Resize(x, y);
        }
        let p = xf.inverse(pos);
        if let Some(i) = self.shape_at(p, px) {
            return Drag::MoveShape(i, p, false);
        }
        Drag::None
    }

    /// Keep the cursor tied to a drag until release, even over another handle.
    pub(super) fn cursor_and_hover(
        &self,
        pos: Pos2,
        xf: Xform,
        px: f32,
    ) -> (CursorIcon, Option<usize>) {
        let target = match self.drag {
            Drag::None if !self.editing => return (CursorIcon::Crosshair, None),
            Drag::None if self.toolbar.contains(pos) => return (CursorIcon::Default, None),
            Drag::None if self.text.is_some() => return (CursorIcon::Text, None),
            Drag::None => self.target_at(pos, xf, px),
            drag => drag,
        };
        let icon = match target {
            Drag::Resize(x, y) => resize_cursor(x, y),
            Drag::Grip(i, grip, _) => match self.doc.shapes[i].kind {
                Kind::Arrow(..) | Kind::Line(..) => CursorIcon::Crosshair,
                Kind::Text(..) if grip != 0 => CursorIcon::ResizeHorizontal,
                Kind::Number(..) | Kind::Text(..) => CursorIcon::ResizeNwSe,
                _ => {
                    let (x, y) = annotate::EDGES[grip];
                    resize_cursor(x, y)
                }
            },
            Drag::MoveSelection(_) => CursorIcon::Move,
            Drag::MoveShape(i, ..) => {
                let halo = (self.drag == Drag::None && self.selected != Some(i)).then_some(i);
                return (CursorIcon::Move, halo);
            }
            Drag::TextEdge(..) => CursorIcon::ResizeHorizontal,
            Drag::TextBox(_) | Drag::Draw(_) | Drag::Select(_) => CursorIcon::Crosshair,
            Drag::None => {
                let p = xf.inverse(pos);
                if !self.selection.is_some_and(|sel| sel.contains(p)) {
                    return (CursorIcon::Default, None);
                }
                match self.tool {
                    Tool::Move => CursorIcon::Move,
                    Tool::Text => CursorIcon::Text,
                    Tool::Number => CursorIcon::Crosshair,
                    _ => {
                        // A click without a stroke can still select the shape below.
                        let halo = self.doc.shapes.iter().rposition(|s| s.hit(p, 5.0 * px));
                        return (
                            CursorIcon::Crosshair,
                            halo.filter(|i| self.selected != Some(*i)),
                        );
                    }
                }
            }
        };
        (icon, None)
    }

    fn press(&mut self, ctx: &egui::Context, screen_pos: Pos2, p: Pos2, xf: Xform, px: f32) {
        if !self.editing {
            self.drag = Drag::Select(p);
            return;
        }
        if let Some(entry) = &self.text {
            if let Some(left) = entry.edge_at(p, px) {
                let rect = Rect::from_min_size(entry.block.pos, entry.block.size);
                let offset = p.x - if left { rect.left() } else { rect.right() };
                self.drag = Drag::TextEdge(rect, left, offset);
            } else if !entry.bounds(px).expand(2. * px).contains(p) {
                self.commit_text(ctx, px);
            }
            return;
        }
        let Some(sel) = self.selection else { return };
        self.drag = self.target_at(screen_pos, xf, px);
        match self.drag {
            Drag::Grip(i, ..) => self.grabbed = Some(self.doc.shapes[i].clone()),
            Drag::MoveShape(i, ..) => self.selected = Some(i),
            _ => {}
        }
        if self.drag != Drag::None {
            return;
        }
        if !sel.contains(p) {
            self.selected = None;
            return;
        }
        self.selected = None;
        let width = self.width * px;
        match self.tool {
            Tool::Move => self.drag = Drag::MoveSelection(p),
            Tool::Text => {
                self.drag = Drag::TextBox(p);
                self.text = Some(TextEntry {
                    block: TextBlock {
                        pos: p,
                        ..Default::default()
                    },
                    reopened: false,
                    first_frame: true,
                })
            }
            Tool::Number => {
                let kind = Kind::Number(p, self.doc.next_number());
                self.selected = self.doc.push(Shape {
                    kind,
                    color: self.color,
                    width,
                });
            }
            _ => self.drag = Drag::Draw(p),
        }
    }

    pub(super) fn drag_to(&mut self, p: Pos2, shift: bool, px: f32) {
        match self.drag {
            Drag::None => {}
            Drag::TextBox(start) => {
                let (Some(entry), Some(sel)) = (&mut self.text, self.selection) else {
                    return;
                };
                let end = p.clamp(sel.min, sel.max);
                let r = Rect::from_two_pos(start, end);
                if r.width() >= 4. * px {
                    let width = r.width().max(text::MIN_WIDTH * px).min(sel.width());
                    entry.block.pos = pos2(r.left().min(sel.right() - width), r.top());
                    entry.block.frame = Some(vec2(width, r.height()));
                } else {
                    entry.block.pos = start;
                    entry.block.frame = None;
                }
            }
            Drag::TextEdge(original, left, offset) => {
                let Some(entry) = &mut self.text else { return };
                entry.block.pos = original.min;
                entry.block.size = original.size();
                let x = p.x - offset;
                entry.block.resize_side(left, x, text::MIN_WIDTH * px);
            }
            Drag::Select(start) => {
                self.selection = (start.distance(p) > 3.0 * px).then(|| span(start, p, self.size));
            }
            Drag::Resize(x, y) => {
                let Some(mut r) = self.selection else { return };
                let min = 8.0 * px;
                let p = p.clamp(Pos2::ZERO, self.size.to_pos2()).round();
                match x {
                    -1 => r.min.x = p.x.min(r.max.x - min),
                    1 => r.max.x = p.x.max(r.min.x + min),
                    _ => {}
                }
                match y {
                    -1 => r.min.y = p.y.min(r.max.y - min),
                    1 => r.max.y = p.y.max(r.min.y + min),
                    _ => {}
                }
                self.selection = Some(r);
            }
            Drag::MoveSelection(from) => {
                let Some(r) = self.selection else { return };
                let min = (r.min + (p - from))
                    .clamp(Pos2::ZERO, (self.size - r.size()).to_pos2())
                    .round();
                self.selection = Some(Rect::from_min_size(min, r.size()));
                self.drag = Drag::MoveSelection(from + (min - r.min));
            }
            Drag::MoveShape(i, from, moved) => {
                if p == from || (!moved && p.distance(from) < 2.0 * px) {
                    return;
                }
                if !moved {
                    self.doc.checkpoint();
                }
                let Some(shape) = self.doc.shapes.get_mut(i) else {
                    return self.cancel_shape_drag();
                };
                shape.translate(p - from);
                self.drag = Drag::MoveShape(i, p, true);
            }
            Drag::Grip(i, grip, moved) => {
                let Some(original) = &self.grabbed else {
                    return;
                };
                let from = original.grips()[grip];
                if !moved && p.distance(from) < 2.0 * px {
                    return;
                }
                let mut to = p;
                if shift && let Kind::Line(a, b) | Kind::Arrow(a, b) = original.kind {
                    to = constrain(Tool::Line, if grip == 0 { b } else { a }, p);
                }
                if let Kind::Text(block) = &original.kind {
                    let min = text::MIN_WIDTH * px;
                    match grip {
                        1 => to.x = to.x.min(block.pos.x + block.size.x - min),
                        2 => to.x = to.x.max(block.pos.x + min),
                        _ => {}
                    }
                }
                let widths = (*WIDTH_RANGE.start() * px, *WIDTH_RANGE.end() * px);
                let shape = original.with_grip_at(grip, to, widths);
                if !moved {
                    self.doc.checkpoint();
                }
                if matches!(shape.kind, Kind::Number(..)) {
                    self.width = shape.width / px; // The next number matches.
                }
                let Some(target) = self.doc.shapes.get_mut(i) else {
                    return self.cancel_shape_drag();
                };
                *target = shape;
                self.drag = Drag::Grip(i, grip, true);
            }
            Drag::Draw(start) => {
                let end = if shift {
                    constrain(self.tool, start, p)
                } else {
                    p
                };
                let rect = Rect::from_two_pos(start, end);
                let kind = match self.tool {
                    Tool::Rect => Kind::Rect(rect),
                    Tool::Ellipse => Kind::Ellipse(rect),
                    Tool::Highlight => Kind::Highlight(rect),
                    Tool::Blur => Kind::Blur(rect),
                    Tool::Line => Kind::Line(start, end),
                    Tool::Arrow => Kind::Arrow(start, end),
                    Tool::Pen => {
                        let mut points = match self.draft.take() {
                            Some(Shape {
                                kind: Kind::Pen(points),
                                ..
                            }) => points,
                            _ => vec![start],
                        };
                        if points.last().is_some_and(|last| last.distance(p) > px) {
                            points.push(p);
                        }
                        Kind::Pen(points)
                    }
                    Tool::Move | Tool::Text | Tool::Number => return,
                };
                self.draft = Some(Shape {
                    kind,
                    color: self.color,
                    width: self.width * px,
                });
            }
        }
    }

    pub(super) fn release(&mut self, px: f32) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Select(_) => {
                let dragged = self
                    .selection
                    .take()
                    .filter(|r| r.width() >= 4.0 * px && r.height() >= 4.0 * px);
                // A stray click captures nothing; keep waiting for a drag.
                if let Some(sel) = dragged {
                    self.edit(sel);
                }
            }
            Drag::Draw(start) => {
                // A click without a drag selects what is under it instead.
                self.selected = self
                    .draft
                    .take()
                    .and_then(|s| self.doc.push(s))
                    .or_else(|| {
                        let shapes = &self.doc.shapes;
                        shapes.iter().rposition(|s| s.hit(start, 5.0 * px))
                    });
            }
            Drag::MoveShape(i, _, false) if self.tool == Tool::Text && self.is_text(i) => {
                self.reopen_text(i, px);
            }
            _ => {}
        }
    }
}
fn constrain(tool: Tool, a: Pos2, b: Pos2) -> Pos2 {
    let d = b - a;
    match tool {
        Tool::Line | Tool::Arrow => {
            let step = std::f32::consts::FRAC_PI_4;
            a + Vec2::angled((d.angle() / step).round() * step) * d.length()
        }
        Tool::Rect | Tool::Ellipse => {
            let side = d.x.abs().max(d.y.abs());
            a + vec2(side.copysign(d.x), side.copysign(d.y))
        }
        _ => b,
    }
}
