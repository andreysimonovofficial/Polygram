//! Раздел «Поли» окна настроек.

use egui::{RichText, Ui};
use polygram_canvas::Theme;

use super::{
    hotkey::Hotkey, key_store, models::GeminiModel, ModelCapability, ModelProvider, VoiceMode, VoiceState,
    DEFAULT_IMAGE_MODEL, DEFAULT_LIVE_MODEL, DEFAULT_TEXT_MODEL,
};
use crate::app::design;

fn render_hotkey(ui: &mut Ui, state: &mut VoiceState, theme: &Theme) {
    let quick = &mut state.quick;
    design::section_title(ui, theme, "Клавиша быстрого звонка");
    ui.horizontal(|ui| {
        let title = if quick.choosing { "Нажмите клавиши…".to_owned() } else { quick.hotkey.title() };
        if design::secondary_button(ui, theme, &title).clicked() {
            quick.choose(!quick.choosing);
        }
        if quick.hotkey != Hotkey::Off && design::secondary_button(ui, theme, "Выключить").clicked() {
            quick.turn_off();
        }
    });
    ui.add_space(6.0);
    let hint = if quick.choosing {
        "Дважды нажмите Ctrl, Alt, Shift или Win, либо сочетание, например Ctrl + Alt + P. Esc — отмена."
    } else {
        "Начинает разговор с Поли из любой программы. Повторное нажатие завершает звонок."
    };
    design::muted(ui, theme, hint);
    if !quick.notice.is_empty() {
        design::muted(ui, theme, &quick.notice);
    }
    ui.add_space(24.0);
}

pub(crate) fn render_settings(
    ui: &mut Ui,
    state: &mut VoiceState,
    theme: &Theme,
    node_gemini: bool,
    node_litellm: bool,
) {
    let mut selected_mode = state.mode;
    let gemini_key = state.gemini_key.clone();
    let mut save_key = false;
    let mut delete_key = false;
    let mut save_litellm_key = false;
    let mut delete_litellm_key = false;
    let mut refresh_models = false;

    render_hotkey(ui, state, theme);
    design::section_title(ui, theme, "Режим голосового разговора");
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
    ui.add_space(24.0);

    let any_gemini = [
        ModelCapability::Text,
        ModelCapability::Image,
        ModelCapability::Video,
        ModelCapability::Voice,
    ]
    .iter()
    .any(|capability| state.provider(*capability) == ModelProvider::Gemini);
    let any_litellm = [
        ModelCapability::Text,
        ModelCapability::Image,
        ModelCapability::Video,
        ModelCapability::Voice,
    ]
    .iter()
    .any(|capability| state.provider(*capability) == ModelProvider::LiteLlm);
    let gemini_enabled = any_gemini || node_gemini;
    let litellm_enabled = any_litellm || node_litellm;
    if gemini_enabled {
        state.models.ensure(&gemini_key);
    }

    if any_gemini {
        design::section_title(ui, theme, "Ключ Gemini");
        ui.add_enabled_ui(!state.active(), |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.key_input)
                    .password(true)
                    .hint_text(if state.gemini_key.is_empty() {
                        "Вставьте ключ Gemini API"
                    } else {
                        "••••••••••••"
                    })
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if design::primary_button(
                    ui,
                    theme,
                    if state.gemini_key.is_empty() {
                        "Сохранить ключ"
                    } else {
                        "Заменить ключ"
                    },
                )
                .clicked()
                {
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
                "Ключ сохранён в Windows, не в файлах Polygram."
            }
            key_store::GeminiKeyOrigin::Environment => {
                "Используется ключ из переменной среды; можно сохранить другой в интерфейсе."
            }
            key_store::GeminiKeyOrigin::None => {
                "Ключ хранится только в Windows, не в файлах Polygram."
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
            if design::secondary_button(ui, theme, "Повторить получение моделей").clicked()
            {
                refresh_models = true;
            }
        }
    } else {
        ui.add(
            egui::Label::new(
                RichText::new("Gemini не назначен ни для одной способности. Локальный голосовой режим работает без API key.")
                    .color(theme.text_muted),
            )
            .wrap(),
        );
    }

    ui.add_space(24.0);
    design::section_title(ui, theme, "Модели по способностям");
    ui.add_space(4.0);
    let text_free = !state.text_request_active();
    let voice_free = !state.active();
    for (capability, label, enabled) in [
        (ModelCapability::Text, "Текст", text_free),
        (ModelCapability::Image, "Изображения", true),
        (ModelCapability::Video, "Видео", true),
        (ModelCapability::Voice, "Голос", voice_free),
    ] {
        render_capability(ui, state, theme, capability, label, enabled);
        ui.add_space(4.0);
    }
    ui.add_space(24.0);

    if litellm_enabled {
        design::section_title(ui, theme, "Сервер LiteLLM");
        design::muted(ui, theme, "Адрес");
        ui.add(
            egui::TextEdit::singleline(&mut state.litellm_base_url)
                .hint_text("http://127.0.0.1:4000")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        design::muted(ui, theme, "Ключ");
        ui.add(
            egui::TextEdit::singleline(&mut state.litellm_key_input)
                .password(true)
                .hint_text(if state.litellm_key.is_empty() {
                    "Ключ, если требуется сервером"
                } else {
                    "••••••••••••"
                })
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if design::primary_button(
                ui,
                theme,
                if state.litellm_key.is_empty() {
                    "Сохранить ключ"
                } else {
                    "Заменить ключ"
                },
            )
            .clicked()
            {
                save_litellm_key = true;
            }
            if !state.litellm_key.is_empty()
                && design::secondary_button(ui, theme, "Удалить").clicked()
            {
                delete_litellm_key = true;
            }
        });
        design::muted(
            ui,
            theme,
            "Ключ хранится только в Windows. Для сервера на этом компьютере он может быть пустым.",
        );
        if !state.litellm_key_notice.is_empty() {
            design::muted(ui, theme, &state.litellm_key_notice);
        }
        ui.add_space(14.0);
    }

    egui::CollapsingHeader::new("Модели узлов и контекст")
        .default_open(false)
        .show(ui, |ui| {
            for (target, label) in [
                (
                    crate::app::sidebar::model::SidebarTargetKind::Department,
                    "Все Отделы",
                ),
                (
                    crate::app::sidebar::model::SidebarTargetKind::Process,
                    "Все Процессы",
                ),
            ] {
                let mut model = state.node_type_model(target).to_owned();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut model)
                            .hint_text(format!("{label}: пусто = модель приложения"))
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    state.set_node_type_model(target, model);
                }
            }
            design::muted(
                ui,
                theme,
                "Пусто = уровень выше. Для исключения провайдера: gemini:модель или litellm:модель.",
            );
            let mut context_messages = state.node_context_messages();
            if ui
                .add(
                    egui::DragValue::new(&mut context_messages)
                        .range(1..=200)
                        .prefix("Сообщений в контексте узла: "),
                )
                .changed()
            {
                state.set_node_context_messages(context_messages);
            }
        });

    state.set_mode(selected_mode);
    if save_key {
        state.save_gemini_key();
    }
    if delete_key {
        state.delete_gemini_key();
    }
    if save_litellm_key {
        state.save_litellm_key();
    }
    if delete_litellm_key {
        state.delete_litellm_key();
    }
    if refresh_models {
        state.models.refresh(&gemini_key);
    }
}

