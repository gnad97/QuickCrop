//! Region selection and the annotation toolbar. Platform independent.

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, Modifiers, Painter, Pos2, Rect, Sense, Stroke,
    StrokeKind, TextureId, Vec2, pos2, vec2,
};

use crate::annotate::{self, Blurred, Document, Kind, Shape, Xform};
use crate::lang::t;

const ACCENT: Color32 = Color32::from_rgb(0, 122, 255);
const COLORS: [Color32; 6] = [
    Color32::from_rgb(255, 59, 48),
    Color32::from_rgb(255, 204, 0),
    Color32::from_rgb(52, 199, 89),
    ACCENT,
    Color32::WHITE,
    Color32::from_gray(20),
];
const WIDTHS: [f32; 3] = [2.0, 4.0, 7.0];
const WIDTH_RANGE: std::ops::RangeInclusive<f32> = 1.2..=20.0;
/// Size change of one press of the - and + controls.
const SIZE_STEP: f32 = 1.15;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Move,
    Rect,
    Ellipse,
    Arrow,
    Line,
    Pen,
    Highlight,
    Text,
    Number,
    Blur,
}

/// Tool, key and name in Vietnamese and English.
const TOOLS: [(Tool, Key, (&str, &str)); 10] = [
    (Tool::Move, Key::V, ("Di chuyển (V)", "Move (V)")),
    (Tool::Rect, Key::R, ("Khung (R)", "Rectangle (R)")),
    (Tool::Ellipse, Key::O, ("Elip (O)", "Ellipse (O)")),
    (Tool::Arrow, Key::A, ("Mũi tên (A)", "Arrow (A)")),
    (Tool::Line, Key::L, ("Đường thẳng (L)", "Line (L)")),
    (Tool::Pen, Key::P, ("Bút (P)", "Pen (P)")),
    (Tool::Highlight, Key::H, ("Tô sáng (H)", "Highlight (H)")),
    (Tool::Text, Key::T, ("Chữ (T)", "Text (T)")),
    (Tool::Number, Key::N, ("Đánh số (N)", "Number (N)")),
    (Tool::Blur, Key::B, ("Che mờ (B)", "Blur (B)")),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Copy,
    Save,
    /// Recognize the text in the selection and copy it.
    Ocr,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    None,
    /// Drawing the initial selection from this corner.
    Select(Pos2),
    /// Moving the edges given by -1/0/1 per axis.
    Resize(i8, i8),
    MoveSelection(Pos2),
    MoveShape(usize, Pos2, bool),
    /// Dragging a grip of a shape: shape, grip, and whether it has moved yet.
    Grip(usize, usize, bool),
    Draw(Pos2),
}

struct TextEntry {
    pos: Pos2,
    text: String,
    /// Editing existing text, whose undo step was already recorded.
    reopened: bool,
}

/// A selection on its way to another display, in points.
pub struct Carried {
    size: Vec2,
    /// From the selection's corner to the pointer holding it.
    grab: Vec2,
    tool: (Tool, bool),
    color: Color32,
    width: f32,
}

pub struct Overlay {
    image: TextureId,
    blurred: Blurred,
    size: Vec2,
    pub selection: Option<Rect>,
    editing: bool,
    /// Another display has the selection; this one only waits for it to come over.
    parked: bool,
    /// The image is not the screen itself, see `edit_framed`.
    framed: bool,
    pub tool: Tool,
    /// The user picked the tool, rather than it being the one active after cropping.
    tool_picked: bool,
    color: Color32,
    width: f32,
    drag: Drag,
    draft: Option<Shape>,
    selected: Option<usize>,
    /// The shape as it was when its grip was grabbed.
    grabbed: Option<Shape>,
    /// Shape being resized and the undo step holding its original size, so that
    /// a run of small size changes is undone at once.
    resizing: Option<(usize, usize)>,
    text: Option<TextEntry>,
    toolbar: Rect,
    pub doc: Document,
    /// Recognize text as soon as a region is picked, skipping the editor.
    pub ocr_only: bool,
}

/// Selection spanned by two corners, clamped to the image and snapped to whole pixels.
pub fn span(a: Pos2, b: Pos2, size: Vec2) -> Rect {
    let r = Rect::from_two_pos(a, b).intersect(Rect::from_min_size(Pos2::ZERO, size));
    Rect::from_min_max(r.min.floor(), r.max.ceil())
}

impl Overlay {
    pub fn new(image: TextureId, blurred: Blurred, size: Vec2) -> Self {
        Self {
            image,
            blurred,
            size,
            selection: None,
            editing: false,
            parked: false,
            framed: false,
            tool: Tool::Move,
            tool_picked: false,
            color: COLORS[0],
            width: WIDTHS[1],
            drag: Drag::None,
            draft: None,
            selected: None,
            grabbed: None,
            resizing: None,
            text: None,
            toolbar: Rect::NOTHING,
            doc: Document::default(),
            ocr_only: false,
        }
    }

    /// Edit an image that is not a capture of this screen: shown whole, in the middle.
    pub fn edit_framed(&mut self) {
        self.framed = true;
        self.edit_everything();
    }

    /// Where the image goes on the screen.
    fn placement(&self, screen: Rect, pixels_per_point: f32) -> Xform {
        if !self.framed {
            return Xform {
                scale: screen.width() / self.size.x,
                offset: Vec2::ZERO,
            };
        }
        // Room for the size label above and the toolbar below.
        let area = Rect::from_min_max(
            screen.min + vec2(40.0, 70.0),
            screen.max - vec2(40.0, 110.0),
        );
        let fit = (area.size() / self.size).min_elem();
        // Actual size if it fits, on whole pixels to stay sharp.
        let scale = fit.min(1.0 / pixels_per_point);
        let corner = area.center().to_vec2() - self.size * scale / 2.0;
        let offset = (corner * pixels_per_point).round() / pixels_per_point;
        Xform { scale, offset }
    }

    pub fn edit_everything(&mut self) {
        self.edit(Rect::from_min_size(Pos2::ZERO, self.size));
    }

    pub fn is_editing(&self) -> bool {
        self.editing
    }

    pub fn is_parked(&self) -> bool {
        self.parked
    }

    pub fn park(&mut self) {
        self.parked = true;
    }

    /// Whether the whole selection is being dragged.
    pub fn is_moving_selection(&self) -> bool {
        matches!(self.drag, Drag::MoveSelection(_))
    }

    /// Let go of the selection being moved, so another display can take it. Drawings
    /// stay with the picture they were made on. `px` is the image pixels per point.
    pub fn give_selection(&mut self, px: f32) -> Option<Carried> {
        let Drag::MoveSelection(held) = self.drag else {
            return None;
        };
        let selection = self.selection.take()?;
        self.drag = Drag::None;
        self.selected = None;
        self.editing = false;
        self.parked = true;
        Some(Carried {
            size: selection.size() / px,
            grab: (held - selection.min) / px,
            tool: (self.tool, self.tool_picked),
            color: self.color,
            width: self.width,
        })
    }

