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
        let (mut output, action) = self.overlay.run(&self.ctx, input);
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
        events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers,
        });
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
        matches!(&d.overlay.doc.shapes[1].kind, Kind::Text(block) if block.text == "chữ" && block.size.x > 0.0)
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
    for ToolButton { tool, .. } in TOOLS {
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
fn a_new_selection_never_inherits_move_from_the_previous_capture() {
    let mut d = Driver::new();
    d.overlay.edit_everything();
    d.frame(vec![egui::Event::PointerMoved(pos2(200., 200.))]);
    assert_eq!(d.cursor, CursorIcon::Move);
    for ocr in [false, true] {
        d.overlay = Driver::new().overlay;
        d.overlay.ocr_only = ocr;
        d.frame(vec![egui::Event::PointerGone]);
        assert_eq!(d.cursor, CursorIcon::Crosshair);
        d.button(pos2(100., 100.), true);
        d.frame(vec![egui::Event::PointerMoved(pos2(600., 300.))]);
        assert_eq!(d.cursor, CursorIcon::Crosshair);
        let action = d.button(pos2(600., 300.), false);
        if ocr {
            assert_eq!(action, Some(Action::Ocr));
        } else {
            d.frame(vec![egui::Event::PointerMoved(pos2(200., 200.))]);
            assert_eq!(d.cursor, CursorIcon::Move);
        }
    }
}

#[test]
fn cursor_tracks_the_active_tool_including_initial_move() {
    let mut d = Driver::new();
    let cursor = |d: &mut Driver, pos: Pos2| {
        d.frame(vec![egui::Event::PointerMoved(pos)]);
        d.cursor
    };
    assert_eq!(cursor(&mut d, pos2(200.0, 200.0)), CursorIcon::Crosshair);
    d.drag(pos2(50.0, 50.0), pos2(750.0, 450.0));
    assert_eq!(cursor(&mut d, pos2(200.0, 200.0)), CursorIcon::Move);
    assert_eq!(cursor(&mut d, pos2(20., 20.)), CursorIcon::Default);
    cursor(&mut d, pos2(200., 200.));
    for ToolButton { tool, keys, .. } in TOOLS {
        d.key(keys[0].logical_key, keys[0].modifiers, "");
        assert_eq!(d.overlay.tool, tool);
        let want = match tool {
            Tool::Move => CursorIcon::Move,
            Tool::Text => CursorIcon::Text,
            _ => CursorIcon::Crosshair,
        };
        assert_eq!(d.cursor, want, "keyboard switch to {tool:?} without moving");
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
        d.overlay.cursor_and_hover(pos2(200., y), xf, 2.0).1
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
    d.key(Key::Home, Modifiers::NONE, "");
    d.key(Key::Escape, Modifiers::NONE, "");
    let inside = p + vec2(5.0, 8.0);
    d.button(inside, true);
    d.button(inside, false);
    assert!(d.overlay.text.is_some() && d.overlay.doc.shapes.is_empty());
    d.frame(vec![egui::Event::Text(" hai".into())]);
    assert_eq!(d.overlay.text.as_ref().unwrap().block.text, "một hai");
    let middle = p + vec2(d.overlay.text.as_ref().unwrap().block.size.x / 4., 10.);
    d.frame(vec![egui::Event::PointerMoved(middle)]);
    d.button(middle, true);
    d.button(middle, false);
    d.frame(vec![egui::Event::Text("|".into())]);
    d.key(Key::Escape, Modifiers::NONE, "");
    let edited = &first_text(&d).text;
    assert_eq!(edited.replace('|', ""), "một hai");
    assert!(edited.contains('|') && !edited.starts_with('|') && !edited.ends_with('|'));
}

#[test]
fn toolbar_clicks_do_not_draw() {
    let mut d = Driver::new();
    d.drag(pos2(100.0, 100.0), pos2(700.0, 300.0));
    d.key(Key::N, Modifiers::NONE, "n");
    d.frame(vec![]);
    let undo_free = d.overlay.doc.shapes.len();
    let copy = d.overlay.toolbar.max - vec2(20.0, 20.0);
    d.frame(vec![egui::Event::PointerMoved(copy)]);
    assert_eq!(d.cursor, CursorIcon::PointingHand);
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

#[test]
fn press_and_release_in_one_frame_keep_both_corners() {
    let mut d = Driver::new();
    let click = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let a = pos2(100., 100.);
    let b = pos2(130., 130.);
    d.frame(vec![
        egui::Event::PointerMoved(a),
        click(a, true),
        egui::Event::PointerMoved(b),
        click(b, false),
    ]);
    assert!(d.overlay.is_editing());
    assert_eq!(
        d.overlay.selection,
        Some(Rect::from_min_max(pos2(200., 200.), pos2(260., 260.)))
    );
}

#[test]
fn delete_and_undo_during_move_or_grip_cancel_the_drag() {
    for (key, mods) in [(Key::Delete, Modifiers::NONE), (Key::Z, Modifiers::COMMAND)] {
        for at in [pos2(175., 150.), pos2(150., 150.)] {
            let mut d = Driver::new();
            d.drag(pos2(100., 100.), pos2(700., 400.));
            d.key(Key::R, Modifiers::NONE, "r");
            d.drag(pos2(150., 150.), pos2(250., 200.));
            d.button(at, true);
            assert!(matches!(
                d.overlay.drag,
                Drag::MoveShape(..) | Drag::Grip(..)
            ));
            d.key(key, mods, "");
            d.frame(vec![egui::Event::PointerMoved(pos2(195., 160.))]);
            d.button(pos2(195., 160.), false);
            assert!(d.overlay.doc.shapes.is_empty());
            assert!(d.overlay.grabbed.is_none());
        }
    }
}

#[test]
fn returning_to_the_press_point_discards_a_selection() {
    let mut d = Driver::new();
    let start = pos2(100., 100.);
    d.button(start, true);
    d.frame(vec![egui::Event::PointerMoved(pos2(200., 200.))]);
    d.button(start, false);
    assert!(!d.overlay.is_editing());
    assert!(d.overlay.selection.is_none());
}

#[test]
fn redo_during_a_drag_cannot_keep_a_removed_shape() {
    let mut d = Driver::new();
    d.drag(pos2(100., 100.), pos2(700., 400.));
    d.key(Key::R, Modifiers::NONE, "r");
    d.drag(pos2(150., 150.), pos2(250., 200.));
    d.key(Key::Delete, Modifiers::NONE, "");
    d.key(Key::Z, Modifiers::COMMAND, "");
    d.button(pos2(175., 150.), true);
    assert!(matches!(d.overlay.drag, Drag::MoveShape(..)));
    d.key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT, "");
    d.button(pos2(195., 160.), false);
    assert!(d.overlay.doc.shapes.is_empty());
}

#[test]
fn ruler_button_measures_without_drawing_or_moving_the_crop() {
    let mut d = Driver::new();
    d.drag(pos2(100., 100.), pos2(700., 300.));
    d.frame(vec![]);
    let crop = d.overlay.selection.unwrap();
    let button = d.overlay.toolbar.max - vec2(91., 20.);
    d.button(button, true);
    d.button(button, false);
    assert!(d.overlay.ruler.is_some());
    let (region, tx) = d.overlay.request_pixels().unwrap();
    assert_eq!(region, crop);
    assert!(d.overlay.request_pixels().is_none());
    tx.send(Ok(image::RgbaImage::new(1200, 400))).unwrap();
    let at = pos2(300., 150.);
    d.button(at, true);
    d.button(at, false);
    assert_eq!(d.cursor, CursorIcon::Crosshair);
    let other = pos2(420., 200.);
    d.frame(vec![egui::Event::PointerMoved(other)]);
    assert_eq!(
        d.overlay.ruler.as_ref().unwrap().pinned,
        Some(pos2(600., 300.))
    );
    d.button(other, true);
    d.button(other, false);
    assert_eq!(d.overlay.ruler.as_ref().unwrap().pinned, None);
    d.drag(at, other);
    assert!(d.overlay.doc.shapes.is_empty());
    assert_eq!(d.overlay.selection, Some(crop));
    assert_eq!(d.key(Key::Escape, Modifiers::NONE, ""), None);
    assert!(d.overlay.ruler.is_none());
    d.key(Key::M, Modifiers::NONE, "m");
    assert!(d.overlay.ruler.is_some());
    d.key(Key::R, Modifiers::NONE, "r");
    assert!(d.overlay.ruler.is_none());
    assert_eq!(d.overlay.tool, Tool::Rect);
}

#[test]
fn cursor_follows_the_drag_target_over_other_handles() {
    let mut d = Driver::new();
    d.drag(pos2(50., 50.), pos2(750., 450.));
    d.key(Key::R, Modifiers::NONE, "r");
    d.drag(pos2(120., 120.), pos2(300., 260.));
    let edge = pos2(120., 190.);
    let body = pos2(120., 150.);
    d.frame(vec![egui::Event::PointerMoved(edge)]);
    assert_eq!(d.cursor, CursorIcon::ResizeHorizontal);
    d.frame(vec![egui::Event::PointerMoved(body)]);
    assert_eq!(d.cursor, CursorIcon::Move);
    d.button(body, true);
    d.frame(vec![egui::Event::PointerMoved(pos2(50., 50.))]);
    assert_eq!(d.cursor, CursorIcon::Move);
    d.button(pos2(50., 50.), false);
    assert_eq!(d.cursor, CursorIcon::ResizeNwSe);
}

#[test]
fn shifted_tools_and_legacy_aliases_are_unambiguous() {
    let mut d = Driver::new();
    d.overlay.edit_everything();
    for (key, mods, expected) in [
        (Key::L, Modifiers::NONE, Tool::Line),
        (Key::L, Modifiers::SHIFT, Tool::Arrow),
        (Key::B, Modifiers::NONE, Tool::Pen),
        (Key::B, Modifiers::SHIFT, Tool::Blur),
        (Key::P, Modifiers::NONE, Tool::Pen),
        (Key::A, Modifiers::NONE, Tool::Arrow),
        (Key::B, Modifiers::COMMAND, Tool::Arrow),
        (Key::L, Modifiers::ALT, Tool::Arrow),
    ] {
        d.key(key, mods, "");
        assert_eq!(d.overlay.tool, expected);
    }
    let mut shortcuts = std::collections::HashSet::new();
    for button in TOOLS {
        for key in button.keys {
            assert!(shortcuts.insert(*key));
            assert!(!matches!(key.logical_key, Key::M | Key::C));
        }
    }
}

#[test]
fn tool_buttons_match_the_keyboard_order() {
    let mut d = Driver::new();
    d.drag(pos2(100., 100.), pos2(700., 300.));
    d.frame(vec![]);
    let mut at = d.overlay.toolbar.min + vec2(20., 20.);
    for button in TOOLS {
        if matches!(button.tool, Tool::Rect | Tool::Pen) {
            at.x += 11.;
        }
        d.button(at, true);
        d.button(at, false);
        assert_eq!(d.overlay.tool, button.tool);
        at.x += 30.;
    }
    assert!(d.overlay.doc.shapes.is_empty());
}

#[test]
fn shifted_tool_letters_are_text_while_typing() {
    let mut d = Driver::new();
    d.overlay.edit_everything();
    d.key(Key::T, Modifiers::NONE, "t");
    let at = pos2(200., 200.);
    d.button(at, true);
    d.button(at, false);
    d.frame(vec![]);
    d.key(Key::B, Modifiers::SHIFT, "B");
    d.key(Key::L, Modifiers::SHIFT, "L");
    assert_eq!(d.overlay.tool, Tool::Text);
    assert_eq!(d.overlay.text.as_ref().unwrap().block.text, "BL");
}

#[test]
fn escape_exits_clipboard_editing_without_a_mouse_click() {
    for modifiers in [
        Modifiers::NONE,
        Modifiers::MAC_CMD | Modifiers::COMMAND,
        Modifiers::CTRL,
    ] {
        let mut d = Driver::new();
        d.overlay.edit_framed();
        d.frame(vec![]);
        assert_eq!(
            d.key(Key::Escape, modifiers, ""),
            Some(Action::Copy),
            "{modifiers:?}"
        );
    }
}

fn text_driver() -> Driver {
    let mut d = Driver::new();
    d.overlay.edit_everything();
    d.frame(vec![]);
    d.key(Key::T, Modifiers::NONE, "t");
    d
}

fn first_text(d: &Driver) -> &TextBlock {
    let Kind::Text(block) = &d.overlay.doc.shapes[0].kind else {
        panic!("expected text")
    };
    block
}

#[test]
fn dragged_text_wraps_and_preserves_manual_breaks_when_widened() {
    let mut d = text_driver();
    d.drag(pos2(245., 160.), pos2(100., 100.));
    let original = "Xin chào Việt Nam\nHàng thứ hai";
    d.frame(vec![egui::Event::Text(original.into())]);
    d.frame(vec![]);
    let before = d.overlay.text.as_ref().unwrap().block.clone();
    assert_eq!(before.pos, pos2(200., 200.));
    assert_eq!(before.frame, Some(vec2(290., 120.)));
    assert!(before.size.y > 120.);
    d.key(Key::Escape, Modifiers::NONE, "");
    let block = first_text(&d);
    assert_eq!(block.text, original);
    assert_eq!(before.size, block.size);
    let lines = block.wrapped.as_ref().unwrap();
    assert!(lines.lines().count() > 2, "{lines:?}");
    let side = d.overlay.doc.shapes[0].bounds().right_center() / 2.;
    d.frame(vec![egui::Event::PointerMoved(side)]);
    assert_eq!(d.cursor, CursorIcon::ResizeHorizontal);
    let width = d.overlay.doc.shapes[0].width;
    d.drag(side, pos2(630., side.y));
    assert_eq!(first_text(&d).size.x, 1060.);
    assert_eq!(first_text(&d).wrapped.as_deref(), Some(original));
    assert_eq!(d.overlay.doc.shapes[0].width, width);
    d.key(Key::Z, Modifiers::COMMAND, "");
    assert_eq!(first_text(&d).size, before.size);
    d.key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT, "");
    assert_eq!(first_text(&d).size.x, 1060.);
    let p = pos2(150., 112.);
    d.button(p, true);
    d.button(p, false);
    let reopened = &d.overlay.text.as_ref().unwrap().block;
    assert_eq!(reopened.text, original);
    assert_eq!(reopened.frame, Some(vec2(1060., 120.)));
}

#[test]
fn resize_text_while_typing_then_keep_typing() {
    let mut d = text_driver();
    let start = pos2(200., 100.);
    d.button(start, true);
    d.button(start, false);
    d.frame(vec![egui::Event::Text("abcdef".into())]);
    d.frame(vec![]);
    let entry = d.overlay.text.as_ref().unwrap();
    assert_eq!(entry.block.frame, None);
    let edge = entry.bounds(2.).left_center() / 2.;
    let right = entry.block.pos.x + entry.block.size.x;
    d.frame(vec![egui::Event::PointerMoved(edge)]);
    assert_eq!(d.cursor, CursorIcon::ResizeHorizontal);
    d.drag(edge, edge - vec2(80., 0.));
    let entry = d.overlay.text.as_ref().unwrap();
    assert_eq!(entry.block.pos.x, 240.);
    assert_eq!(entry.block.pos.x + entry.block.size.x, right);
    d.frame(vec![egui::Event::Text("!".into())]);
    d.key(Key::Escape, Modifiers::NONE, "");
    assert_eq!(first_text(&d).text, "abcdef!");
    assert_eq!(d.overlay.doc.shapes.len(), 1);
}

#[test]
fn empty_text_boxes_leave_no_annotation() {
    let mut d = text_driver();
    d.drag(pos2(90., 90.), pos2(320., 150.));
    d.key(Key::Escape, Modifiers::NONE, "");
    assert!(d.overlay.doc.shapes.is_empty());
    assert!(!d.overlay.doc.can_undo());
}

#[test]
fn tab_finishes_with_hex_only_inside_crop() {
    let mut d = Driver::new();
    let tab_at = |d: &mut Driver, pos| {
        d.frame(vec![egui::Event::PointerMoved(pos)]);
        d.key(Key::Tab, Modifiers::NONE, "")
    };
    let point = pos2(140.5, 120.);
    assert_eq!(tab_at(&mut d, point), None);
    assert!(d.overlay.request_pixels().is_none());
    d.drag(pos2(100., 100.), pos2(400., 300.));
    let (region, tx) = d.overlay.request_pixels().unwrap();
    assert_eq!(region.min, pos2(200., 200.));
    let mut image = image::RgbaImage::new(600, 400);
    image.put_pixel(81, 40, image::Rgba([7, 171, 80, 255]));
    tx.send(Ok(image)).unwrap();
    for p in [
        pos2(99.9, 120.),
        pos2(130., 99.9),
        pos2(400., 200.),
        pos2(150., 300.),
    ] {
        assert_eq!(tab_at(&mut d, p), None);
    }
    assert_eq!(tab_at(&mut d, point), Some(Action::CopyHex([7, 171, 80])));
    assert_eq!(hex([7, 171, 80]), "#07AB50");
}

#[test]
fn changed_crop_discards_late_pixels_and_toolbar_never_samples() {
    let mut d = Driver::new();
    d.drag(pos2(100., 100.), pos2(400., 300.));
    let (_, old) = d.overlay.request_pixels().unwrap();
    d.frame(vec![]);
    d.drag(pos2(150., 150.), pos2(200., 200.));
    assert!(old.send(Err("stale".into())).is_err());
    let (region, _) = d.overlay.request_pixels().unwrap();
    assert_eq!(region.min, pos2(300., 300.));
    d.overlay.edit_everything();
    d.frame(vec![]);
    let (_, tx) = d.overlay.request_pixels().unwrap();
    tx.send(Ok(image::RgbaImage::new(1600, 1000))).unwrap();
    let button = d.overlay.toolbar.center();
    d.frame(vec![egui::Event::PointerMoved(button)]);
    assert_eq!(d.key(Key::Tab, Modifiers::NONE, ""), None);
}

#[test]
fn tab_in_scaled_clipboard_image_finishes_with_hex_even_while_typing() {
    let mut d = Driver::new();
    d.overlay.edit_framed();
    d.frame(vec![]);
    let (_, tx) = d.overlay.request_pixels().unwrap();
    let mut image = image::RgbaImage::new(1600, 1000);
    image.put_pixel(800, 500, image::Rgba([255, 34, 3, 255]));
    tx.send(Ok(image)).unwrap();
    d.key(Key::T, Modifiers::NONE, "t");
    d.button(pos2(200., 120.), true);
    d.button(pos2(200., 120.), false);
    d.frame(vec![egui::Event::Text("test".into())]);
    d.frame(vec![egui::Event::PointerMoved(pos2(400., 230.))]);
    assert_eq!(
        d.key(Key::Tab, Modifiers::NONE, ""),
        Some(Action::CopyHex([255, 34, 3]))
    );
    assert!(d.overlay.doc.shapes.is_empty());
}

#[test]
fn tab_wins_over_image_copy_in_the_same_frame() {
    let mut d = Driver::new();
    d.overlay.edit_everything();
    d.frame(vec![]);
    let (_, tx) = d.overlay.request_pixels().unwrap();
    tx.send(Ok(image::RgbaImage::new(1600, 1000))).unwrap();
    let action = d.frame(vec![
        egui::Event::PointerMoved(pos2(250., 200.)),
        egui::Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
        egui::Event::Copy,
    ]);
    assert_eq!(action, Some(Action::CopyHex([0, 0, 0])));
}
