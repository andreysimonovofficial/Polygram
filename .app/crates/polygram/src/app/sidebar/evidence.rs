//! Типы доказательств выполнения и их представление внутри чата агента.

use std::time::Duration;

use egui::{
    Color32, CornerRadius, CursorIcon, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use super::{style, text};

#[allow(dead_code)] // Источники заполняются адаптером событий агента.
#[derive(Clone, Debug, PartialEq)]
pub enum MediaSource {
    Uri(String),
    Bytes(&'static [u8]),
}

#[allow(dead_code)]
// Все типы поддержаны UI до подключения потока событий агента.
#[derive(Clone, Debug, PartialEq)]
pub enum Evidence {
    Text {
        title: String,
        body: String,
    },
    Image {
        title: String,
        alt: String,
        source: MediaSource,
    },
    Link {
        title: String,
        url: String,
    },
    Live {
        title: String,
        subtitle: String,
        elapsed: String,
        frame: MediaSource,
    },
    Other {
        title: String,
        body: String,
    },
}

impl Evidence {
    #[cfg(test)]
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Image { .. } => "image",
            Self::Link { .. } => "link",
            Self::Live { .. } => "live",
            Self::Other { .. } => "other",
        }
    }
}

pub fn render(ui: &mut Ui, evidence: Option<&Evidence>) {
    let Some(evidence) = evidence else {
        ui.label(
            RichText::new("Доказательство появится после завершения шага.")
                .font(style::regular(12.0))
                .italics()
                .line_height(Some(17.4))
                .color(style::TEXT_MUTED),
        );
        return;
    };
    match evidence {
        Evidence::Text { title, body } => render_text(ui, title, body),
        Evidence::Image { title, alt, source } => {
            render_card_title(ui, title, "image");
            let width = ui.available_width();
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(width, width * 9.0 / 16.0), Sense::hover());
            render_media(ui, rect, source);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0, style::BORDER),
                StrokeKind::Inside,
            );
            if !alt.is_empty() {
                ui.label(
                    RichText::new(alt)
                        .font(style::regular(11.0))
                        .color(style::TEXT_MUTED),
                );
            }
        }
        Evidence::Link { title, url } => {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                style::paint_icon(ui, rect, "link", style::TEXT_DIM);
                ui.hyperlink_to(
                    RichText::new(title)
                        .font(style::medium(12.0))
                        .color(style::AGENT_TEXT),
                    url,
                );
            });
            ui.label(
                RichText::new(url)
                    .font(style::mono(10.5))
                    .color(style::TEXT_DIM),
            );
        }
        Evidence::Live {
            title,
            subtitle,
            elapsed,
            frame,
        } => render_live(ui, title, subtitle, elapsed, frame),
        Evidence::Other { title, body } => {
            render_card_title(ui, title, "paperclip");
            ui.label(
                RichText::new(body)
                    .font(style::regular(12.0))
                    .line_height(Some(17.4))
                    .color(style::TEXT_MUTED),
            );
        }
    }
}

fn render_text(ui: &mut Ui, title: &str, body: &str) {
    render_card_title(ui, title, "file-text");
    ui.add(
        egui::Label::new(
            RichText::new(body)
                .font(style::regular(12.0))
                .line_height(Some(17.4))
                .color(style::TEXT_SECONDARY),
        )
        .wrap(),
    );
}

fn render_card_title(ui: &mut Ui, title: &str, icon: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        style::paint_icon(ui, rect, icon, style::TEXT_DIM);
        ui.label(
            RichText::new(title)
                .font(style::medium(12.0))
                .color(style::TEXT_SECONDARY),
        );
    });
}

fn render_media(ui: &mut Ui, rect: Rect, source: &MediaSource) {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(6), style::PROOF_BG);
    let image = match source {
        MediaSource::Uri(uri) => egui::Image::from_uri(uri),
        MediaSource::Bytes(bytes) => {
            egui::Image::from_bytes(format!("sidebar-evidence-{:p}", bytes), *bytes)
        }
    };
    image.fit_to_exact_size(rect.size()).paint_at(ui, rect);
}

