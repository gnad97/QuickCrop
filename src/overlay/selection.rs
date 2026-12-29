use super::*;
/// Selection spanned by two corners, clamped to the image and snapped to whole pixels.
pub fn span(a: Pos2, b: Pos2, size: Vec2) -> Rect {
    let r = Rect::from_two_pos(a, b).intersect(Rect::from_min_size(Pos2::ZERO, size));
    Rect::from_min_max(r.min.floor(), r.max.ceil())
}

impl Overlay {
    /// Edit an image that is not a capture of this screen: shown whole, in the middle.
    pub fn edit_framed(&mut self) {
        self.framed = true;
        self.edit_everything();
    }

    #[cfg(target_os = "linux")]
    pub fn fit_portal_image(&mut self) {
        self.framed = true;
    }

    /// Where the image goes on the screen.
    pub(super) fn placement(&self, screen: Rect, pixels_per_point: f32) -> Xform {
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
            tool: self.tool,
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
        self.tool = carried.tool;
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
}
pub(super) fn handles(r: Rect) -> impl Iterator<Item = (i8, i8, Pos2)> {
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

pub(super) fn handle_at(r: Rect, p: Pos2) -> Option<(i8, i8)> {
    handles(r)
        .find(|(_, _, h)| h.distance(p) <= 8.0)
        .map(|(x, y, _)| (x, y))
}

pub(super) fn resize_cursor(x: i8, y: i8) -> CursorIcon {
    match (x, y) {
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (a, b) if a == b => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}