    /// Continue moving a selection from another display, held at `pointer` (in points).
    pub fn take_selection(&mut self, carried: Carried, pointer: Pos2, px: f32) {
        let size = (carried.size * px).round().min(self.size);
        let held = (pointer.to_vec2() * px).to_pos2();
        let limit = (self.size - size).to_pos2();
        let min = (held - carried.grab * px).clamp(Pos2::ZERO, limit).round();
        self.selection = Some(Rect::from_min_size(min, size));
        self.drag = Drag::MoveSelection(held);
        self.editing = true;
        self.parked = false;
        (self.tool, self.tool_picked) = carried.tool;
        self.color = carried.color;
        self.width = carried.width;
    }

    /// Move the selection taken over with the pointer, whose button was pressed on
    /// another display.
    pub fn carry_to(&mut self, pointer: Pos2, px: f32) {
        self.drag_to((pointer.to_vec2() * px).to_pos2(), false, px);
    }

    pub fn drop_carried(&mut self, px: f32) {
        self.release(px);
    }

    pub fn is_dragging(&self) -> bool {
        self.drag != Drag::None
    }

    /// Jump straight to editing a region.
    pub fn edit(&mut self, selection: Rect) {
        self.selection = Some(selection);
        self.editing = true;
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ctx.content_rect();
        let xf = self.placement(screen, ctx.pixels_per_point());
        let px = 1.0 / xf.scale;

        let mut action = None;
        if !self.parked {
            action = self.shortcuts(&ctx, px);
            self.pointer(&ctx, xf, px);
        }
        if self.ocr_only && self.editing {
            return Some(Action::Ocr);
        }

        let painter = ui.painter().clone();
        if self.framed {
            painter.rect_filled(screen, 0.0, Color32::from_gray(52));
        }
        let unit = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        painter.image(
            self.image,
            xf.rect(Rect::from_min_size(Pos2::ZERO, self.size)),
            unit,
            Color32::WHITE,
        );

        if let Some(sel) = self.selection {
            let clipped = painter.with_clip_rect(xf.rect(sel));
            let hovered = self.hovered(&ctx, xf, px);
            for (i, shape) in self.doc.shapes.iter().enumerate() {
                if hovered == Some(i) {
                    annotate::draw_halo(&clipped, shape, xf, ACCENT.gamma_multiply(0.55));
                }
                annotate::draw(&clipped, shape, xf, self.blurred);
            }
            if let Some(draft) = &self.draft {
                annotate::draw(&clipped, draft, xf, self.blurred);
            }
        }
        self.number_preview(&ctx, &painter, xf);
        dim_around(&painter, screen, self.selection.map(|r| xf.rect(r)));
        if let Some(r) = self.selection {
            painter.rect_stroke(
                xf.rect(r),
                0.0,
                Stroke::new(1.5, ACCENT),
                StrokeKind::Outside,
            );
            size_label(&painter, screen, xf.rect(r), r.size());
        }
        if !self.editing {
            self.hint(&painter, screen);
        }
        if self.editing
            && let Some(sel) = self.selection
        {
            for (_, _, p) in handles(xf.rect(sel)) {
                square(&painter, p, Color32::WHITE, ACCENT);
            }
            self.draw_grips(&painter, xf);
            self.text_editor(&ctx, xf);
            action = self.toolbar(&ctx, screen, xf.rect(sel), px).or(action);
        }
        if matches!(action, Some(Action::Copy | Action::Save)) {
            self.commit_text(&ctx, px);
        }
        action
    }

    /// Outline the selected shape and show the points that reshape it.
    fn draw_grips(&self, painter: &Painter, xf: Xform) {
        let Some(shape) = self.selected.and_then(|i| self.doc.shapes.get(i)) else {
            return;
        };
        if !matches!(
            shape.kind,
            Kind::Rect(_) | Kind::Line(..) | Kind::Arrow(..) | Kind::Number(..)
        ) {
            let outline = Stroke::new(1.0, ACCENT);
            painter.rect_stroke(xf.rect(shape.bounds()), 0.0, outline, StrokeKind::Middle);
        }
        for grip in shape.grips() {
            square(painter, xf.pos(grip), ACCENT, Color32::WHITE);
        }
    }

    /// The shape that a click at the pointer would select.
    fn hovered(&self, ctx: &egui::Context, xf: Xform, px: f32) -> Option<usize> {
        let pos = ctx.input(|i| i.pointer.hover_pos())?;
        let idle = self.editing && self.drag == Drag::None && self.text.is_none();
        if !idle || self.toolbar.contains(pos) || self.grip_at(pos, xf).is_some() {
            return None;
        }
        let p = xf.inverse(pos);
        // These two place something on a click instead of selecting what is below.
        let places = matches!(self.tool, Tool::Text | Tool::Number);
        let below = || self.doc.shapes.iter().rposition(|s| s.hit(p, 5.0 * px));
        self.shape_at(p, px)
            .or_else(|| if places { None } else { below() })
            .filter(|i| self.selected != Some(*i))
    }

    fn grip_at(&self, screen_pos: Pos2, xf: Xform) -> Option<(usize, usize)> {
        let i = self.selected?;
        let grips = self.doc.shapes.get(i)?.grips();
        let near = |g: &Pos2| xf.pos(*g).distance(screen_pos) <= 9.0;
        // Later grips win, so a tiny arrow is grabbed by its head.
        grips.iter().rposition(near).map(|grip| (i, grip))
    }

    /// The shape a press at `p` picks up, whatever tool is active.
    fn shape_at(&self, p: Pos2, px: f32) -> Option<usize> {
        let hit = |i: &usize| self.doc.shapes[*i].hit(p, 5.0 * px);
        let pickable = |i: &usize| match (self.tool, &self.doc.shapes[*i].kind) {
            (Tool::Move, _) => true,
            // Handwriting often starts on an earlier stroke; a click still selects.
            (Tool::Pen, _) => false,
            // Things get drawn on top of these; a click still selects them.
            (_, Kind::Highlight(_) | Kind::Blur(_)) => false,
            _ => true,
        };
        self.selected.filter(hit).or_else(|| {
            (0..self.doc.shapes.len())
                .rev()
                .find(|i| pickable(i) && hit(i))
        })
    }

    /// Put existing text back into the editor.
    fn reopen_text(&mut self, i: usize, px: f32) {
        self.doc.checkpoint();
        let shape = self.doc.shapes.remove(i);
        self.selected = None;
        self.color = shape.color;
        self.width = shape.width / px;
        if let Kind::Text(pos, text, _) = shape.kind {
            self.text = Some(TextEntry {
                pos,
                text,
                reopened: true,
            });
        }
    }

