//! Модальные настройки текущей цели Sidebar в фирменной оболочке Polygram.

use egui::{Color32, Frame, Margin, Vec2};
use polygram_canvas::modal;
use polygram_core::runtime::Published;

use super::{
    model::{SidebarTarget, SidebarTargetKind, AGENT_ROOT_ID, USER_ROOT_ID},
    state::NodeEntityKind,
};
use crate::app::{
    claude, design, meetings, persistence, settings_window::Section, voice, PolygramApp,
};
use crate::app::{controls, guide};

pub fn render(app: &mut PolygramApp, ctx: &egui::Context, published: &Published) {
    let Some(target_id) = app.sidebar.settings_target.clone() else {
        return;
    };
    let target = if target_id == USER_ROOT_ID {
        SidebarTarget::user(&app.sidebar.user_name)
    } else {
        SidebarTarget::resolve(&published.geometry.objects, Some(&target_id))
    };
    if target.id != target_id {
        app.sidebar.close_settings();
        return;
    }
    // Если поверх открыто окно настроек, Esc закрывает его.
    let mut close =
        !app.settings_window.is_open() && ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let mut node_settings_changed = false;
    if target.kind == SidebarTargetKind::Poly {
        app.sidebar.close_settings();
        app.open_settings(Section::Poly);
        return;
    }
    let is_user = target.kind == SidebarTargetKind::User;
    let subtitle = if is_user {
        "Пользователь на вершине иерархии".to_owned()
    } else {
        target.name.clone()
    };
    let size = if is_user {
        Vec2::new(520.0, 220.0)
    } else {
        Vec2::new(520.0, 560.0)
    };
    egui::Modal::new(egui::Id::unique("sidebar_settings_window"))
        .backdrop_color(Color32::from_black_alpha(modal::MODAL_OVERLAY_ALPHA))
        .frame(modal::modal_frame())
        .show(ctx, |ui| {
            ui.set_min_size(size);
            ui.set_max_size(size);
            guide::mark(
                ui,
                "window",
                egui::Rect::from_min_size(ui.max_rect().min, size),
            );
            if controls::head(ui, target.settings_title(), &subtitle, Some(target.icon)) {
                close = true;
            }
            Frame::new()
                .inner_margin(Margin {
                    left: 20,
                    top: 4,
                    right: 20,
                    bottom: 16,
                })
                .show(ui, |ui| {
                    if is_user {
                        node_settings_changed = render_user_settings(ui, app);
                    } else {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            node_settings_changed = render_node_settings(ui, app, &target);
                        });
                    }
                });
            if controls::foot(ui, "Готово") {
                close = true;
            }
        });
    if node_settings_changed {
        persistence::save_now(app);
    }
    if close {
        app.sidebar.close_settings();
    }
}

/// Раздел «Поли» окна настроек: голос, модели и ключи.
pub(crate) fn render_poly_settings(ui: &mut egui::Ui, app: &mut PolygramApp) {
    let mut models: Vec<String> = [SidebarTargetKind::Department, SidebarTargetKind::Process]
        .map(|kind| app.voice.node_type_model(kind).to_owned())
        .into();
    models.extend(
        app.sidebar
            .node_configs
            .values()
            .map(|config| config.model.clone()),
    );
    let models: Vec<&String> = models.iter().collect();
    let gemini = app
        .voice
        .provider_used_by_nodes(voice::ModelProvider::Gemini, &models);
    voice::render_settings(ui, &mut app.voice, &app.canvas.theme, gemini);
    let theme = app.canvas.theme;
    controls::divide(ui);
    design::section_title(ui, &theme, "Автопилот");
    design::muted(ui, &theme, "Поли сама принимает результаты и итоги совещаний всей компании. Включить автопилот можете только Вы.");
    let mut on = app.poly_autopilot();
    let choice = controls::checkbox(ui, &mut on, "Принимать всю работу без меня");
    guide::mark_response(ui, "setting:autopilot", &choice);
    if choice.changed() {
        if on {
            app.claude.ask_autopilot(AGENT_ROOT_ID);
        } else {
            app.set_autopilot(AGENT_ROOT_ID, false);
        }
    }
}

/// Имя видно в древе сразу; пустое поле возвращает «Я».
fn render_user_settings(ui: &mut egui::Ui, app: &mut PolygramApp) -> bool {
    design::muted(ui, &app.canvas.theme, "Имя");
    let field = ui.add(controls::field(&mut app.sidebar.user_name).hint_text("Я"));
    guide::mark(ui, "setting:name", field.rect);
    field.changed()
}

