//! Составные части окон: заголовок, строка настройки, пустой экран.

use super::*;

/// Строка-выбор во всю ширину: иконка, название с пояснением и значение справа.
pub fn line(
    ui: &mut Ui,
    icon: Lucide,
    title: &str,
    sub: &str,
    value: &str,
    picked: bool,
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::click());
    let (fill, border) = match (picked, response.hovered() || response.has_focus()) {
        (true, _) => (PICKED, style::BORDER_FOCUS),
        (false, true) => (style::HOVER_BG, style::BORDER_HOVER),
        (false, false) => (style::INPUT_BG, style::BORDER),
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let place =
        Rect::from_center_size(rect.left_center() + Vec2::new(20.0, 0.0), Vec2::splat(ICON));
    paint_lucide_image(
        ui,
        place,
        icon,
        if picked {
            style::TEXT
        } else {
            style::TEXT_MUTED
        },
    );
    let one_line = |text: &str, font: egui::FontId, color: Color32, width: f32| {
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.replace('\n', " "), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
        ui.painter().layout_job(job)
    };
    let number = one_line(
        value,
        style::semibold(14.0),
        style::TEXT,
        rect.width() * 0.4,
    );
    let room = rect.width() - number.size().x - 64.0;
    ui.painter().galley(
        rect.right_center() - Vec2::new(number.size().x + 12.0, number.size().y / 2.0),
        number,
        style::TEXT,
    );
    ui.painter().galley(
        rect.min + Vec2::new(40.0, 8.0),
        one_line(title, style::regular(14.0), style::TEXT, room),
        style::TEXT,
    );
    ui.painter().galley(
        rect.min + Vec2::new(40.0, 28.0),
        one_line(sub, style::regular(12.0), style::TEXT_MUTED, room),
        style::TEXT,
    );
    let label = format!("{title}, {value}");
    response.widget_info(move || {
        egui::WidgetInfo::selected(egui::WidgetType::Button, true, picked, &label)
    });
    hand(response)
}

/// Шапка окна: название, пояснение и крестик. `true` — окно закрывают.
pub fn head(ui: &mut Ui, title: &str, sub: &str, icon: Option<Lucide>) -> bool {
    let margin = Margin {
        left: 24,
        top: 16,
        right: 16,
        bottom: 12,
    };
    let top = Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            let room = (ui.available_width() - HEIGHT - GAP).max(0.0);
            ui.vertical(|ui| {
                ui.set_width(room);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add_space(4.0);
                ui.add(
                    Label::new(
                        RichText::new(title)
                            .font(style::semibold(16.0))
                            .color(style::TEXT),
                    )
                    .truncate(),
                );
                if !sub.is_empty() {
                    ui.horizontal(|ui| {
                        if let Some(icon) = icon {
                            let (place, _) =
                                ui.allocate_exact_size(Vec2::splat(ICON), Sense::hover());
                            paint_lucide_image(ui, place, icon, style::TEXT_MUTED);
                        }
                        ui.add(
                            Label::new(
                                RichText::new(sub)
                                    .font(style::regular(12.0))
                                    .color(style::TEXT_MUTED),
                            )
                            .truncate(),
                        );
                    });
                }
            });
            self::icon(ui, Lucide::X, "Закрыть").clicked()
        })
        .inner
    });
    top.inner
}

/// Низ окна: главная кнопка справа.
pub fn foot(ui: &mut Ui, label: &str) -> bool {
    let margin = Margin {
        left: 24,
        top: 0,
        right: 24,
        bottom: 24,
    };
    Frame::new()
        .inner_margin(margin)
        .show(ui, |ui| {
            let size = Vec2::new(ui.available_width(), HEIGHT);
            ui.allocate_ui_with_layout(
                size,
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| main_button(ui, label, true),
            )
            .inner
        })
        .inner
}

/// Настройка: слева название с пояснением, справа выбор или кнопки.
pub fn setting<R>(
    ui: &mut Ui,
    title: &str,
    about: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let size = Vec2::new(ui.available_width(), HEIGHT);
    ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let result = add(ui);
        ui.add_space(GAP);
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add(
                Label::new(
                    RichText::new(title)
                        .font(style::semibold(14.0))
                        .color(style::TEXT),
                )
                .wrap(),
            );
            if !about.is_empty() {
                ui.add(
                    Label::new(
                        RichText::new(about)
                            .font(style::regular(12.0))
                            .color(style::TEXT_MUTED),
                    )
                    .wrap(),
                );
            }
        });
        result
    })
}

/// Черта между разделами одного экрана.
pub fn divide(ui: &mut Ui) {
    ui.add_space(16.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0, style::SECTION_BORDER),
    );
    ui.add_space(16.0);
}

/// Пустой экран: что это и что сделать. `true` — нажата кнопка.
pub fn empty(ui: &mut Ui, icon: Lucide, title: &str, about: &str, action: Option<&str>) -> bool {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let (place, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
        paint_lucide_image(ui, place, icon, style::TEXT_DIM);
        ui.label(
            RichText::new(title)
                .font(style::semibold(14.0))
                .color(style::TEXT),
        );
        if !about.is_empty() {
            ui.label(
                RichText::new(about)
                    .font(style::regular(14.0))
                    .color(style::TEXT_MUTED),
            );
        }
        action.is_some_and(|label| plain_button(ui, label))
    })
    .inner
}