    /// Select a shape, showing its grips.
    pub fn select(&mut self, i: usize) {
        self.selected = Some(i);
    }

    fn is_text(&self, i: usize) -> bool {
        matches!(self.doc.shapes[i].kind, Kind::Text(..))
    }

    /// Say what can be done, until the drag starts.
    fn hint(&self, painter: &Painter, screen: Rect) {
        if self.drag != Drag::None || self.parked {
            return;
        }
        let hint = t(
            "Kéo để chọn vùng  ·  Enter: cả màn hình  ·  Esc: huỷ",
            "Drag to select  ·  Enter: full screen  ·  Esc: cancel",
        );
        let galley =
            painter.layout_no_wrap(hint.into(), FontId::proportional(13.0), Color32::WHITE);
        let center = pos2(screen.center().x, screen.max.y - 60.0);
        let text = Rect::from_center_size(center, galley.size());
        painter.rect_filled(
            text.expand2(vec2(14.0, 8.0)),
            10.0,
            Color32::from_black_alpha(190),
        );
        painter.galley(text.min, galley, Color32::WHITE);
    }

    /// Show where and how large the next number will be.
    fn number_preview(&self, ctx: &egui::Context, painter: &Painter, xf: Xform) {
        let (Some(sel), Some(pos)) = (self.selection, ctx.input(|i| i.pointer.hover_pos())) else {
            return;
        };
        let p = xf.inverse(pos);
        if !self.editing
            || self.tool != Tool::Number
            || self.drag != Drag::None
            || !sel.contains(p)
            || self.toolbar.contains(pos)
            || self.shape_at(p, 1.0 / xf.scale).is_some()
            || self.grip_at(pos, xf).is_some()
        {
            return;
        }
        let mut painter = painter.with_clip_rect(xf.rect(sel));
        painter.set_opacity(0.45);
        let shape = Shape {
            kind: Kind::Number(p, self.doc.next_number()),
            color: self.color,
            width: self.width / xf.scale,
        };
        annotate::draw(&painter, &shape, xf, self.blurred);
    }

    fn history(&mut self, step: fn(&mut Document)) {
        self.selected = None;
        self.resizing = None;
        step(&mut self.doc);
    }

    /// Set the size, in points, for new shapes and for `target` if there is one.
    fn set_size(&mut self, target: Option<usize>, size: f32, px: f32) {
        self.width = size.clamp(*WIDTH_RANGE.start(), *WIDTH_RANGE.end());
        let Some(i) = target else { return };
        if self.resizing != Some((i, self.doc.steps())) {
            self.doc.checkpoint();
            self.resizing = Some((i, self.doc.steps()));
        }
        self.doc.shapes[i].set_width(self.width * px);
    }

    /// Grow or shrink `target` from its own size, or the size of the next shape.
    fn scale_size(&mut self, target: Option<usize>, factor: f32, px: f32) {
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

    fn set_tool(&mut self, ctx: &egui::Context, tool: Tool, px: f32) {
        self.commit_text(ctx, px);
        self.selected = None;
        self.tool = tool;
        self.tool_picked = true;
    }

    fn shortcuts(&mut self, ctx: &egui::Context, px: f32) -> Option<Action> {
        let typing = self.text.is_some();
        let hit = |mods, key| ctx.input_mut(|i| i.consume_key(mods, key));
        if hit(Modifiers::NONE, Key::Escape) {
            if typing {
                self.commit_text(ctx, px);
                return None;
            }
            // Once a region is chosen, leaving keeps the result; the close button discards it.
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
        for (tool, key, _) in TOOLS {
            if hit(Modifiers::NONE, key) {
                self.set_tool(ctx, tool, px);
                // The same key press must not end up as the first typed letter.
                ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
            }
        }
        None
    }

    fn pointer(&mut self, ctx: &egui::Context, xf: Xform, px: f32) {
        let (pos, pressed, down, released, shift) = ctx.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.modifiers.shift,
            )
        });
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

        if pressed && !over_toolbar {
            self.resizing = None;
            self.press(ctx, screen_pos, p, xf, px);
        } else if down || released {
            // Also on release: the pointer may have moved since the last frame.
            self.drag_to(p, shift, px);
        }
        if released {
            self.release(px);
            let double = ctx.input(|i| {
                i.pointer
                    .button_double_clicked(egui::PointerButton::Primary)
            });
            if double
                && !over_toolbar
                && let Some(i) = self.selected
                && self.is_text(i)
            {
                self.reopen_text(i, px);
            }
        }