fn render_live(ui: &mut Ui, title: &str, subtitle: &str, elapsed: &str, frame: &MediaSource) {
    let width = ui.available_width();
    let (card, _) = ui.allocate_exact_size(Vec2::new(width, width * 9.0 / 16.0), Sense::hover());
    render_media(ui, card, frame);

    let live_text = "ПРЯМОЙ ЭФИР";
    let live_width = badge_width(ui, live_text, style::mono_medium(10.0), true);
    render_badge(
        ui,
        Rect::from_min_size(card.min + Vec2::new(8.0, 8.0), Vec2::new(live_width, 18.0)),
        live_text,
        true,
        style::LIVE_RED,
    );
    let location_width = badge_width(ui, subtitle, style::mono_medium(10.0), false);
    render_badge(
        ui,
        Rect::from_min_size(
            egui::pos2(card.right() - 8.0 - location_width, card.top() + 8.0),
            Vec2::new(location_width, 18.0),
        ),
        subtitle,
        false,
        style::DARK_BADGE,
    );

    for index in 0..28 {
        let t = index as f32 / 27.0;
        let strip = Rect::from_min_max(
            egui::pos2(card.left(), card.bottom() - 28.0 + index as f32),
            egui::pos2(card.right(), card.bottom() - 28.0 + index as f32 + 1.0),
        );
        ui.painter().rect_filled(
            strip,
            0.0,
            Color32::from_rgba_unmultiplied(14, 14, 16, (224.0 * t) as u8),
        );
    }

    let controls = Rect::from_min_max(
        egui::pos2(card.left() + 10.0, card.bottom() - 30.0),
        egui::pos2(card.right() - 10.0, card.bottom() - 8.0),
    );
    let status_rect = Rect::from_min_size(controls.min, Vec2::new(controls.width() * 0.58, 22.0));
    text::paint_single_line(
        ui,
        status_rect,
        title,
        style::medium(11.0),
        style::AGENT_TEXT,
    );
    text::paint_single_line(
        ui,
        Rect::from_min_max(
            egui::pos2(controls.left() + controls.width() * 0.42, controls.top()),
            egui::pos2(controls.right() - 60.0, controls.bottom()),
        ),
        elapsed,
        style::mono_medium(10.5),
        style::TEXT_MUTED,
    );
    render_proof_control(
        ui,
        Rect::from_min_size(
            egui::pos2(controls.right() - 52.0, controls.top()),
            Vec2::splat(22.0),
        ),
        "volume-2",
        "Звук",
    );
    render_proof_control(
        ui,
        Rect::from_min_size(
            egui::pos2(controls.right() - 22.0, controls.top()),
            Vec2::splat(22.0),
        ),
        "maximize",
        "На весь экран",
    );

    let phase = (ui.input(|input| input.time) % 1.4) / 1.4;
    let pulse = if phase <= 0.5 {
        phase * 2.0
    } else {
        (1.0 - phase) * 2.0
    } as f32;
    let live_badge =
        Rect::from_min_size(card.min + Vec2::new(8.0, 8.0), Vec2::new(live_width, 18.0));
    ui.painter().circle_filled(
        egui::pos2(live_badge.left() + 9.5, live_badge.center().y),
        2.5 * (1.0 - 0.15 * pulse),
        Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * (1.0 - 0.6 * pulse)) as u8),
    );
    ui.ctx().request_repaint_after(Duration::from_millis(50));
    ui.painter().rect_stroke(
        card,
        CornerRadius::same(6),
        Stroke::new(1.0, style::BORDER),
        StrokeKind::Inside,
    );
}

fn badge_width(ui: &mut Ui, value: &str, font: FontId, dot: bool) -> f32 {
    let text_width = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(value.to_owned(), font, Color32::WHITE)
            .size()
            .x
    });
    text_width + 14.0 + if dot { 10.0 } else { 0.0 }
}

fn render_badge(ui: &mut Ui, rect: Rect, value: &str, dot: bool, fill: Color32) {
    ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 36)),
        StrokeKind::Inside,
    );
    let text_rect = Rect::from_min_max(
        rect.min + Vec2::new(7.0 + if dot { 10.0 } else { 0.0 }, 0.0),
        rect.max - Vec2::new(7.0, 0.0),
    );
    text::paint_single_line(
        ui,
        text_rect,
        value,
        style::mono_medium(10.0),
        style::AGENT_TEXT,
    );
}

fn render_proof_control(ui: &mut Ui, rect: Rect, icon: &str, tooltip: &str) {
    let response = ui.interact(rect, ui.scope_id().with(tooltip), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(255, 255, 255, 31),
        );
    }
    style::paint_icon(
        ui,
        Rect::from_center_size(rect.center(), Vec2::splat(13.0)),
        icon,
        style::AGENT_TEXT,
    );
    response.on_hover_text(tooltip);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evidence_types_cover_live_media_and_fallbacks() {
        let cases = [
            Evidence::Text {
                title: "Отчёт".to_owned(),
                body: "Готово".to_owned(),
            },
            Evidence::Image {
                title: "Снимок".to_owned(),
                alt: "Результат".to_owned(),
                source: MediaSource::Uri("https://example.com/image.png".to_owned()),
            },
            Evidence::Link {
                title: "Результат".to_owned(),
                url: "https://example.com".to_owned(),
            },
            Evidence::Live {
                title: "Агент".to_owned(),
                subtitle: "POV".to_owned(),
                elapsed: "00:00:01".to_owned(),
                frame: MediaSource::Bytes(include_bytes!("../../../assets/proof-reference.jpg")),
            },
            Evidence::Other {
                title: "Файл".to_owned(),
                body: "Дополнительное подтверждение".to_owned(),
            },
        ];
        let kinds: Vec<&str> = cases.iter().map(Evidence::kind_name).collect();
        assert_eq!(kinds, ["text", "image", "link", "live", "other"]);
    }

    #[test]
    fn text_image_link_live_and_other_render_without_panics() {
        let cases = [
            Evidence::Text {
                title: "Отчёт".to_owned(),
                body: "Готово".to_owned(),
            },
            Evidence::Image {
                title: "Снимок".to_owned(),
                alt: "Результат".to_owned(),
                source: MediaSource::Bytes(include_bytes!("../../../assets/proof-reference.jpg")),
            },
            Evidence::Link {
                title: "Результат".to_owned(),
                url: "https://example.com".to_owned(),
            },
            Evidence::Live {
                title: "Агент".to_owned(),
                subtitle: "POV".to_owned(),
                elapsed: "00:00:01".to_owned(),
                frame: MediaSource::Bytes(include_bytes!("../../../assets/proof-reference.jpg")),
            },
            Evidence::Other {
                title: "Файл".to_owned(),
                body: "Дополнительное подтверждение".to_owned(),
            },
        ];
        for evidence in cases {
            let context = egui::Context::default();
            polygram_canvas::register_inter_fonts(&context);
            egui_extras::loaders::install_image_loaders(&context);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 600.0),
                )),
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| render(ui, Some(&evidence)));
            });
            output.textures_delta.clear();
        }
    }
}
