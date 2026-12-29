//! The contents of the settings window.

use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Response, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::lang::{Lang, t};
use crate::settings::{Command, Settings, settings_key, shortcut_label};

pub const SIZE: Vec2 = vec2(540.0, 575.0);

const ACCENT: Color32 = Color32::from_rgb(245, 201, 124);
const BACKGROUND: Color32 = Color32::from_rgb(39, 37, 36);
const CARD: Color32 = Color32::from_rgb(51, 49, 47);
const LINE: Color32 = Color32::from_rgb(77, 73, 69);
const CONTROL: Color32 = Color32::from_rgb(76, 72, 69);
const TEXT: Color32 = Color32::from_rgb(246, 243, 238);
const MUTED: Color32 = Color32::from_rgb(188, 181, 172);
const RED: Color32 = Color32::from_rgb(215, 58, 50);
const RED_HOVER: Color32 = Color32::from_rgb(240, 78, 68);
const ERROR: Color32 = Color32::from_rgb(255, 120, 110);

pub enum Change {
    #[cfg(target_os = "linux")]
    Run(Command),
    #[cfg(target_os = "linux")]
    InstallOcr,
    ShowAbout(bool),
    Update,
    OpenLink(String),
    HideIcon(bool),
    Language(Option<Lang>),
    LaunchAtLogin(bool),
    ChooseFolder,
    ResetFolder,
    AllowCapture,
    Record(Command),
    Clear(Command),
    ResetShortcuts,
    OpenKeyboardSettings,
    Quit,
}

#[derive(Default)]
pub struct SettingsUi {
    #[cfg(target_os = "linux")]
    pub portal_keys: [String; 4],
    #[cfg(target_os = "linux")]
    pub ocr_missing: bool,
    #[cfg(target_os = "linux")]
    pub installing_ocr: bool,
    pub about: bool,
    pub update_status: Option<String>,
    pub icon_hidden: bool,
    pub recording: Option<Command>,
    pub error: Option<String>,
    pub launch_at_login: bool,
    pub can_capture: bool,
}

impl SettingsUi {
    pub fn ui(&self, ui: &mut Ui, settings: &Settings) -> Option<Change> {
        let mut change = None;
        ui.painter()
            .rect_filled(ui.ctx().content_rect(), 0.0, BACKGROUND);
        ui.visuals_mut().override_text_color = Some(TEXT);
        Frame::new()
            .inner_margin(Margin::symmetric(22, 16))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);

                ui.horizontal(|ui| {
                    for (about, label) in [(false, t("Chung", "General")), (true, t("Giới thiệu", "About"))] {
                        if button(ui, label, self.about == about).clicked() && self.about != about {
                            change = Some(Change::ShowAbout(about));
                        }
                    }
                });
                ui.add_space(12.0);
                if self.about {
                    change = about_page(ui, self.error.as_deref(),self.update_status.as_deref()).or(change.take());
                    return;
                }