fn render_node_settings(ui: &mut egui::Ui, app: &mut PolygramApp, target: &SidebarTarget) -> bool {
    let theme = app.canvas.theme;
    let mut config = app.sidebar.node_config(&target.id);
    design::muted(ui, &theme, "Исполнитель и модель");
    let mut entity = config.entity;
    let parent = app.parent_department(&target.id);
    let department = parent.as_ref().and_then(|id| app.person_name(id));
    let shown = department
        .as_deref()
        .filter(|_| entity == NodeEntityKind::Department)
        .map_or_else(|| entity.title().to_owned(), department_title);
    let executor = controls::choice(("node_entity", &target.id))
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for kind in [
                NodeEntityKind::Me,
                NodeEntityKind::Agent,
                NodeEntityKind::Human,
            ] {
                controls::option(ui, &mut entity, kind, kind.title());
            }
            if let Some(name) = &department {
                controls::option(
                    ui,
                    &mut entity,
                    NodeEntityKind::Department,
                    &department_title(name),
                );
            }
        });
    guide::mark_response(ui, "setting:executor", &executor.response);
    if entity == NodeEntityKind::Department {
        let changed = entity != config.entity;
        if changed {
            config.entity = entity;
            app.note_config(&target.id, &config);
            app.sidebar.set_node_config(&target.id, config);
        }
        ui.add_space(8.0);
        let person = parent.is_some_and(|id| app.sidebar.node_entity(&id).is_person());
        design::muted(ui, &theme, match (&department, person) {
            (None, _) => crate::app::department_work::NO_DEPARTMENT,
            (_, true) => "Отдел ведёт работу в своём чате, ответ приходит сюда. Сейчас за отдел отвечает человек: чтобы работал агент, выберите его в настройках отдела.",
            (_, false) => "Отдел сам выполняет этот процесс: ведёт работу в своём чате, ответ приходит сюда. Модель, папка, разрешения и автопилот берутся из настроек отдела.",
        });
        return changed;
    }
    ui.add_space(8.0);
    design::muted(ui, &theme, "Собственная модель");
    let model_response = ui.add(
        controls::field(&mut config.model).hint_text("Пусто = наследовать; gemini:… или litellm:…"),
    );
    guide::mark(ui, "setting:model", model_response.rect);
    let entity_changed = entity != config.entity;
    config.entity = entity;
    ui.add_space(8.0);
    let mut accepts_calls = !config.calls_off;
    let calls = controls::checkbox(ui, &mut accepts_calls, "Принимает звонки");
    guide::mark_response(ui, "setting:calls", &calls);
    let calls_changed = calls.changed();
    config.calls_off = !accepts_calls;
    ui.add_space(8.0);
    design::muted(ui, &theme, "Голос");
    let voice_changed = meetings::voices::render_choice(ui, &target.id, &mut config.voice);
    ui.add_space(8.0);
    let claude_changed = claude::render_settings(ui, app, &target.id, &mut config);
    let changed = entity_changed
        || model_response.changed()
        || calls_changed
        || voice_changed
        || claude_changed;
    if changed {
        app.note_config(&target.id, &config);
        app.sidebar.set_node_config(&target.id, config.clone());
    }

    ui.add_space(8.0);
    design::muted(ui, &theme, abilities(&config));
    if config.claude.enabled {
        return changed;
    }
    let resolved = app.voice.node_text_config(target.kind, &config.model);
    let inheritance = match resolved.source {
        voice::NodeModelSource::Node => "Собственная модель".to_owned(),
        voice::NodeModelSource::NodeType => format!(
            "Используется модель типа: {}",
            match target.kind {
                SidebarTargetKind::Department => "Отдел",
                SidebarTargetKind::Process => "Процесс",
                SidebarTargetKind::Poly => "Поли",
                SidebarTargetKind::User => "Я",
            }
        ),
        voice::NodeModelSource::Application => {
            "Используется модель по умолчанию приложения".to_owned()
        }
    };
    ui.add_space(8.0);
    design::muted(
        ui,
        &theme,
        &format!("{inheritance}: {}", resolved.config.model),
    );
    changed
}

fn department_title(name: &str) -> String {
    format!("Отдел «{name}»")
}

/// Что умеет выбранный исполнитель. Человек читает это до того, как поручить дело.
fn abilities(config: &super::state::NodeAgentConfig) -> &'static str {
    match config.entity {
        NodeEntityKind::Me => "Отвечаете и отмечаете результат Вы сами. Агент здесь не работает.",
        NodeEntityKind::Human => "Отвечает другой человек, его ответ вписываете Вы. Агент здесь не работает.",
        NodeEntityKind::Department => "Процесс выполняет отдел.",
        NodeEntityKind::Agent if !config.claude.enabled => {
            "Агент для разговора: отвечает, читает карту, ставит задачи другим узлам и меняет показатели. \
             Файлов, интернета, почты и команд у него нет. Для дела включите «Агент выполняет задачи»."
        }
        NodeEntityKind::Agent if config.claude.executor == crate::app::claude::Executor::Codex && config.claude.autopilot => {
            "Агент Codex в автопилоте сам читает и меняет файлы, выполняет команды и работает с картой."
        }
        NodeEntityKind::Agent if config.claude.executor == crate::app::claude::Executor::Codex => {
            "Агент Codex выполняет поручения; режим доступа настраивается ниже."
        }
        NodeEntityKind::Agent if config.claude.autopilot => {
            "Агент для дела: читает и правит файлы, ищет в интернете и выполняет команды и отправляет наружу без вопросов."
        }
        NodeEntityKind::Agent => match config.claude.access {
            claude::ClaudeAccess::Read => {
                "Агент для дела: читает файлы в своей папке и отмеченные подключения. Создать файл или выполнить команду не может."
            }
            claude::ClaudeAccess::Edit => "Агент для дела: читает и правит файлы в своей папке. Каждая команда ждёт «Разрешить».",
            claude::ClaudeAccess::Auto => {
                "Агент для дела: правит файлы, ищет в интернете и выполняет команды. Отправка наружу ждёт «Разрешить»."
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_title_matches_each_sidebar_target() {
        assert_eq!(SidebarTarget::poly().settings_title(), "Настройки Поли");
        assert_eq!(super::super::model::AGENT_ROOT_ID, "agent-poly");
    }
}