        let resize = self
            .selection
            .filter(|_| self.editing)
            .and_then(|s| handle_at(xf.rect(s), screen_pos))
            .filter(|_| self.grip_at(screen_pos, xf).is_none());
        // The crosshair is only for picking the region. Annotations do not change the
        // cursor either; an outline marks them instead.
        let icon = match (self.drag, resize) {
            _ if over_toolbar => CursorIcon::Default,
            (Drag::Resize(x, y), _) | (Drag::None, Some((x, y))) => resize_cursor(x, y),
            _ if self.editing && self.tool == Tool::Move && self.tool_picked => CursorIcon::Move,
            _ if self.editing => CursorIcon::Default,
            _ => CursorIcon::Crosshair,
        };
        ctx.set_cursor_icon(icon);
    }

    fn press(&mut self, ctx: &egui::Context, screen_pos: Pos2, p: Pos2, xf: Xform, px: f32) {
        if !self.editing {
            self.drag = Drag::Select(p);
            return;
        }
        if self.text.is_some() {
            let size = self.text_extent(ctx, px);
            let entry = self.text.as_ref().unwrap();
            if !Rect::from_min_size(entry.pos, size)
                .expand(6.0 * px)
                .contains(p)
            {
                self.commit_text(ctx, px);
            }
            return;
        }
        let Some(sel) = self.selection else { return };
        if let Some((i, grip)) = self.grip_at(screen_pos, xf) {
            self.grabbed = Some(self.doc.shapes[i].clone());
            self.drag = Drag::Grip(i, grip, false);
            return;
        }
        if let Some((x, y)) = handle_at(xf.rect(sel), screen_pos) {
            self.drag = Drag::Resize(x, y);
            return;
        }
        if let Some(i) = self.shape_at(p, px) {
            self.selected = Some(i);
            self.drag = Drag::MoveShape(i, p, false);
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
                self.text = Some(TextEntry {
                    pos: p,
                    text: String::new(),
                    reopened: false,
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

    fn drag_to(&mut self, p: Pos2, shift: bool, px: f32) {
        match self.drag {
            Drag::None => {}
            Drag::Select(start) => {
                if start.distance(p) > 3.0 * px {
                    self.selection = Some(span(start, p, self.size));
                }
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
                self.doc.shapes[i].translate(p - from);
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
                let widths = (*WIDTH_RANGE.start() * px, *WIDTH_RANGE.end() * px);
                let shape = original.with_grip_at(grip, to, widths);
                if !moved {
                    self.doc.checkpoint();
                }
                if matches!(shape.kind, Kind::Number(..)) {
                    self.width = shape.width / px; // The next number matches.
                }
                self.doc.shapes[i] = shape;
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

    fn release(&mut self, px: f32) {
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

    fn text_extent(&self, ctx: &egui::Context, px: f32) -> Vec2 {
        let Some(entry) = &self.text else {
            return Vec2::ZERO;
        };
        let font = FontId::proportional(annotate::text_size(self.width * px) / px);
        let text = entry.text.clone();
        ctx.fonts_mut(|f| f.layout_no_wrap(text, font, self.color).size()) * px
    }

    fn commit_text(&mut self, ctx: &egui::Context, px: f32) {
        let size = self.text_extent(ctx, px);
        if let Some(entry) = self.text.take() {
            let kind = Kind::Text(entry.pos, entry.text, size);
            let shape = Shape {
                kind,
                color: self.color,
                width: self.width * px,
            };
            if !entry.reopened {
                self.selected = self.doc.push(shape);
            } else if !shape.is_degenerate() {
                self.doc.shapes.push(shape);
                self.selected = Some(self.doc.shapes.len() - 1);
            }
        }
    }

    fn text_editor(&mut self, ctx: &egui::Context, xf: Xform) {
        let px = 1.0 / xf.scale;
        let extent = self.text_extent(ctx, px) * xf.scale;
        let (color, font) = (
            self.color,
            FontId::proportional(annotate::text_size(self.width * px) * xf.scale),
        );
        let Some(entry) = &mut self.text else { return };
        let pos = xf.pos(entry.pos);
        egui::Area::new(egui::Id::unique("text-entry"))
            .fixed_pos(pos)
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                let width = extent.x.max(20.0) + font.size;
                let frame = Rect::from_min_size(pos, vec2(width, extent.y.max(font.size * 1.2)))
                    .expand(3.0);
                ui.painter()
                    .rect_stroke(frame, 2.0, Stroke::new(1.0, ACCENT), StrokeKind::Outside);
                let edit = egui::TextEdit::multiline(&mut entry.text)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .desired_rows(1)
                    .desired_width(width)
                    .font(font)
                    .text_color(color);
                ui.add(edit).request_focus();
            });
    }

    fn toolbar(&mut self, ctx: &egui::Context, screen: Rect, sel: Rect, px: f32) -> Option<Action> {
        let mut action = None;
        let size = if self.toolbar.is_positive() {
            self.toolbar.size()
        } else {
            vec2(462.0, 71.0)
        };
        let mut y = sel.max.y + 10.0;
        if y + size.y > screen.max.y - 6.0 {
            y = sel.min.y - size.y - 10.0;
        }
        if y < screen.min.y + 6.0 {
            y = sel.max.y - size.y - 10.0; // No room outside: sit inside the selection.
        }
        let x = (sel.max.x - size.x).clamp(6.0, (screen.max.x - size.x - 6.0).max(6.0));

        let response = egui::Area::new(egui::Id::unique("toolbar"))
            .order(egui::Order::Foreground)
            .fade_in(false)
            .fixed_pos(pos2(x, y))
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(38, 38, 42))
                    .stroke(Stroke::new(1.0, Color32::from_gray(75)))
                    .corner_radius(10)
                    .inner_margin(5)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(2.0, 3.0);
                        // Row 1: what to draw. Row 2: how it looks, and what to do with it.
                        ui.horizontal(|ui| {
                            for (tool, _, (vi, en)) in TOOLS {
                                let tip = t(vi, en);
                                if button(ui, self.tool == tool, true, tip, |p, r, c| {
                                    tool_icon(p, r, c, tool)
                                }) {
                                    self.set_tool(ctx, tool, px);
                                }
                            }
                            gap(ui);
                            if button(
                                ui,
                                false,
                                self.doc.can_undo(),
                                t("Hoàn tác (⌘Z)", "Undo (⌘Z)"),
                                |p, r, c| history_icon(p, r, c, 1.0),
                            ) {
                                self.history(Document::undo);
                            }
                            if button(
                                ui,
                                false,
                                self.doc.can_redo(),
                                t("Làm lại (⇧⌘Z)", "Redo (⇧⌘Z)"),
                                |p, r, c| history_icon(p, r, c, -1.0),
                            ) {
                                self.history(Document::redo);
                            }
                            gap(ui);
                            if button(
                                ui,
                                false,
                                true,
                                t(
                                    "Nhận dạng và chép chữ - OCR (C)",
                                    "Recognize and copy text - OCR (C)",
                                ),
                                ocr_icon,
                            ) {
                                action = Some(Action::Ocr);
                            }
                            if button(
                                ui,
                                false,
                                true,
                                t("Huỷ, không sao chép", "Close without copying"),
                                close_icon,
                            ) {
                                action = Some(Action::Cancel);
                            }
                        });
                        ui.horizontal(|ui| {
                            for color in COLORS {
                                if button(
                                    ui,
                                    self.color == color,
                                    true,
                                    t("Màu", "Color"),
                                    |p, r, _| {
                                        p.circle(
                                            r.center(),
                                            7.0,
                                            color,
                                            Stroke::new(1.0, Color32::from_gray(150)),
                                        );
                                    },
                                ) {
                                    self.color = color;
                                    if let Some(i) = self.selected {
                                        self.doc.checkpoint();
                                        self.doc.shapes[i].color = color;
                                    }
                                }
                            }
                            gap(ui);
                            for width in WIDTHS {
                                if button(
                                    ui,
                                    self.width == width,
                                    true,
                                    t("Độ dày / cỡ chữ", "Thickness / text size"),
                                    |p, r, c| {
                                        p.circle_filled(r.center(), width * 0.7 + 1.0, c);
                                    },
                                ) {
                                    self.set_size(self.selected, width, px);
                                }
                            }
                            for (sign, factor, tip) in [
                                (
                                    "−",
                                    1.0 / SIZE_STEP,
                                    t("Nhỏ hơn ([ hoặc lăn chuột)", "Smaller ([ or scroll)"),
                                ),
                                (
                                    "+",
                                    SIZE_STEP,
                                    t("Lớn hơn (] hoặc lăn chuột)", "Larger (] or scroll)"),
                                ),
                            ] {
                                if button(ui, false, true, tip, |p, r, c| {
                                    p.text(
                                        r.center(),
                                        Align2::CENTER_CENTER,
                                        sign,
                                        FontId::proportional(20.0),
                                        c,
                                    );
                                }) {
                                    self.scale_size(self.selected, factor, px);
                                }
                            }
                            // One button narrower than row 1: pad so both rows end together.
                            ui.add_space(28.0);
                            gap(ui);
                            if button(ui, false, true, t("Lưu (⌘S)", "Save (⌘S)"), save_icon) {
                                action = Some(Action::Save);
                            }
                            if button(
                                ui,
                                true,
                                true,
                                t("Sao chép (⌘C / Enter / Esc)", "Copy (⌘C / Enter / Esc)"),
                                copy_icon,
                            ) {
                                action = Some(Action::Copy);
                            }
                        });
                    });
            });
        self.toolbar = response.response.rect;
        action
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

/// A small square drag handle.
fn square(painter: &Painter, center: Pos2, fill: Color32, border: Color32) {
    let r = Rect::from_center_size(center, Vec2::splat(6.0));
    painter.rect(r, 0.0, fill, Stroke::new(1.0, border), StrokeKind::Outside);
}

fn dim_around(painter: &Painter, screen: Rect, hole: Option<Rect>) {
    // Darker once there is a region to stand out from. Without one the shade never
    // changes, so a display that is not used does not flicker.
    let shade = Color32::from_black_alpha(if hole.is_some() { 145 } else { 90 });
    let Some(h) = hole.map(|h| h.intersect(screen)) else {
        painter.rect_filled(screen, 0.0, shade);
        return;
    };
    for r in [
        Rect::from_min_max(screen.min, pos2(screen.max.x, h.min.y)),
        Rect::from_min_max(pos2(screen.min.x, h.max.y), screen.max),
        Rect::from_min_max(pos2(screen.min.x, h.min.y), pos2(h.min.x, h.max.y)),
        Rect::from_min_max(pos2(h.max.x, h.min.y), pos2(screen.max.x, h.max.y)),
    ] {
        if r.is_positive() {
            painter.rect_filled(r, 0.0, shade);
        }
    }
}

fn size_label(painter: &Painter, screen: Rect, r: Rect, size: Vec2) {
    let text = format!("{} × {}", size.x.round(), size.y.round());
    let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), Color32::WHITE);
    let y = if r.min.y - 26.0 > screen.min.y {
        r.min.y - 26.0
    } else {
        r.min.y + 6.0
    };
    let bg = Rect::from_min_size(
        pos2(r.min.x.max(screen.min.x + 4.0), y),
        galley.size() + vec2(12.0, 6.0),
    );
    painter.rect_filled(bg, 4.0, Color32::from_black_alpha(190));
    painter.galley(bg.min + vec2(6.0, 3.0), galley, Color32::WHITE);
}