                card(ui, |ui| {
                    row(ui, t("Ngôn ngữ", "Language"), |ui| {
                        // Laid out from the right.
                        for (lang, name) in [(Some(Lang::En), "English"), (Some(Lang::Vi), "Tiếng Việt"), (None, t("Tự động", "Auto"))] {
                            if button(ui, name, settings.lang == lang).clicked() {
                                change = Some(Change::Language(lang));
                            }
                        }
                    });
                    line(ui);
                    row(ui, t("Mở cùng máy", "Launch at login"), |ui| {
                        if switch(ui, self.launch_at_login).clicked() {
                            change = Some(Change::LaunchAtLogin(!self.launch_at_login));
                        }
                    });
                    line(ui);
                    row(ui, t("Lưu ảnh vào", "Save images to"), |ui| {
                        if button(ui, t("Chọn…", "Choose…"), false).clicked() {
                            change = Some(Change::ChooseFolder);
                        }
                        if settings.folder.is_some()
                            && button(ui, t("Về Desktop", "Use Desktop"), false).clicked()
                        {
                            change = Some(Change::ResetFolder);
                        }
                        let folder = settings.save_folder();
                        let name = folder
                            .file_name()
                            .map_or("/".into(), |n| n.to_string_lossy());
                        let label = egui::Label::new(RichText::new(name).color(MUTED)).truncate();
                        ui.add(label).on_hover_text(folder.to_string_lossy());
                    });
                    line(ui);
                    row(
                        ui,
                        t("Quyền ghi màn hình", "Screen Recording permission"),
                        |ui| {
                            if crate::platform::is_wayland() {
                                ui.label(t("Do hệ thống quản lý", "Managed by desktop"));
                            } else if self.can_capture {
                                ui.label(RichText::new(t("Đã cấp", "Allowed")).color(MUTED));
                            } else if button(ui, t("Cấp quyền…", "Allow…"), true).clicked()
                            {
                                change = Some(Change::AllowCapture);
                            }
                        },
                    );
                    line(ui);
                    let hide = if cfg!(target_os = "macos") {
                        t("Ẩn biểu tượng thanh menu", "Hide menu bar icon")
                    } else {
                        t("Ẩn biểu tượng khay hệ thống", "Hide tray icon")
                    };
                    row(ui, hide, |ui| {
                        if switch(ui, self.icon_hidden).clicked() {
                            change = Some(Change::HideIcon(!self.icon_hidden));
                        }
                        let hint = t("Mở Cài đặt", "Open settings");
                        let hint=if crate::platform::is_wayland(){t("Mở lại QuickCrop","Reopen QuickCrop").into()}else{format!("{hint}  {}", shortcut_label(settings_key()))};
                        ui.label(RichText::new(hint).size(12.0).color(MUTED));
                    });
                });

