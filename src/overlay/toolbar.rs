use super::icons::*;
use super::*;

impl Overlay {
    pub(super) fn toolbar(
        &mut self,
        ctx: &egui::Context,
        screen: Rect,
        sel: Rect,
        px: f32,
    ) -> Option<Action> {
        let mut action = None;
        let size = if self.toolbar.is_positive() {
            self.toolbar.size()
        } else {
            vec2(474.0, 71.0)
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
                            for ToolButton {
                                tool,
                                keys,
                                label: (vi, en),
                            } in TOOLS
                            {
                                if matches!(tool, Tool::Rect | Tool::Pen) {
                                    gap(ui);
                                }
                                let active = self.ruler.is_none() && self.tool == tool;
                                let response = icon_button(ui, active, true, |p, r, c| {
                                    tool_icon(p, r, c, tool)
                                });
                                if response
                                    .on_hover_ui(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(t(vi, en));
                                            for (index, key) in keys.iter().enumerate() {
                                                if index > 0 {
                                                    ui.weak("/");
                                                }
                                                ui.strong(ctx.format_shortcut(key));
                                            }
                                        });
                                        if tool == Tool::Text {
                                            ui.label(t(
                                                "Bấm để nhập tự do. Kéo để tạo khung.",
                                                "Click for free text. Drag to create a text box.",
                                            ));
                                        }
                                    })
                                    .clicked()
                                {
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
                            gap(ui);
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
                            gap(ui);
                            if button(
                                ui,
                                self.ruler.is_some(),
                                true,
                                t(
                                    "Đo khoảng cách (M) · Bấm để ghim",
                                    "Measure spacing (M) · Click to pin",
                                ),
                                ruler_icon,
                            ) {
                                self.toggle_ruler(ctx, px);
                                ctx.request_repaint();
                            }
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
    let response = icon_button(ui, active, enabled, icon);
    if response.hovered() {
        #[cfg(not(target_os = "macos"))]
        let tip = tip.replace("⇧⌘", "Ctrl+Shift+").replace('⌘', "Ctrl+");
        return response.on_hover_text(tip).clicked();
    }
    response.clicked()
}

fn icon_button(
    ui: &mut egui::Ui,
    active: bool,
    enabled: bool,
    icon: impl FnOnce(&Painter, Rect, Color32),
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (r, response) = ui.allocate_exact_size(vec2(28.0, 28.0), sense);
    let fill = match (active, response.hovered() && enabled) {
        (true, _) => Color32::from_gray(101),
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
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}