fn handles(r: Rect) -> impl Iterator<Item = (i8, i8, Pos2)> {
    (-1..=1).flat_map(move |y| {
        (-1..=1).filter(move |x| (*x, y) != (0, 0)).map(move |x| {
            (
                x,
                y,
                r.center() + vec2(x as f32 * r.width() / 2.0, y as f32 * r.height() / 2.0),
            )
        })
    })
}

fn handle_at(r: Rect, p: Pos2) -> Option<(i8, i8)> {
    handles(r)
        .find(|(_, _, h)| h.distance(p) <= 8.0)
        .map(|(x, y, _)| (x, y))
}

fn resize_cursor(x: i8, y: i8) -> CursorIcon {
    match (x, y) {
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (a, b) if a == b => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}

fn gap(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 28.0), Sense::hover());
    ui.painter().vline(
        r.center().x,
        r.shrink(5.0).y_range(),
        Stroke::new(1.0, Color32::from_gray(80)),
    );
}

fn button(
    ui: &mut egui::Ui,
    active: bool,
    enabled: bool,
    tip: &str,
    icon: impl FnOnce(&Painter, Rect, Color32),
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (r, response) = ui.allocate_exact_size(vec2(28.0, 28.0), sense);
    let fill = match (active, response.hovered() && enabled) {
        (true, _) => ACCENT,
        (_, true) => Color32::from_gray(70),
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(r, 6.0, fill);
    let color = if enabled {
        Color32::from_gray(240)
    } else {
        Color32::from_gray(100)
    };
    icon(ui.painter(), r.shrink(7.0), color);
    response.on_hover_text(tip).clicked()
}

fn tool_icon(p: &Painter, r: Rect, c: Color32, tool: Tool) {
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
            let wave = (0..=16).map(|i| {
                let t = i as f32 / 16.0;
                pos2(
                    r.min.x + t * r.width(),
                    r.center().y - (t * std::f32::consts::TAU).sin() * r.height() * 0.4,
                )
            });
            p.add(egui::Shape::line(wave.collect(), s));
        }
        Tool::Highlight => {
            p.rect_filled(
                r.shrink2(vec2(0.0, 2.0)),
                1.0,
                Color32::from_rgb(190, 150, 0),
            );
            glyph("A", 12.0, c);
        }
        Tool::Text => glyph("T", 18.0, c),
        Tool::Number => {
            p.circle_filled(r.center(), 8.0, c);
            glyph("1", 12.0, Color32::from_gray(30));
        }
        Tool::Blur => {
            let cell = r.width() / 4.0;
            for i in 0..16 {
                let (x, y) = (i % 4, i / 4);
                if (x + y) % 2 == 0 {
                    let min = r.min + vec2(x as f32, y as f32) * cell;
                    p.rect_filled(Rect::from_min_size(min, Vec2::splat(cell)), 0.0, c);
                }
            }
        }
    }
}