                ui.add_space(18.0);
                heading(ui, t("Phím tắt", "Shortcuts"));
                card(ui, |ui| {
                    for (i, command) in Command::ALL.into_iter().enumerate() {
                        if i > 0 {
                            line(ui);
                        }
                        row(ui, command.label(), |ui| {
                            #[cfg(target_os="linux")]
                            if command == Command::Ocr && self.ocr_missing {
                                if self.installing_ocr {
                                    ui.label(t("Đang cài…", "Installing…"));
                                } else if button(ui, t("Cài OCR", "Install OCR"), true).clicked() {
                                    change = Some(Change::InstallOcr);
                                }
                                return;
                            }
                            #[cfg(target_os="linux")]
                            if crate::platform::is_wayland() {
                                if button(ui, t("Mở", "Run"), false).clicked() {
                                    change = Some(Change::Run(command));
                                }
                                ui.add(egui::Label::new(self.portal_keys[command as usize].as_str()).truncate());
                                return;
                            }
                            change = self.shortcut(ui, settings, command).or(change.take());
                        });
                    }
                });
                ui.add_space(8.0);
                let note = match (&self.error, self.recording) {
                    (Some(error), _) => RichText::new(error).color(ERROR),
                    (None, Some(_)) => RichText::new(t(
                        "Bấm tổ hợp phím mới. Esc: thôi. Delete: bỏ phím tắt.",
                        "Press the new shortcut. Esc: cancel. Delete: remove it.",
                    ))
                    .color(MUTED),
                    _ if crate::platform::is_wayland() => RichText::new(t("Wayland quản lý phím tắt. Bấm Mở để dùng trực tiếp.","Wayland manages shortcuts. Click Run to start directly.")).color(MUTED),
                    #[cfg(not(target_os = "macos"))]
                    _ => RichText::new(t(
                        "Nếu PrtSc bị trùng, hãy đổi phím tại đây.",
                        "If PrtSc is taken, disable the system screenshot shortcut or change it here.",
                    ))
                    .color(MUTED),
                    #[cfg(target_os = "macos")]
                    _ => RichText::new(t(
                        "Muốn dùng ⇧⌘3, ⇧⌘4, ⇧⌘5 thì tắt phím chụp màn hình của macOS trước.",
                        "To use ⇧⌘3, ⇧⌘4 or ⇧⌘5, first turn off the macOS screenshot shortcuts.",
                    ))
                    .color(MUTED),
                };
                ui.label(note.size(12.0));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if !crate::platform::is_wayland() && button(ui, t("Khôi phục mặc định", "Restore defaults"), false).clicked()
                    {
                        change = Some(Change::ResetShortcuts);
                    }
                    if button(
                        ui,
                        t("Mở cài đặt bàn phím…", "Open Keyboard settings…"),
                        false,
                    )
                    .clicked()
                    {
                        change = Some(Change::OpenKeyboardSettings);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let text = t("Thoát QuickCrop", "Quit QuickCrop");
                        if filled_button(ui, text, RED, RED_HOVER).clicked() {
                            change = Some(Change::Quit);
                        }
                    });
                });
            });
        change
    }

    fn shortcut(&self, ui: &mut Ui, settings: &Settings, command: Command) -> Option<Change> {
        let mut change = None;
        let key = settings.shortcut(command);
        let recording = self.recording == Some(command);
        // Keep the column aligned whether or not there is something to remove.
        let (r, clear) = ui.allocate_exact_size(vec2(20.0, 26.0), Sense::click());
        if key.is_some() && !recording {
            let color = if clear.hovered() { TEXT } else { MUTED };
            let (c, d) = (r.center(), 3.5);
            let stroke = Stroke::new(1.5, color);
            ui.painter()
                .line_segment([c - vec2(d, d), c + vec2(d, d)], stroke);
            ui.painter()
                .line_segment([c + vec2(-d, d), c + vec2(d, -d)], stroke);
            if clear
                .on_hover_text(t("Bỏ phím tắt", "Remove shortcut"))
                .clicked()
            {
                change = Some(Change::Clear(command));
            }
        }
        let (r, field) = ui.allocate_exact_size(vec2(150.0, 26.0), Sense::click());
        let border = if recording { ACCENT } else { LINE };
        let fill = if field.hovered() { CONTROL } else { BACKGROUND };
        ui.painter()
            .rect(r, 6.0, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        let (text, color) = match key {
            _ if recording => (t("Bấm phím…", "Press keys…").into(), ACCENT),
            Some(key) => (shortcut_label(key), TEXT),
            None => (t("Chưa đặt", "Not set").into(), MUTED),
        };
        let font = egui::FontId::proportional(14.0);
        ui.painter()
            .text(r.center(), egui::Align2::CENTER_CENTER, text, font, color);
        if field.clicked() {
            change = Some(Change::Record(command));
        }
        change
    }
}

mod about;
use about::about_page;

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(MUTED));
    ui.add_space(6.0);
}

fn card(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 2))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            contents(ui);
        });
}

fn row(ui: &mut Ui, label: &str, controls: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 42.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_height(42.0);
            ui.label(RichText::new(label).size(14.0));
            ui.with_layout(Layout::right_to_left(Align::Center), controls);
        },
    );
}

fn line(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, LINE);
}

fn button(ui: &mut Ui, text: &str, active: bool) -> Response {
    if active {
        filled_button(ui, text, ACCENT, ACCENT)
    } else {
        filled_button(ui, text, CONTROL, LINE.gamma_multiply(1.6))
    }
}

fn filled_button(ui: &mut Ui, text: &str, fill: Color32, hovered: Color32) -> Response {
    let ink = if fill == ACCENT { BACKGROUND } else { TEXT };
    let font = egui::FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(text.into(), font, ink);
    let size = vec2(galley.size().x + 22.0, 26.0);
    let (r, response) = ui.allocate_exact_size(size, Sense::click());
    let fill = if response.hovered() { hovered } else { fill };
    ui.painter().rect_filled(r, 6.0, fill);
    ui.painter()
        .galley(r.center() - galley.size() / 2.0, galley, ink);
    response
}

