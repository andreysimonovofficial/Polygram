//! Настройки Поли внутри фирменного модального окна Sidebar.

use egui::{RichText, Ui};
use polygram_canvas::Theme;

use super::{
    key_store,
    models::GeminiModel,
    VoiceMode, VoiceState, DEFAULT_LIVE_MODEL, DEFAULT_TEXT_MODEL,
};
use crate::app::design;

pub(crate) fn render_settings(ui: &mut Ui, state: &mut VoiceState, theme: &Theme) {
    let mut selected_mode = state.mode;
    let gemini_key = state.gemini_key.clone();
    let mut save_key = false;
    let mut delete_key = false;
    let mut refresh_models = false;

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
        state.models.ensure(&gemini_key);
        let text_request_active = state.text_request_active();
        let voice_active = state.active();

        design::muted(ui, theme, "Текстовая модель");
        let text_models = state.models.text_models().to_vec();
        render_model_selector(
            ui,
            "gemini_text_model_select",
            &text_models,
            &mut state.text_model,
            &mut state.text_model_manual,
            DEFAULT_TEXT_MODEL,
            !text_request_active,
        );
        ui.add_space(12.0);

        design::muted(ui, theme, "Голосовая модель");
        let live_models = state.models.live_models().to_vec();
        render_model_selector(
            ui,
            "gemini_live_model_select",
            &live_models,
            &mut state.live_model,
            &mut state.live_model_manual,
            DEFAULT_LIVE_MODEL,
            !voice_active,
        );
        ui.add_space(12.0);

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
        if state.models.is_loading() {
            design::muted(ui, theme, "Получаем актуальный список моделей…");
        }
        if !state.models.error().is_empty() {
            design::muted(ui, theme, state.models.error());
            if design::secondary_button(ui, theme, "Повторить получение моделей").clicked() {
                refresh_models = true;
            }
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
    if refresh_models {
        state.models.refresh(&gemini_key);
    }
}

fn render_model_selector(
    ui: &mut Ui,
    id_salt: &str,
    options: &[GeminiModel],
    current: &mut String,
    manual: &mut bool,
    default_model: &str,
    enabled: bool,
) {
    ui.add_enabled_ui(enabled, |ui| {
        let selected = if *manual {
            "Ввести имя".to_owned()
        } else {
            model_label(current, options)
        };
        let mut selected_model = current.clone();
        egui::ComboBox::from_id_salt(id_salt)
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.selectable_value(manual, true, "Ввести имя");
                for model in options {
                    let label = model_label(&model.id, std::slice::from_ref(model));
                    if ui
                        .selectable_value(manual, false, label)
                        .clicked()
                    {
                        selected_model = model.id.clone();
                    }
                }
            });
        if *manual {
            ui.add(
                egui::TextEdit::singleline(current)
                    .hint_text(default_model)
                    .desired_width(f32::INFINITY),
            );
        } else {
            *current = selected_model;
        }
    });
}

fn model_label(id: &str, options: &[GeminiModel]) -> String {
    let Some(model) = options.iter().find(|model| model.id == id) else {
        return id.to_owned();
    };
    if model.display_name.is_empty() || model.display_name == id {
        id.to_owned()
    } else {
        format!("{} · {}", model.display_name, id)
    }
}
