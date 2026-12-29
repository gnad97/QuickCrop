use super::{ACCENT, BACKGROUND, CONTROL, Change, MUTED, TEXT, line, t};
use egui::{Align2, FontId, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, vec2};

const REPO: &str = "https://github.com/gnad97/QuickCrop";
const AUTHOR: &str = "https://github.com/gnad97";

pub(super) fn about_page(ui: &mut Ui, error: Option<&str>, status: Option<&str>) -> Option<Change> {
    let mut change = None;
    ui.vertical_centered(|ui| {
        ui.add_space(18.);
        let (tile, _) = ui.allocate_exact_size(vec2(58., 58.), Sense::hover());
        let p = ui.painter();
        p.rect_filled(tile, 14., ACCENT);
        let at = |x, y| tile.center() + vec2(x, y);
        for k in [-1., 1.] {
            p.add(Shape::line(
                vec![
                    at(-10. * k, -20. * k),
                    at(-10. * k, 10. * k),
                    at(20. * k, 10. * k),
                ],
                Stroke::new(4., BACKGROUND),
            ));
        }
        p.add(Shape::convex_polygon(
            vec![at(2., -7.), at(-5., 1.), at(1., 1.)],
            BACKGROUND,
            Stroke::NONE,
        ));
        p.add(Shape::convex_polygon(
            vec![at(-2., 7.), at(5., -1.), at(-1., -1.)],
            BACKGROUND,
            Stroke::NONE,
        ));
        ui.add_space(12.);
        ui.label(RichText::new("QuickCrop").strong().size(19.));
        ui.add_space(5.);
        ui.label(format!(
            "{} {}",
            t("Phiên bản", "Version"),
            crate::update::VERSION
        ));
        ui.add_space(5.);
        ui.label(
            RichText::new(t("Phát triển bởi gnad97", "Created by gnad97"))
                .color(MUTED)
                .size(12.),
        );
        ui.add_space(24.);
    });
    line(ui);
    ui.add_space(16.);
    let rows = [
        [
            (
                Icon::Message,
                t("Gửi phản hồi", "Send feedback"),
                "/issues/new?template=feedback.md",
            ),
            (Icon::Branch, t("Xem trên GitHub", "View on GitHub"), ""),
        ],
        [
            (
                Icon::Book,
                t("Hướng dẫn sử dụng", "User guide"),
                t(
                    "/blob/master/docs/guide.md",
                    "/blob/master/docs/guide-en.md",
                ),
            ),
            (
                Icon::Keyboard,
                t("Phím tắt", "Shortcuts"),
                t(
                    "/blob/master/docs/shortcuts.md",
                    "/blob/master/docs/shortcuts-en.md",
                ),
            ),
        ],
        [
            (
                Icon::Info,
                t("Báo lỗi", "Report a bug"),
                "/issues/new?template=bug.md",
            ),
            (Icon::Download, t("Các phiên bản", "Releases"), "/releases"),
        ],
        [
            (
                Icon::Heart,
                t("Người đóng góp", "Contributors"),
                "/graphs/contributors",
            ),
            (
                Icon::Author,
                t("Tác giả · gnad97", "Author · gnad97"),
                AUTHOR,
            ),
        ],
    ];
    for (index, row) in rows.into_iter().enumerate() {
        if index == 3 {
            ui.add_space(16.);
            line(ui);
            ui.add_space(14.);
        }
        ui.columns(2, |cols| {
            for (column, (icon, name, target)) in cols.iter_mut().zip(row) {
                if link(column, icon, name) {
                    let url = if matches!(icon, Icon::Author) {
                        target.to_owned()
                    } else {
                        format!("{REPO}{target}")
                    };
                    change = Some(Change::OpenLink(url));
                }
            }
        });
    }
    ui.add_space(14.);
    line(ui);
    ui.add_space(12.);
    ui.vertical_centered(|ui| {
        if crate::update::RELEASE.is_some() {
            if super::button(ui, t("Kiểm tra và cập nhật", "Check for updates"), true).clicked()
            {
                change = Some(Change::Update);
            }
            ui.add_space(6.);
            if let Some(text) = status {
                ui.label(text);
                return;
            }
        }
        if let Some(error) = error {
            ui.colored_label(super::ERROR, error);
            return;
        }
        ui.label(
            RichText::new(t(
                "Cảm ơn bạn đã sử dụng QuickCrop!",
                "Thanks for using QuickCrop!",
            ))
            .size(14.)
            .strong(),
        );
    });
    change
}

#[derive(Clone, Copy)]
enum Icon {
    Message,
    Branch,
    Book,
    Keyboard,
    Info,
    Download,
    Heart,
    Author,
}

fn link(ui: &mut Ui, icon: Icon, label: &str) -> bool {
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 43.), Sense::click());
    let p = ui.painter();
    if response.hovered() {
        p.rect_filled(r, 7., CONTROL);
    }
    let origin = r.left_center() + vec2(26., 0.);
    let at = |x, y| origin + vec2(x, y);
    let stroke = Stroke::new(1.5, ACCENT);
    let path = |points: &[(f32, f32)]| {
        p.add(Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let frame = |w, h| {
        p.rect_stroke(
            Rect::from_center_size(origin, vec2(w, h)),
            2.,
            stroke,
            StrokeKind::Middle,
        );
    };
    match icon {
        Icon::Message => {
            path(&[
                (-8., -7.),
                (8., -7.),
                (8., 4.),
                (-1., 4.),
                (-5., 8.),
                (-5., 4.),
                (-8., 4.),
                (-8., -7.),
            ]);
            path(&[(-4., -3.), (4., -3.)]);
            path(&[(-4., 0.), (1., 0.)]);
        }
        Icon::Branch => {
            for (x, y) in [(-5., -6.), (6., -6.), (-5., 6.)] {
                p.circle_stroke(at(x, y), 2., stroke);
            }
            path(&[(-5., -4.), (-5., 4.)]);
            path(&[(-5., 3.), (4., 0.), (6., -4.)]);
        }
        Icon::Book => {
            frame(14., 16.);
            path(&[(-7., 4.), (7., 4.)]);
            path(&[(-3., -4.), (3., -4.)]);
        }
        Icon::Keyboard => {
            frame(18., 12.);
            for x in [-5., 0., 5.] {
                p.circle_filled(at(x, -2.), 1., stroke.color);
            }
            path(&[(-4., 2.), (4., 2.)]);
        }
        Icon::Info => {
            p.circle_stroke(origin, 8., stroke);
            path(&[(0., -5.), (0., 1.)]);
            p.circle_filled(at(0., 4.), 1., stroke.color);
        }
        Icon::Download => {
            path(&[(0., -8.), (0., 3.)]);
            path(&[(-5., -2.), (0., 3.), (5., -2.)]);
            path(&[(-8., 3.), (-8., 7.), (8., 7.), (8., 3.)]);
        }
        Icon::Heart => {
            path(&[
                (0., 7.),
                (-8., -1.),
                (-8., -5.),
                (-5., -8.),
                (-2., -8.),
                (0., -6.),
                (2., -8.),
                (5., -8.),
                (8., -5.),
                (8., -1.),
                (0., 7.),
            ]);
        }
        Icon::Author => {
            p.circle_stroke(at(0., -4.), 3.5, stroke);
            path(&[
                (-7., 7.),
                (-7., 5.),
                (-5., 3.),
                (-2., 2.),
                (2., 2.),
                (5., 3.),
                (7., 5.),
                (7., 7.),
            ]);
        }
    }
    p.text(
        at(20., 0.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.),
        TEXT,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