fn switch(ui: &mut Ui, on: bool) -> Response {
    let (r, response) = ui.allocate_exact_size(vec2(40.0, 24.0), Sense::click());
    ui.painter()
        .rect_filled(r, 12.0, if on { ACCENT } else { CONTROL });
    let x = if on {
        r.right() - 12.0
    } else {
        r.left() + 12.0
    };
    ui.painter().circle_filled(
        pos2(x, r.center().y),
        9.5,
        if on { BACKGROUND } else { TEXT },
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect};

    /// Click a point of the window and return what it asks for.
    fn click(settings: &Settings, pos: Pos2) -> Option<Change> {
        click_page(settings, pos, false)
    }

    fn click_page(settings: &Settings, pos: Pos2, about: bool) -> Option<Change> {
        let ctx = egui::Context::default();
        let state = SettingsUi {
            about,
            ..Default::default()
        };
        let mut change = None;
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for events in [
            vec![],
            vec![Event::PointerMoved(pos)],
            vec![button(true)],
            vec![button(false)],
        ] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                change = state.ui(ui, settings).or(change.take())
            });
            output.textures_delta.clear();
        }
        change
    }

    #[test]
    fn about_links_and_tab_navigation() {
        let settings = Settings::default();
        let action = |x, y| click_page(&settings, pos2(x, y), true);
        assert!(matches!(action(53., 28.), Some(Change::ShowAbout(false))));
        for (x, y, path) in [
            (80., 265., "/QuickCrop/issues/new?template=feedback.md"),
            (330., 265., "/QuickCrop"),
            (
                80.,
                308.,
                t(
                    "/QuickCrop/blob/master/docs/guide.md",
                    "/QuickCrop/blob/master/docs/guide-en.md",
                ),
            ),
            (
                330.,
                308.,
                t(
                    "/QuickCrop/blob/master/docs/shortcuts.md",
                    "/QuickCrop/blob/master/docs/shortcuts-en.md",
                ),
            ),
            (80., 351., "/QuickCrop/issues/new?template=bug.md"),
            (330., 351., "/QuickCrop/releases"),
            (80., 425., "/QuickCrop/graphs/contributors"),
            (330., 425., ""),
        ] {
            let Some(Change::OpenLink(url)) = action(x, y) else {
                panic!("No link at {x}, {y}")
            };
            assert_eq!(url, format!("https://github.com/gnad97{path}"));
        }
    }

    #[test]
    fn controls_ask_for_the_right_change() {
        let settings = Settings::default();
        assert!(matches!(
            click(&settings, pos2(128.0, 28.0)),
            Some(Change::ShowAbout(true))
        ));
        // Positions as seen in the rendered window.
        for (y, command) in [
            (329.0, Command::Region),
            (372.0, Command::Screen),
            (415.0, Command::Ocr),
            (458.0, Command::Clipboard),
        ] {
            let change = click(&settings, pos2(400.0, y));
            assert!(
                matches!(change, Some(Change::Record(c)) if c == command),
                "{command:?}"
            );
            let cleared = click(&settings, pos2(494.0, y));
            let set = settings.shortcut(command).is_some();
            assert_eq!(
                matches!(cleared, Some(Change::Clear(c)) if c == command),
                set,
                "{command:?}"
            );
        }
        assert!(matches!(
            click(&settings, pos2(470.0, 72.0)),
            Some(Change::Language(Some(Lang::En)))
        ));
        assert!(matches!(
            click(&settings, pos2(484.0, 115.0)),
            Some(Change::LaunchAtLogin(true))
        ));
        assert!(matches!(
            click(&settings, pos2(484.0, 158.0)),
            Some(Change::ChooseFolder)
        ));
        assert!(matches!(
            click(&settings, pos2(484.0, 201.0)),
            Some(Change::AllowCapture)
        ));
        assert!(matches!(
            click(&settings, pos2(484.0, 244.0)),
            Some(Change::HideIcon(true))
        ));
        assert!(matches!(
            click(&settings, pos2(480.0, 543.0)),
            Some(Change::Quit)
        ));
    }
}
