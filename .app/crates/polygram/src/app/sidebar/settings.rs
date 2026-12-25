//! Модальные настройки текущей цели Sidebar в фирменной оболочке Polygram.

use egui::{Color32, Frame, Margin, Vec2};
use polygram_canvas::modal;
use polygram_core::runtime::Published;

use super::{
    model::{SidebarTarget, SidebarTargetKind, USER_ROOT_ID},
    state::NodeEntityKind,
    style,
};
use crate::app::{claude, design, mcp, persistence, voice, PolygramApp};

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
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let mut node_settings_changed = false;
    let is_poly = target.kind == SidebarTargetKind::Poly;
    let is_user = target.kind == SidebarTargetKind::User;
    let subtitle = if is_poly {
        "Gemini Live и локальный голосовой режим".to_owned()
    } else if is_user {
        "Пользователь на вершине иерархии".to_owned()
    } else {
        target.name.clone()
    };
    let size = if is_poly {
        Vec2::new(560.0, 640.0)
    } else if is_user {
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
            if modal::header(
                ui,
                target.settings_title(),
                &subtitle,
                Some(style::icon(target.icon_name)),
            ) {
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
                    if is_poly {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let mut node_models: Vec<String> = vec![
                                    app.voice
                                        .node_type_model(SidebarTargetKind::Department)
                                        .to_owned(),
                                    app.voice
                                        .node_type_model(SidebarTargetKind::Process)
                                        .to_owned(),
                                ];
                                node_models.extend(
                                    app.sidebar
                                        .node_configs
                                        .values()
                                        .map(|config| config.model.clone()),
                                );
                                let node_models_refs: Vec<&String> = node_models.iter().collect();
                                let node_gemini = app.voice.provider_used_by_nodes(
                                    voice::ModelProvider::Gemini,
                                    &node_models_refs,
                                );
                                let node_litellm = app.voice.provider_used_by_nodes(
                                    voice::ModelProvider::LiteLlm,
                                    &node_models_refs,
                                );
                                mcp::agent::render(ui, &mut app.agent_access, &app.canvas.theme);
                                voice::render_settings(
                                    ui,
                                    &mut app.voice,
                                    &app.canvas.theme,
                                    node_gemini,
                                    node_litellm,
                                );
                            });
                    } else if is_user {
                        node_settings_changed = render_user_settings(ui, app);
                    } else {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            node_settings_changed = render_node_settings(ui, app, &target);
                        });
                    }
                });
            if modal::footer(ui) {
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

/// Имя видно в древе сразу; пустое поле возвращает «Я».
fn render_user_settings(ui: &mut egui::Ui, app: &mut PolygramApp) -> bool {
    design::muted(ui, &app.canvas.theme, "Имя");
    ui.add(
        egui::TextEdit::singleline(&mut app.sidebar.user_name)
            .hint_text("Я")
            .desired_width(f32::INFINITY),
    )
    .changed()
}

fn render_node_settings(ui: &mut egui::Ui, app: &mut PolygramApp, target: &SidebarTarget) -> bool {
    let theme = app.canvas.theme;
    let mut config = app.sidebar.node_config(&target.id);
    design::muted(ui, &theme, "Исполнитель и модель");
    let mut entity = config.entity;
    egui::ComboBox::from_id_salt(("node_entity", &target.id))
        .selected_text(entity.title())
        .show_ui(ui, |ui| {
            for kind in [
                NodeEntityKind::Me,
                NodeEntityKind::Agent,
                NodeEntityKind::Human,
            ] {
                ui.selectable_value(&mut entity, kind, kind.title());
            }
        });
    ui.add_space(10.0);
    design::muted(ui, &theme, "Собственная модель");
    let model_response = ui.add(
        egui::TextEdit::singleline(&mut config.model)
            .hint_text("Пусто = наследовать; gemini:… или litellm:…")
            .desired_width(f32::INFINITY),
    );
    let entity_changed = entity != config.entity;
    config.entity = entity;
    ui.add_space(10.0);
    let mut accepts_calls = !config.calls_off;
    let calls_changed = ui
        .checkbox(&mut accepts_calls, "Принимает звонки")
        .changed();
    config.calls_off = !accepts_calls;
    ui.add_space(10.0);
    let claude_changed = claude::render_settings(ui, app, &target.id, &mut config);
    let changed =
        entity_changed || model_response.changed() || calls_changed || claude_changed;
    if changed {
        app.sidebar.set_node_config(&target.id, config.clone());
    }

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
    design::muted(
        ui,
        &theme,
        match config.entity {
            NodeEntityKind::Me => {
                "Пользователь отвечает вручную; автоматический вызов модели отключён."
            }
            NodeEntityKind::Agent => {
                "Агент автоматически отвечает с учётом описания, детей, связей и истории."
            }
            NodeEntityKind::Human => {
                "Человек отвечает вручную; автоматический вызов модели отключён."
            }
        },
    );
    changed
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
