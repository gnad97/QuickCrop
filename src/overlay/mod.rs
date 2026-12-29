//! Region selection and the annotation toolbar. Platform independent.

mod color;
pub(crate) use color::hex;
mod icons;
mod input;
mod ruler;
mod selection;
#[cfg(test)]
mod tests;
mod text;
mod toolbar;

use egui::{
    Align2, Color32, CursorIcon, FontId, Key, KeyboardShortcut, Modifiers, Painter, Pos2, Rect,
    Sense, Stroke, StrokeKind, TextureId, Vec2, pos2, vec2,
};
use selection::handles;
pub use selection::span;

use crate::annotate::{self, Blurred, Document, Kind, Shape, TextBlock, Xform};
use crate::lang::t;

const ACCENT: Color32 = Color32::from_gray(242);
const COLORS: [Color32; 6] = [
    Color32::from_rgb(255, 59, 48),
    Color32::from_rgb(255, 204, 0),
    Color32::from_rgb(52, 199, 89),
    Color32::from_rgb(0, 122, 255),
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

/// The toolbar and keyboard handler share the same bindings, primary key first.
struct ToolButton {
    tool: Tool,
    keys: &'static [KeyboardShortcut],
    label: (&'static str, &'static str),
}

const fn plain(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::NONE, key)
}
const fn shifted(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::SHIFT, key)
}

const TOOLS: [ToolButton; 10] = [
    ToolButton {
        tool: Tool::Move,
        keys: &[plain(Key::V)],
        label: ("Di chuyển", "Move"),
    },
    ToolButton {
        tool: Tool::Rect,
        keys: &[plain(Key::R)],
        label: ("Hình chữ nhật", "Rectangle"),
    },
    ToolButton {
        tool: Tool::Ellipse,
        keys: &[plain(Key::O)],
        label: ("Hình elip", "Ellipse"),
    },
    ToolButton {
        tool: Tool::Line,
        keys: &[plain(Key::L)],
        label: ("Đường thẳng", "Line"),
    },
    ToolButton {
        tool: Tool::Arrow,
        keys: &[shifted(Key::L), plain(Key::A)],
        label: ("Mũi tên", "Arrow"),
    },
    ToolButton {
        tool: Tool::Pen,
        keys: &[plain(Key::B), plain(Key::P)],
        label: ("Bút vẽ", "Brush"),
    },
    ToolButton {
        tool: Tool::Highlight,
        keys: &[plain(Key::H)],
        label: ("Bút đánh dấu", "Highlighter"),
    },
    ToolButton {
        tool: Tool::Text,
        keys: &[plain(Key::T)],
        label: ("Văn bản", "Text"),
    },
    ToolButton {
        tool: Tool::Number,
        keys: &[plain(Key::N)],
        label: ("Đánh số", "Number"),
    },
    ToolButton {
        tool: Tool::Blur,
        keys: &[shifted(Key::B)],
        label: ("Làm mờ", "Blur"),
    },
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    CopyHex([u8; 3]),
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
    TextBox(Pos2),
    TextEdge(Rect, bool, f32),
    Draw(Pos2),
}

struct TextEntry {
    block: TextBlock,
    /// Editing existing text, whose undo step was already recorded.
    reopened: bool,
    first_frame: bool,
}