/// Curved arrow; `flip` is 1 for undo and -1 for redo.
fn history_icon(p: &Painter, r: Rect, c: Color32, flip: f32) {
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

fn close_icon(p: &Painter, r: Rect, c: Color32) {
    let (r, s) = (r.shrink(2.0), Stroke::new(1.8, c));
    p.line_segment([r.left_top(), r.right_bottom()], s);
    p.line_segment([r.right_top(), r.left_bottom()], s);
}

fn save_icon(p: &Painter, r: Rect, c: Color32) {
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
fn ocr_icon(p: &Painter, r: Rect, c: Color32) {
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

fn copy_icon(p: &Painter, r: Rect, c: Color32) {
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

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Vec2 = Vec2::new(200.0, 100.0);

    fn overlay() -> Overlay {
        let id = TextureId::User(0);
        Overlay::new(
            id,
            Blurred {
                texture: id,
                covers: SIZE,
            },
            SIZE,
        )
    }

    #[test]
    fn selection_is_the_same_from_all_four_corners() {
        let want = Rect::from_min_max(pos2(10.0, 20.0), pos2(60.0, 80.0));
        let (l, t, r, b) = (10.0, 20.0, 60.0, 80.0);
        for (a, z) in [
            ((l, t), (r, b)),
            ((r, b), (l, t)),
            ((r, t), (l, b)),
            ((l, b), (r, t)),
        ] {
            assert_eq!(span(a.into(), z.into(), SIZE), want);
        }
    }

    #[test]
    fn selection_is_clamped_to_the_image() {
        let r = span(pos2(-50.0, 30.4), pos2(999.0, 999.0), SIZE);
        assert_eq!(r, Rect::from_min_max(pos2(0.0, 30.0), pos2(200.0, 100.0)));
    }

    #[test]
    fn a_click_without_a_drag_captures_nothing() {
        let mut o = overlay();
        o.drag = Drag::Select(pos2(20.0, 20.0));
        o.release(1.0);
        assert!(o.selection.is_none() && !o.editing);
    }

    #[test]
    fn resizing_and_moving_stay_inside_the_image() {
        let mut o = overlay();
        o.edit(Rect::from_min_max(pos2(50.0, 20.0), pos2(100.0, 60.0)));
        o.drag = Drag::Resize(1, 1);
        o.drag_to(pos2(500.0, 10.0), false, 1.0);
        assert_eq!(o.selection.unwrap().max, pos2(200.0, 28.0));
        o.drag = Drag::MoveSelection(pos2(100.0, 25.0));
        o.drag_to(pos2(-900.0, -900.0), false, 1.0);
        assert_eq!(o.selection.unwrap().min, Pos2::ZERO);
        assert_eq!(o.selection.unwrap().size(), vec2(150.0, 8.0));
    }

    #[test]
    fn moving_a_shape_is_one_undo_step() {
        let mut o = overlay();
        o.doc.push(Shape {
            kind: Kind::Number(pos2(20.0, 20.0), 1),
            color: ACCENT,
            width: 4.0,
        });
        o.drag = Drag::MoveShape(0, pos2(20.0, 20.0), false);
        o.drag_to(pos2(30.0, 20.0), false, 1.0);
        o.drag_to(pos2(40.0, 25.0), false, 1.0);
        assert_eq!(o.doc.shapes[0].kind, Kind::Number(pos2(40.0, 25.0), 1));
        o.doc.undo();
        assert_eq!(o.doc.shapes[0].kind, Kind::Number(pos2(20.0, 20.0), 1));
    }

    /// Drives the overlay with raw input, the way the window does.
    struct Driver {
        ctx: egui::Context,
        overlay: Overlay,
        cursor: CursorIcon,
    }

    impl Driver {
        fn new() -> Self {
            let size = vec2(1600.0, 1000.0); // 2 px per point
            let id = TextureId::User(0);
            let blurred = Blurred {
                texture: id,
                covers: size,
            };
            Self {
                ctx: egui::Context::default(),
                overlay: Overlay::new(id, blurred, size),
                cursor: CursorIcon::Default,
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> Option<Action> {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 500.0))),
                events,
                ..Default::default()
            };
            let mut action = None;
            let mut output = self
                .ctx
                .run_ui(input, |ui| action = self.overlay.ui(ui).or(action));
            output.textures_delta.clear();
            self.cursor = output.platform_output.cursor_icon;
            action
        }

        fn button(&mut self, pos: Pos2, pressed: bool) -> Option<Action> {
            let button = egui::PointerButton::Primary;
            let click = egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![egui::Event::PointerMoved(pos), click])
        }

        fn drag(&mut self, from: Pos2, to: Pos2) -> Option<Action> {
            self.button(from, true);
            self.frame(vec![egui::Event::PointerMoved(to)]);
            self.button(to, false)
        }

        fn key(&mut self, key: Key, modifiers: Modifiers, text: &str) -> Option<Action> {
            let mut events = vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }];
            if !text.is_empty() {
                events.push(egui::Event::Text(text.into()));
            }
            self.frame(events)
        }
    }

    #[test]
    fn select_annotate_type_undo_and_copy() {
        let mut d = Driver::new();
        d.drag(pos2(100.0, 100.0), pos2(700.0, 400.0));
        assert_eq!(
            d.overlay.selection,
            Some(Rect::from_min_max(pos2(200.0, 200.0), pos2(1400.0, 800.0)))
        );

        d.key(Key::R, Modifiers::NONE, "r");
        d.drag(pos2(150.0, 150.0), pos2(250.0, 200.0));
        let drawn = Rect::from_min_max(pos2(300.0, 300.0), pos2(500.0, 400.0));
        assert_eq!(d.overlay.doc.shapes[0].kind, Kind::Rect(drawn));

        d.key(Key::T, Modifiers::NONE, "t");
        d.button(pos2(300.0, 300.0), true);
        d.button(pos2(300.0, 300.0), false);
        // Letters that are shortcuts elsewhere must be typed, not run.
        assert_eq!(d.key(Key::C, Modifiers::NONE, "c"), None);
        d.frame(vec![egui::Event::Text("hữ".into())]);
        assert_eq!(
            d.key(Key::Escape, Modifiers::NONE, ""),
            None,
            "Esc ends typing, not the capture"
        );
        assert!(
            matches!(&d.overlay.doc.shapes[1].kind, Kind::Text(_, t, size) if t == "chữ" && size.x > 0.0)
        );

        d.key(Key::Z, Modifiers::COMMAND, "");
        assert_eq!(d.overlay.doc.shapes.len(), 1);
        d.key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT, "");
        assert_eq!(d.overlay.doc.shapes.len(), 2);

        assert_eq!(d.key(Key::S, Modifiers::COMMAND, ""), Some(Action::Save));
        assert_eq!(d.frame(vec![egui::Event::Copy]), Some(Action::Copy));
        assert_eq!(d.key(Key::C, Modifiers::NONE, "c"), Some(Action::Ocr));
        assert_eq!(d.key(Key::Escape, Modifiers::NONE, ""), Some(Action::Copy));
        assert_eq!(
            Driver::new().key(Key::Escape, Modifiers::NONE, ""),
            Some(Action::Cancel),
            "nothing selected yet, so nothing to copy"
        );
    }

    #[test]
    fn numbers_can_be_resized() {
        let mut d = Driver::new();
        d.drag(pos2(100.0, 100.0), pos2(700.0, 300.0));
        d.key(Key::N, Modifiers::NONE, "n");
        let click = |d: &mut Driver, p: Pos2| {
            d.button(p, true);
            d.button(p, false);
        };
        let (first, second) = (pos2(200.0, 200.0), pos2(400.0, 200.0));
        click(&mut d, first);
        let start = d.overlay.doc.shapes[0].width;
        for _ in 0..3 {
            d.key(Key::CloseBracket, Modifiers::NONE, "]");
        }
        let grown = d.overlay.doc.shapes[0].width;
        assert!(grown > start * 1.4, "{start} -> {grown}");

        // The next number keeps the new size; clicking a number selects it.
        click(&mut d, second);
        assert_eq!(d.overlay.doc.shapes[1].width, grown);
        click(&mut d, second);
        assert_eq!(d.overlay.doc.shapes.len(), 2);

        // Scrolling over the first one changes only that one.
        d.frame(vec![
            egui::Event::PointerMoved(first),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -60.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ]);
        for _ in 0..20 {
            d.frame(vec![]);
        }
        assert!(d.overlay.doc.shapes[0].width < grown);
        assert_eq!(d.overlay.doc.shapes[1].width, grown);

        // Each run of size changes is a single undo step.
        d.key(Key::Z, Modifiers::COMMAND, "");
        assert_eq!(d.overlay.doc.shapes[0].width, grown);
        d.key(Key::Z, Modifiers::COMMAND, "");
        assert_eq!(d.overlay.doc.shapes.len(), 1);
        d.key(Key::Z, Modifiers::COMMAND, "");
        assert_eq!(d.overlay.doc.shapes[0].width, start);
    }

    #[test]
    fn arrows_can_be_reshaped_moved_and_reselected() {
        let mut d = Driver::new(); // 2 px per point
        d.drag(pos2(50.0, 50.0), pos2(750.0, 450.0));
        d.key(Key::A, Modifiers::NONE, "a");
        d.drag(pos2(100.0, 100.0), pos2(200.0, 100.0));
        let arrow = |d: &Driver| d.overlay.doc.shapes[0].kind.clone();

        // Freshly drawn, so its head can be pulled elsewhere right away.
        d.drag(pos2(200.0, 100.0), pos2(300.0, 200.0));
        assert_eq!(
            arrow(&d),
            Kind::Arrow(pos2(200.0, 200.0), pos2(600.0, 400.0))
        );
        d.drag(pos2(100.0, 100.0), pos2(100.0, 200.0));
        assert_eq!(
            arrow(&d),
            Kind::Arrow(pos2(200.0, 400.0), pos2(600.0, 400.0))
        );
        // Dragging the body moves all of it.
        d.drag(pos2(200.0, 200.0), pos2(200.0, 250.0));
        assert_eq!(
            arrow(&d),
            Kind::Arrow(pos2(200.0, 500.0), pos2(600.0, 500.0))
        );
        assert_eq!(d.overlay.doc.shapes.len(), 1);

        // Drawing elsewhere starts a new arrow; clicking the first selects it again.
        d.drag(pos2(400.0, 300.0), pos2(500.0, 300.0));
        assert_eq!(
            (d.overlay.doc.shapes.len(), d.overlay.selected),
            (2, Some(1))
        );
        d.button(pos2(200.0, 250.0), true);
        d.button(pos2(200.0, 250.0), false);
        assert_eq!(
            (d.overlay.doc.shapes.len(), d.overlay.selected),
            (2, Some(0))
        );
        let width = d.overlay.doc.shapes[0].width;
        d.key(Key::CloseBracket, Modifiers::NONE, "]");
        assert!(d.overlay.doc.shapes[0].width > width);

        // Resize, second arrow, move, tail and head are one undo step each.
        for _ in 0..5 {
            d.key(Key::Z, Modifiers::COMMAND, "");
        }
        assert_eq!(
            arrow(&d),
            Kind::Arrow(pos2(200.0, 200.0), pos2(400.0, 200.0))
        );
    }

    #[test]
    fn any_element_can_be_picked_up_with_any_tool() {
        let shapes = crate::annotate::samples(1600.0, 1000.0);
        for (tool, _, _) in TOOLS {
            for (i, shape) in shapes.iter().enumerate() {
                if matches!(shape.kind, Kind::Text(..)) {
                    continue; // Not measured in the samples; covered below.
                }
                let mut d = Driver::new();
                d.overlay
                    .edit(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0)));
                d.overlay.doc.push(shape.clone());
                d.overlay.tool = tool;
                let on = match &shape.kind {
                    Kind::Rect(r) => pos2(r.left() + 60.0, r.top()),
                    Kind::Ellipse(r) => r.center_top(),
                    Kind::Line(a, b) | Kind::Arrow(a, b) => a.lerp(*b, 0.5),
                    Kind::Pen(points) => points[20],
                    Kind::Number(c, _) => *c,
                    _ => shape.bounds().center(),
                };
                let on = (on.to_vec2() / 2.0).to_pos2();
                d.button(on, true);
                d.button(on, false);
                let places = matches!(tool, Tool::Text | Tool::Number);
                if places && matches!(shape.kind, Kind::Highlight(_) | Kind::Blur(_)) {
                    continue; // Labels go on top of these.
                }
                assert_eq!(d.overlay.selected, Some(0), "{tool:?} on sample {i}");
                assert_eq!(d.overlay.doc.shapes.len(), 1, "{tool:?} on sample {i}");
            }
        }
    }

    #[test]
    fn crosshair_gives_way_to_the_normal_cursor_after_cropping() {
        let mut d = Driver::new();
        let cursor = |d: &mut Driver, pos: Pos2| {
            d.frame(vec![egui::Event::PointerMoved(pos)]);
            d.cursor
        };
        assert_eq!(cursor(&mut d, pos2(200.0, 200.0)), CursorIcon::Crosshair);
        d.drag(pos2(50.0, 50.0), pos2(750.0, 450.0));
        assert_eq!(cursor(&mut d, pos2(200.0, 200.0)), CursorIcon::Default);
        for (tool, key, _) in TOOLS {
            d.key(key, Modifiers::NONE, "");
            assert_eq!(d.overlay.tool, tool);
            let want = match tool {
                Tool::Move => CursorIcon::Move,
                _ => CursorIcon::Default,
            };
            assert_eq!(cursor(&mut d, pos2(200.0, 200.0)), want);
        }
        assert_eq!(cursor(&mut d, pos2(50.0, 50.0)), CursorIcon::ResizeNwSe);
    }

    #[test]
    fn hovering_marks_what_a_click_selects() {
        let mut d = Driver::new();
        d.drag(pos2(50.0, 50.0), pos2(750.0, 450.0));
        d.key(Key::A, Modifiers::NONE, "a");
        d.drag(pos2(100.0, 100.0), pos2(300.0, 100.0));
        d.drag(pos2(100.0, 200.0), pos2(300.0, 200.0));
        let xf = Xform {
            scale: 0.5,
            offset: Vec2::ZERO,
        };
        let mut hover = |y: f32| {
            d.frame(vec![egui::Event::PointerMoved(pos2(200.0, y))]);
            d.overlay.hovered(&d.ctx, xf, 2.0)
        };
        assert_eq!(hover(100.0), Some(0));
        assert_eq!(hover(150.0), None, "nothing there");
        assert_eq!(hover(200.0), None, "already selected");
    }

    #[test]
    fn text_can_be_reopened() {
        let mut d = Driver::new();
        d.drag(pos2(50.0, 50.0), pos2(750.0, 450.0));
        d.key(Key::T, Modifiers::NONE, "t");
        let p = pos2(200.0, 200.0);
        d.button(p, true);
        d.button(p, false);
        d.frame(vec![egui::Event::Text("một".into())]);
        d.key(Key::Escape, Modifiers::NONE, "");
        let inside = p + vec2(5.0, 8.0);
        d.button(inside, true);
        d.button(inside, false);
        assert!(d.overlay.text.is_some() && d.overlay.doc.shapes.is_empty());
        d.frame(vec![]);
        d.key(Key::Escape, Modifiers::NONE, "");
        assert!(matches!(&d.overlay.doc.shapes[0].kind, Kind::Text(_, t, _) if t == "một"));
    }

    #[test]
    fn toolbar_clicks_do_not_draw() {
        let mut d = Driver::new();
        d.drag(pos2(100.0, 100.0), pos2(700.0, 300.0));
        d.key(Key::N, Modifiers::NONE, "n");
        d.frame(vec![]);
        let undo_free = d.overlay.doc.shapes.len();
        let copy = d.overlay.toolbar.max - vec2(20.0, 20.0);
        d.button(copy, true);
        assert_eq!(d.button(copy, false), Some(Action::Copy));
        assert_eq!(d.overlay.doc.shapes.len(), undo_free);
    }

    #[test]
    fn framed_images_fit_and_map_to_their_own_pixels() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 500.0));
        for size in [
            vec2(300.0, 200.0),
            vec2(4000.0, 900.0),
            vec2(500.0, 9000.0),
            vec2(1.0, 1.0),
        ] {
            let id = TextureId::User(0);
            let mut o = Overlay::new(
                id,
                Blurred {
                    texture: id,
                    covers: size,
                },
                size,
            );
            o.edit_framed();
            let xf = o.placement(screen, 2.0);
            let shown = xf.rect(Rect::from_min_size(Pos2::ZERO, size));
            assert!(screen.contains_rect(shown), "{size} is shown at {shown}");
            assert!(xf.scale <= 0.5, "never enlarged");
        }

        // Drawing on it ends up in image pixels: 300 x 200 at half size, centered.
        let mut d = Driver::new();
        let size = vec2(300.0, 200.0);
        d.overlay.size = size;
        d.overlay.edit_framed();
        let xf = d.overlay.placement(screen, d.ctx.pixels_per_point());
        d.frame(vec![]); // The first frame only measures the toolbar.
        d.key(Key::R, Modifiers::NONE, "r");
        let (a, b) = (pos2(50.0, 40.0), pos2(200.0, 150.0));
        d.drag(xf.pos(a), xf.pos(b));
        assert_eq!(
            d.overlay.doc.shapes[0].kind,
            Kind::Rect(Rect::from_min_max(a, b))
        );
        assert_eq!(d.key(Key::Escape, Modifiers::NONE, ""), Some(Action::Copy));
        assert_eq!(
            d.overlay.selection,
            Some(Rect::from_min_size(Pos2::ZERO, size))
        );
    }

    #[test]
    fn a_fast_flick_selects_up_to_where_the_button_was_released() {
        let mut d = Driver::new();
        assert!(!d.overlay.is_dragging());
        d.button(pos2(100.0, 100.0), true);
        assert!(d.overlay.is_dragging() && !d.overlay.is_editing());
        d.button(pos2(300.0, 200.0), false); // No frame in between.
        assert!(!d.overlay.is_dragging() && d.overlay.is_editing());
        let want = Rect::from_min_max(pos2(200.0, 200.0), pos2(600.0, 400.0));
        assert_eq!(d.overlay.selection, Some(want));
    }

    #[test]
    fn a_selection_can_move_to_another_display_and_back() {
        let mut a = Driver::new(); // 2 px per point
        let mut b = Driver::new();
        b.overlay.size = vec2(800.0, 500.0); // 1 px per point
        b.overlay.park();
        a.drag(pos2(100.0, 100.0), pos2(300.0, 200.0));
        a.key(Key::R, Modifiers::NONE, "r");
        a.drag(pos2(120.0, 120.0), pos2(150.0, 140.0));
        a.key(Key::V, Modifiers::NONE, "v");
        a.button(pos2(250.0, 180.0), true); // 150, 80 points into the selection.
        a.frame(vec![egui::Event::PointerMoved(pos2(260.0, 180.0))]);
        assert!(a.overlay.is_moving_selection());

        let carried = a.overlay.give_selection(2.0).unwrap();
        assert!(a.overlay.is_parked() && !a.overlay.is_editing());
        b.overlay.take_selection(carried, pos2(400.0, 300.0), 1.0);
        let at = |x: f32, y: f32| Some(Rect::from_min_size(pos2(x, y), vec2(200.0, 100.0)));
        assert_eq!(
            b.overlay.selection,
            at(250.0, 220.0),
            "same size, held at the same spot"
        );
        // Frames of the new display do not see the button, and must not end the move.
        b.frame(vec![]);
        b.overlay.carry_to(pos2(410.0, 290.0), 1.0);
        b.frame(vec![]);
        assert_eq!(b.overlay.selection, at(260.0, 210.0));
        b.overlay.carry_to(pos2(0.0, 0.0), 1.0);
        assert_eq!(b.overlay.selection, at(0.0, 0.0), "kept on the display");
        assert!(
            b.overlay.doc.shapes.is_empty(),
            "drawings stay with their picture"
        );

        // Esc on the parked display must not throw everything away.
        assert_eq!(a.key(Key::Escape, Modifiers::NONE, ""), None);

        let carried = b.overlay.give_selection(1.0).unwrap();
        a.overlay.take_selection(carried, pos2(300.0, 300.0), 2.0);
        a.overlay.drop_carried(2.0);
        assert!(a.overlay.is_editing() && !a.overlay.is_dragging());
        assert_eq!(a.overlay.selection.unwrap().size(), vec2(400.0, 200.0));
        assert_eq!(a.overlay.doc.shapes.len(), 1, "and are there again");
        assert_eq!(a.key(Key::Escape, Modifiers::NONE, ""), Some(Action::Copy));
    }

    #[test]
    fn a_large_selection_shrinks_to_fit_a_smaller_display() {
        let mut a = Driver::new();
        a.drag(pos2(0.0, 0.0), pos2(790.0, 490.0));
        a.button(pos2(700.0, 400.0), true);
        a.frame(vec![egui::Event::PointerMoved(pos2(702.0, 402.0))]);
        let carried = a.overlay.give_selection(2.0).unwrap();
        let mut b = Driver::new();
        b.overlay.size = vec2(640.0, 480.0);
        b.overlay.take_selection(carried, pos2(10.0, 10.0), 1.0);
        let whole = Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0));
        assert_eq!(b.overlay.selection, Some(whole));
    }

    #[test]
    fn ocr_mode_finishes_right_after_selecting() {
        let mut d = Driver::new();
        d.overlay.ocr_only = true;
        assert_eq!(
            d.drag(pos2(10.0, 10.0), pos2(200.0, 90.0)),
            Some(Action::Ocr)
        );
    }
}
