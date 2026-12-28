//! Раздел «Поли» окна настроек.

use egui::Ui;
use polygram_canvas::Theme;

use super::{
    hotkey::Hotkey, key_store, models::GeminiModel, ModelCapability, ModelProvider, VoiceMode, VoiceState,
    DEFAULT_IMAGE_MODEL, DEFAULT_LIVE_MODEL, DEFAULT_TEXT_MODEL,
};
use crate::app::guide;
use crate::app::design;

fn render_hotkey(ui: &mut Ui, state: &mut VoiceState, theme: &Theme) {
    let quick = &mut state.quick;
    design::section_title(ui, theme, "Клавиша быстрого звонка");
    let row = ui.horizontal(|ui| {
        let title = if quick.choosing { "Нажмите клавиши…".to_owned() } else { quick.hotkey.title() };
        if design::secondary_button(ui, theme, &title).clicked() {
            quick.choose(!quick.choosing);
        }
        if quick.hotkey != Hotkey::Off && design::secondary_button(ui, theme, "Выключить").clicked() {
            quick.turn_off();
        }
        if quick.hotkey != Hotkey::default() && design::secondary_button(ui, theme, "Вернуть двойной Ctrl").clicked() {
            quick.reset();
        }
    });
    guide::mark_response(ui, "setting:call_key", &row.response);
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

impl VoiceState {
    /// Через что отвечает Поли; `None`, пока ей нечем думать.
    pub(crate) fn poly_mind(&self) -> Option<&'static str> {
        match self.provider(ModelCapability::Text) {
            ModelProvider::Gemini => self.poly_key().map(|_| "Gemini"),
            ModelProvider::LiteLlm => (!self.litellm_base_url.trim().is_empty()).then_some("LiteLLM"),
        }
    }

    /// Есть ли ключ Gemini. Сам ключ на экран не выводится.
    pub(crate) fn poly_key(&self) -> Option<()> {
        (!self.gemini_key.trim().is_empty()).then_some(())
    }

    pub(crate) fn litellm_key_saved(&self) -> bool {
        !self.litellm_key.trim().is_empty()
    }

    /// Введённый, но не сохранённый ключ не остаётся в закрытом окне.
    pub(crate) fn forget_typed_keys(&mut self) {
        for text in [&mut self.key_input, &mut self.key_notice, &mut self.litellm_key_input, &mut self.litellm_key_notice] {
            text.clear();
        }
    }

    /// Каталог моделей уже получен: проверка не обращается в Google.
    #[cfg(test)]
    pub(crate) fn key_for_tests(&mut self) {
        self.gemini_key = "ключ".to_owned();
        self.models.checked_for_tests();
    }
}

/// Проверяет ключ Gemini и возвращает причину словами, если он не работает.
pub(crate) fn check_gemini(ui: &mut Ui, state: &mut VoiceState) -> Option<String> {
    if state.provider(ModelCapability::Text) != ModelProvider::Gemini {
        return None;
    }
    let key = state.gemini_key.clone();
    state.models.ensure(&key);
    if state.models.is_loading() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        return None;
    }
    let error = state.models.error();
    if error.is_empty() {
        return None;
    }
    if *error == crate::app::paths::voice_missing() {
        return Some(error.to_owned());
    }
    let refused = ["API_KEY_INVALID", "API key not valid", "PERMISSION_DENIED", "UNAUTHENTICATED"].iter().any(|part| error.contains(part));
    Some(if refused { "Google не принял ключ. Нажмите «Изменить» и вставьте новый.".to_owned() } else { "Проверить ключ не получилось. Проверьте интернет.".to_owned() })
}

/// Поле ключа Gemini. Возвращает `true`, когда ключ сохранён или удалён.
pub(crate) fn render_gemini_key(ui: &mut Ui, state: &mut VoiceState, theme: &Theme) -> bool {
    let (mut save, mut delete) = (false, false);
    let known = state.poly_key().is_some();
    if state.active() {
        design::muted(ui, theme, "Идёт разговор. Ключ можно сменить, когда он закончится.");
    }
    ui.add_enabled_ui(!state.active(), |ui| {
        let top = ui.next_widget_position();
        key_field(ui, &mut state.key_input, if known { "••••••••••••" } else { "Вставьте ключ" });
        ui.horizontal(|ui| {
            save = design::primary_button(ui, theme, if known { "Заменить" } else { "Подключить" }).clicked();
            delete = state.key_origin == key_store::GeminiKeyOrigin::CredentialManager && design::secondary_button(ui, theme, "Удалить").clicked();
        });
        guide::mark(ui, "key:field", egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.next_widget_position().y)));
    });
    ui.add_space(8.0);
    design::muted(ui, theme, "Ключ хранится только на этом компьютере, в защищённом хранилище Windows.");
    design::muted(
        ui,
        theme,
        "Бесплатный ключ: Google использует запросы для улучшения своих продуктов, их могут читать люди. \
         Для данных клиентов нужен платный ключ или Claude Code.",
    );
    let done = if save { state.save_gemini_key() } else { delete && state.delete_gemini_key() };
    if !state.key_notice.is_empty() {
        design::label(ui, theme, &state.key_notice);
    }
    done
}