/// A selection on its way to another display, in points.
pub struct Carried {
    size: Vec2,
    /// From the selection's corner to the pointer holding it.
    grab: Vec2,
    tool: Tool,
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
    pixels: Option<color::CropPixels>,
    pub(crate) ruler: Option<ruler::Ruler>,
    pub doc: Document,
    /// Recognize text as soon as a region is picked, skipping the editor.
    pub ocr_only: bool,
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
            color: COLORS[0],
            width: WIDTHS[1],
            drag: Drag::None,
            draft: None,
            selected: None,
            grabbed: None,
            resizing: None,
            text: None,
            toolbar: Rect::NOTHING,
            pixels: None,
            ruler: None,
            doc: Document::default(),
            ocr_only: false,
        }
    }

    pub fn run(
        &mut self,
        ctx: &egui::Context,
        mut input: egui::RawInput,
    ) -> (egui::FullOutput, Option<Action>) {
        // Take plain Tab before egui uses it to move keyboard focus.
        let mut copy_color = false;
        if self.editing && !self.parked {
            input.events.retain(|event| {
                if let egui::Event::Key {
                    key: Key::Tab,
                    modifiers,
                    pressed,
                    repeat,
                    ..
                } = event
                    && modifiers.is_none()
                {
                    copy_color |= *pressed && !*repeat;
                    return false;
                }
                true
            });
        }
        let mut action = None;
        let output = ctx.run_ui(input, |ui| action = self.ui(ui, copy_color).or(action));
        (output, action)
    }

    fn ui(&mut self, ui: &mut egui::Ui, copy_color: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ctx.content_rect();
        let xf = self.placement(screen, ctx.pixels_per_point());
        let px = 1.0 / xf.scale;

        let mut action = None;
        let mut hovered = None;
        if !self.parked {
            action = self.shortcuts(&ctx, px);
            if self.ruler.is_none() {
                self.pointer(&ctx, xf, px);
                if !self.editing {
                    ctx.set_cursor_icon(CursorIcon::Crosshair);
                } else if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
                    let (cursor, halo) = self.cursor_and_hover(pos, xf, px);
                    ctx.set_cursor_icon(cursor);
                    hovered = halo;
                }
            }
        }
        if self.ocr_only && self.editing {
            return Some(Action::Ocr);
        }

        self.reflow_selected(&ctx, px);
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
                Stroke::new(1.0, Color32::WHITE),
                StrokeKind::Outside,
            );
            if self.editing {
                self.update_pixels(&ctx, r);
            }
            let rgb = self.hover_color(&ctx, xf);
            if copy_color && let Some(color) = rgb {
                return Some(Action::CopyHex(color));
            }
            size_label(&painter, screen, xf.rect(r), r.size(), rgb, self.toolbar);
        }
        if !self.editing && self.selection.is_none() {
            self.hint(&painter, screen);
        }
        if self.editing
            && let Some(sel) = self.selection
        {
            for (_, _, p) in handles(xf.rect(sel)) {
                square(&painter, p, Color32::WHITE, Color32::from_black_alpha(135));
            }
            self.draw_grips(&painter, xf);
            if let (Some(ruler), Some(pixels)) = (&mut self.ruler, &self.pixels) {
                ruler.show(&ctx, &painter, xf, pixels, self.toolbar);
            }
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

    fn grip_at(&self, screen_pos: Pos2, xf: Xform) -> Option<(usize, usize)> {
        let i = self.selected?;
        let grips = self.doc.shapes.get(i)?.grips();
        let near = |g: &Pos2| xf.pos(*g).distance(screen_pos) <= 9.0;
        if self.is_text(i) {
            return grips
                .iter()
                .enumerate()
                .filter(|(_, g)| near(g))
                .min_by_key(|(_, g)| xf.pos(**g).distance_sq(screen_pos).to_bits())
                .map(|(grip, _)| (i, grip));
        }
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

    /// Select a shape, showing its grips.
    #[cfg(feature = "tools")]
    pub fn select(&mut self, i: usize) {
        self.selected = Some(i);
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
            || self.ruler.is_some()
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
}
fn square(painter: &Painter, center: Pos2, fill: Color32, border: Color32) {
    let r = Rect::from_center_size(center, Vec2::splat(6.0));
    painter.rect(r, 0.0, fill, Stroke::new(1.0, border), StrokeKind::Outside);
}

fn dim_around(painter: &Painter, screen: Rect, hole: Option<Rect>) {
    // Darker once there is a region to stand out from. Without one the shade never
    // changes, so a display that is not used does not flicker.
    let shade = Color32::from_black_alpha(if hole.is_some() { 88 } else { 55 });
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

fn size_label(
    painter: &Painter,
    screen: Rect,
    r: Rect,
    size: Vec2,
    color: Option<[u8; 3]>,
    toolbar: Rect,
) {
    let text = format!("{} × {}", size.x.round(), size.y.round());
    let font = FontId::proportional(12.);
    let galley = painter.layout_no_wrap(text, font.clone(), Color32::WHITE);
    // Reserve the same space for every HEX value, including near the right edge.
    let base = galley.size().x + 14.;
    let width = base + 163.;
    let x = r.left().clamp(
        screen.left() + 4.,
        (screen.right() - width - 4.).max(screen.left() + 4.),
    );
    let mut y = r.top() - 28.;
    if toolbar.intersects(Rect::from_min_size(pos2(x, y), vec2(width, 22.))) {
        y = toolbar.top() - 28.;
    }
    if y < screen.top() + 2. {
        y = (r.top() + 6.).min(screen.bottom() - 24.);
    }
    let bg = Rect::from_min_size(
        pos2(x, y),
        vec2(if color.is_some() { width } else { base }, 22.),
    );
    painter.rect_filled(bg, 5., Color32::from_black_alpha(205));
    painter.galley(
        pos2(x + 7., bg.center().y - galley.size().y / 2.),
        galley,
        Color32::WHITE,
    );
    if let Some(rgb @ [red, green, blue]) = color {
        let start = pos2(x + base, bg.center().y);
        painter.vline(
            start.x,
            y + 5. ..=y + 17.,
            Stroke::new(1., Color32::from_white_alpha(70)),
        );
        let chip = Rect::from_center_size(start + vec2(13., 0.), Vec2::splat(12.));
        painter.rect_filled(chip, 3., Color32::from_rgb(red, green, blue));
        painter.rect_stroke(
            chip,
            3.,
            Stroke::new(1., Color32::from_white_alpha(150)),
            StrokeKind::Inside,
        );
        painter.text(
            start + vec2(24., 0.),
            Align2::LEFT_CENTER,
            "Tab to copy",
            font.clone(),
            Color32::from_gray(210),
        );
        painter.text(
            start + vec2(98., 0.),
            Align2::LEFT_CENTER,
            hex(rgb),
            font,
            Color32::WHITE,
        );
    }
}
