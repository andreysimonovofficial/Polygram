//! Настройки Поли внутри фирменного модального окна Sidebar.

use egui::{RichText, Ui};
use polygram_canvas::Theme;

use super::{key_store, VoiceMode, VoiceState};
use crate::app::design;

pub(crate) fn render_settings(ui: &mut Ui, state: &mut VoiceState, theme: &Theme) {
    let mut selected_mode = state.mode;
    let mut save_key = false;
    let mut delete_key = false;

    design::muted(ui, theme, "Режим");
    ui.add_enabled_ui(!state.active(), |ui| {
        egui::ComboBox::from_id_salt("voice_mode_selector")
            .selected_text(selected_mode.title())
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut selected_mode,
                    VoiceMode::Local,
                    VoiceMode::Local.title(),
                );
                ui.selectable_value(
                    &mut selected_mode,
                    VoiceMode::GeminiLive,
                    VoiceMode::GeminiLive.title(),
                );
            });
    });
    ui.add_space(16.0);

    if selected_mode == VoiceMode::GeminiLive {
        design::muted(ui, theme, "GEMINI_API_KEY");
        ui.add_enabled_ui(!state.active(), |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.key_input)
                    .password(true)
                    .hint_text("Вставьте ключ Gemini API")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if design::primary_button(ui, theme, "Сохранить ключ").clicked() {
                    save_key = true;
                }
                if state.key_origin == key_store::GeminiKeyOrigin::CredentialManager
                    && design::secondary_button(ui, theme, "Удалить").clicked()
                {
                    delete_key = true;
                }
            });
        });
        ui.add_space(8.0);
        let origin = match state.key_origin {
            key_store::GeminiKeyOrigin::CredentialManager => {
                "Ключ сохранён в Диспетчере учётных данных Windows."
            }
            key_store::GeminiKeyOrigin::Environment => {
                "Используется ключ из переменной среды; можно сохранить другой в интерфейсе."
            }
            key_store::GeminiKeyOrigin::None => {
                "Ключ хранится только в системном хранилище, не в файлах проекта."
            }
        };
        design::muted(ui, theme, origin);
        if !state.key_notice.is_empty() {
            design::muted(ui, theme, &state.key_notice);
        }
    } else {
        ui.add(
            egui::Label::new(
                RichText::new("Локальный режим работает без Gemini API key.")
                    .color(theme.text_muted),
            )
            .wrap(),
        );
    }

    state.set_mode(selected_mode);
    if save_key {
        state.save_gemini_key();
    }
    if delete_key {
        state.delete_gemini_key();
    }
}
