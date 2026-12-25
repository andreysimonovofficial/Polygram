use polygram_canvas::register_inter_fonts;

use crate::app::{
    actions, backups_window, claude, experiments, interaction, log_panel, persistence, screen_bounds, search, sidebar, sources, updates,
    PolygramApp,
};

impl eframe::App for PolygramApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.update_native_window(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        crate::graphics::frame_started(ui.ctx());
        if !self.image_loaders_installed {
            egui_extras::loaders::install_image_loaders(ui.ctx());
            self.image_loaders_installed = true;
        }
        if !self.inter_fonts_installed {
            register_inter_fonts(ui.ctx());
            self.canvas.theme.apply_egui_style(ui.ctx());
            self.inter_fonts_installed = true;
        }

        self.tick_mcp();
        self.agent_access.tick(ui.ctx());
        self.tick_sources();
        if let Some(url) = self.sources.take_pending_browser_url() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        self.tick_voice();
        self.claude.tick_link(ui.ctx());
        self.tick_claude();
        self.tick_results();
        self.tick_production();
        self.tick_updates(ui.ctx());
        updates::window::render_notification(self, ui.ctx());
        let published = self.published();

        sidebar::render(self, ui, &published);
        egui::CentralPanel::default().show(ui, |ui| {
            self.handle_canvas_panel(ui, &published);
        });
        log_panel::render_log_panel(self, ui);

        let bounds = screen_bounds::screen_cell_bounds(self, ui.clip_rect());
        interaction::context_menu(self, ui.ctx(), &published, self.canvas.theme, &bounds);
        interaction::add_metric::handle_add_metric_dialog(self, ui.ctx(), &published);
        interaction::metric_menu::render_editor(self, ui.ctx());
        interaction::rename_dialog(self, ui.ctx());
        interaction::rename::inline_rename_editor(self, ui.ctx(), &published);
        interaction::place_object::handle_place_object_confirm(self, ui.ctx(), &published);
        interaction::cover_modal::render_cover_modal(self, ui.ctx());
        sources::window::render(self, ui.ctx(), &published);
        sidebar::render_settings(self, ui.ctx(), &published);
        search::render(self, ui.ctx());
        backups_window::render(self, ui.ctx());
        updates::window::render(self, ui.ctx());
        experiments::render(self, ui.ctx());
        claude::render_connect(self, ui.ctx());
        claude::render_server(self, ui.ctx());
        actions::render_confirmation(self, ui.ctx());
        persistence::autosave(self);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));

        // Безусловный request_repaint не вызывается: перерисовка запрашивается
        // конкретными изменениями камеры, drag-состояния и диалогов.
    }
}