fn render_capability(
    ui: &mut Ui,
    state: &mut VoiceState,
    theme: &Theme,
    capability: ModelCapability,
    label: &str,
    enabled: bool,
) {
    // Одна строка на способность: название, поставщик, модель.
    ui.add_enabled_ui(enabled, |ui| ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(92.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(92.0);
            design::label(ui, theme, label);
        });
        let mut provider = state.provider(capability);
        egui::ComboBox::from_id_salt(format!("provider_{label}"))
            .selected_text(provider.title())
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut provider,
                    ModelProvider::Gemini,
                    ModelProvider::Gemini.title(),
                );
                ui.selectable_value(
                    &mut provider,
                    ModelProvider::LiteLlm,
                    ModelProvider::LiteLlm.title(),
                );
            });
        state.set_provider(capability, provider);

        let previous = state.selected_model(capability).to_owned();
        let mut current = previous.clone();
        let hint = match capability {
            ModelCapability::Text => DEFAULT_TEXT_MODEL,
            ModelCapability::Image => DEFAULT_IMAGE_MODEL,
            ModelCapability::Video => "Введите видео-модель",
            ModelCapability::Voice => DEFAULT_LIVE_MODEL,
        };
        match provider {
            ModelProvider::Gemini => {
                let options: Vec<GeminiModel> = match capability {
                    ModelCapability::Text => state.models.text_models().to_vec(),
                    ModelCapability::Voice => state.models.live_models().to_vec(),
                    ModelCapability::Image => state
                        .models
                        .text_models()
                        .iter()
                        .filter(|model| model.id.to_lowercase().contains("image"))
                        .cloned()
                        .collect(),
                    ModelCapability::Video => state
                        .models
                        .text_models()
                        .iter()
                        .filter(|model| {
                            let id = model.id.to_lowercase();
                            id.contains("veo") || id.contains("video")
                        })
                        .cloned()
                        .collect(),
                };
                let mut manual = match capability {
                    ModelCapability::Text => state.text_model_manual,
                    ModelCapability::Voice => state.live_model_manual,
                    _ => !options.iter().any(|model| model.id == current),
                };
                render_model_selector(
                    ui,
                    &format!("model_{label}"),
                    &options,
                    &mut current,
                    &mut manual,
                    hint,
                    true,
                );
                match capability {
                    ModelCapability::Text => state.text_model_manual = manual,
                    ModelCapability::Voice => state.live_model_manual = manual,
                    _ => {}
                }
            }
            ModelProvider::LiteLlm => {
                ui.add(
                    egui::TextEdit::singleline(&mut current)
                        .hint_text(hint)
                        .desired_width(f32::INFINITY),
                );
            }
        }
        if current != previous {
            state.select_model(capability, current);
        }
    }));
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
                    if ui.selectable_value(manual, false, label).clicked() {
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
