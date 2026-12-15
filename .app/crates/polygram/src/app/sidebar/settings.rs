//! Модальные настройки текущей цели Sidebar в фирменной оболочке Polygram.

use egui::{Color32, Frame, Margin, Sense, Vec2};
use polygram_canvas::modal;
use polygram_core::runtime::Published;

use super::{
    model::{SidebarTarget, SidebarTargetKind},
    style,
};
use crate::app::{voice, PolygramApp};

pub fn render(app: &mut PolygramApp, ctx: &egui::Context, published: &Published) {
    let Some(target_id) = app.sidebar.settings_target.clone() else {
        return;
    };
    let target = SidebarTarget::resolve(&published.geometry.objects, Some(&target_id));
    if target.id != target_id {
        app.sidebar.close_settings();
        return;
    }
    let mut close = ctx.input(|input| input.key_pressed(egui::Key::Escape));
    let is_poly = target.kind == SidebarTargetKind::Poly;
    let subtitle = if is_poly {
        "Gemini Live и локальный голосовой режим".to_owned()
    } else {
        target.name.clone()
    };
    let size = if is_poly {
        Vec2::new(560.0, 640.0)
    } else {
        Vec2::new(520.0, 260.0)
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
                                voice::render_settings(ui, &mut app.voice, &app.canvas.theme);
                            });
                    } else {
                        ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 120.0),
                            Sense::hover(),
                        );
                    }
                });
            if modal::footer(ui) {
                close = true;
            }
        });
    if close {
        app.sidebar.close_settings();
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