/// Адрес и ключ LiteLLM. Возвращает `true`, когда сервер можно использовать.
pub(crate) fn render_litellm(ui: &mut Ui, state: &mut VoiceState, theme: &Theme) -> bool {
    design::muted(ui, theme, "Адрес");
    ui.add(egui::TextEdit::singleline(&mut state.litellm_base_url).margin(crate::app::controls::FIELD).hint_text("http://127.0.0.1:4000").desired_width(f32::INFINITY));
    ui.add_space(8.0);
    design::muted(ui, theme, "Ключ");
    let known = state.litellm_key_saved();
    key_field(ui, &mut state.litellm_key_input, if known { "••••••••••••" } else { "Если его требует сервер" });
    let (mut save, mut delete) = (false, false);
    ui.horizontal(|ui| {
        save = design::primary_button(ui, theme, "Подключить").clicked();
        delete = known && design::secondary_button(ui, theme, "Удалить ключ").clicked();
    });
    design::muted(ui, theme, "Ключ хранится только на этом компьютере. После подключения выберите модель в разделе «Поли».");
    if delete {
        state.delete_litellm_key();
    }
    let ready = save && !state.litellm_base_url.trim().is_empty() && (state.litellm_key_input.trim().is_empty() || state.save_litellm_key());
    if !state.litellm_key_notice.is_empty() {
        design::label(ui, theme, &state.litellm_key_notice);
    }
    ready
}

fn key_field(ui: &mut Ui, text: &mut String, hint: &str) {
    ui.add(egui::TextEdit::singleline(text).password(true).hint_text(hint).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 8)));
    ui.add_space(8.0);
}

pub(crate) fn render_settings(
    ui: &mut Ui,
    state: &mut VoiceState,
    theme: &Theme,
    node_gemini: bool,
) {
    let mut selected_mode = state.mode;
    let gemini_key = state.gemini_key.clone();
    let mut refresh_models = false;

    render_hotkey(ui, state, theme);
    design::section_title(ui, theme, "Режим голосового разговора");
    let mode = ui.add_enabled_ui(!state.active(), |ui| {
        crate::app::controls::choice("voice_mode_selector")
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
    guide::mark_response(ui, "setting:voice_mode", &mode.response);
    ui.add_space(24.0);

    let any_gemini = [
        ModelCapability::Text,
        ModelCapability::Image,
        ModelCapability::Video,
        ModelCapability::Voice,
    ]
    .iter()
    .any(|capability| state.provider(*capability) == ModelProvider::Gemini);
    let gemini_enabled = any_gemini || node_gemini;
    if gemini_enabled {
        state.models.ensure(&gemini_key);
    }

    if any_gemini {
        if state.models.is_loading() {
            design::muted(ui, theme, "Получаем актуальный список моделей…");
        }
        if !state.models.error().is_empty() {
            design::muted(ui, theme, state.models.error());
            if design::secondary_button(ui, theme, "Повторить получение моделей").clicked() {
                refresh_models = true;
            }
        }
        design::muted(ui, theme, "Ключ Gemini и сервер LiteLLM меняются в разделе «Аккаунты».");
    } else {
        design::muted(ui, theme, "Gemini не назначен ни для одной способности. Локальный голосовой режим работает без ключа.");
    }

    ui.add_space(24.0);
    let top = ui.next_widget_position();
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
    guide::mark(ui, "setting:model", egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.next_widget_position().y)));
    ui.add_space(24.0);

    egui::CollapsingHeader::new("Модели узлов и контекст").icon(crate::app::controls::fold)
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
                            .margin(crate::app::controls::FIELD)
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
        });

    state.set_mode(selected_mode);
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
        ui.allocate_ui_with_layout(egui::vec2(92.0, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(92.0);
            design::label(ui, theme, label);
        });
        let mut provider = state.provider(capability);
        crate::app::controls::choice(format!("provider_{label}"))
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
                        .margin(crate::app::controls::FIELD)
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
        crate::app::controls::choice(id_salt)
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
                    .margin(crate::app::controls::FIELD)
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
