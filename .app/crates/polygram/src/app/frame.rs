use polygram_canvas::register_inter_fonts;

use crate::app::{
    actions, claude, interaction, log_panel, persistence, screen_bounds, settings_window, sidebar,
    sources, updates, PolygramApp,
};

impl PolygramApp {
    /// Без окна продолжают работать агенты: команды карты, связь с сервером и Claude Code.
    /// Обновление тоже идёт, иначе свёрнутый Polygram на сервере отстал бы.
    fn tick_hidden(&mut self, ctx: &egui::Context) {
        if self.lost_map.is_some() {
            // Без карты агентам и сервисам работать не с чем.
            return;
        }
        self.tick_mcp();
        self.agent_access.tick(ctx);
        self.claude.tick_link(ctx);
        self.tick_shared_map(ctx);
        self.tick_note_images(ctx);
        self.tick_shared_keys(ctx);
        self.tick_internet_backups(ctx);
        self.tick_drive(ctx);
        self.tick_sources();
        self.tick_claude();
        // Без окна Поли и агенты тоже отвечают.
        self.tick_voice();
        self.tick_meetings();
        self.tick_results();
        self.tick_runs(ctx);
        self.tick_notices(ctx);
        self.advance_updates(ctx, true);
        self.tick_notes(ctx);
        self.record_user();
        persistence::autosave(self);
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}

#[cfg(test)]
impl PolygramApp {
    /// Один кадр окна без настоящей программы вокруг.
    pub(crate) fn draw_for_tests(&mut self, ui: &mut egui::Ui) {
        self.draw(ui);
    }
}

impl eframe::App for PolygramApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.update_native_window(ctx);
        // Свёрнутое или закрытое другими окно не рисуется, и `ui` не вызывается.
        if ctx.input(|input| input.viewport().visible()) == Some(false) {
            self.tick_hidden(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        crate::graphics::frame_started(ui.ctx());
        if !self.startup.image_loaders {
            egui_extras::loaders::install_image_loaders(ui.ctx());
            self.startup.image_loaders = true;
        }
        if !self.startup.fonts {
            register_inter_fonts(ui.ctx());
            self.canvas.theme.apply_egui_style(ui.ctx());
            self.startup.fonts = true;
        }

        if self.render_lost_map(ui) {
            return;
        }

        if self.in_background() {
            self.tick_hidden(ui.ctx());
            self.tick_results();
            self.tick_runs(ui.ctx());
            self.render_background(ui);
            return;
        }

        self.draw(ui);
    }
}

impl PolygramApp {
    fn draw(&mut self, ui: &mut egui::Ui) {
        self.tick_mcp();
        self.agent_access.tick(ui.ctx());
        self.tick_sources();
        if let Some(url) = self.sources.take_pending_browser_url() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        self.tick_voice();
        self.claude.tick_link(ui.ctx());
        self.tick_shared_map(ui.ctx());
        self.tick_note_images(ui.ctx());
        self.tick_shared_keys(ui.ctx());
        self.tick_internet_backups(ui.ctx());
        self.tick_drive(ui.ctx());
        self.tick_claude();
        self.tick_meetings();
        self.tick_results();
        self.tick_runs(ui.ctx());
        self.tick_notices(ui.ctx());
        self.tick_updates(ui.ctx());
        self.guide_keys(ui.ctx());
        updates::window::render_notification(self, ui.ctx());
        let mut published = self.published();
        self.mark_stale(&mut published);

        sidebar::render(self, ui, &published);
        // Развёрнутый чат и «Заметки» занимают место карты.
        if !self.sidebar.covers_map() {
            egui::CentralPanel::default().show(ui, |ui| {
                self.handle_canvas_panel(ui, &published);
                self.mark_map(ui);
            });
        }
        log_panel::render_log_panel(self, ui);

        let bounds = screen_bounds::screen_cell_bounds(self, ui.clip_rect());
        interaction::context_menu(self, ui.ctx(), &published, self.canvas.theme, &bounds);
        interaction::metric::render(self, ui.ctx());
        interaction::linked_processes::render(self, ui.ctx());
        interaction::rename_dialog(self, ui.ctx());
        interaction::rename::inline_rename_editor(self, ui.ctx(), &published);
        interaction::place_object::handle_place_object_confirm(self, ui.ctx(), &published);
        interaction::cover_modal::render_cover_modal(self, ui.ctx());
        sources::window::render(self, ui.ctx());
        sidebar::render_settings(self, ui.ctx(), &published);
        settings_window::render(self, ui.ctx());
        claude::render_device_link(self, ui.ctx());
        claude::render_autopilot(self, ui.ctx());
        actions::render_confirmation(self, ui.ctx());
        self.render_connection(ui.ctx());
        self.render_guide(ui.ctx());
        self.tick_notes(ui.ctx());
        self.record_user();
        persistence::autosave(self);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));

        // Безусловный request_repaint не вызывается: перерисовка запрашивается
        // конкретными изменениями камеры, drag-состояния и диалогов.
    }
}

#[cfg(test)]
mod tests {
    use crate::app::test_support::test_app;

    /// Непрерывная перерисовка занимала целое ядро процессора, пока курсор не над картой.
    #[test]
    fn idle_map_is_not_redrawn_without_a_reason() {
        let (mut app, directory) = test_app("idle_map");
        let context = egui::Context::default();
        polygram_canvas::register_inter_fonts(&context);
        let mut delay = std::time::Duration::ZERO;
        for frame in 0..20 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 800.0),
                )),
                time: Some(f64::from(frame) * 0.1),
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                let published = app.published();
                egui::CentralPanel::default()
                    .show(ui, |ui| app.handle_canvas_panel(ui, &published));
            });
            output.textures_delta.clear();
            delay = output
                .viewport_output
                .values()
                .map(|viewport| viewport.repaint_delay)
                .min()
                .unwrap();
        }
        assert!(
            delay > std::time::Duration::from_millis(100),
            "{delay:?}: {:?}",
            context.repaint_causes()
        );
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn commands_are_answered_while_the_window_is_minimized() {
        let (mut app, directory) = test_app("hidden_commands");
        std::env::set_var("POLYGRAM_MCP_CONNECTION", directory.join("connection.json"));
        let ctx = egui::Context::default();
        app.enable_mcp(&ctx).expect("start command channel");
        let text = std::fs::read_to_string(directory.join("connection.json")).expect("connection");
        std::env::remove_var("POLYGRAM_MCP_CONNECTION");
        let connection: serde_json::Value = serde_json::from_str(&text).expect("connection json");
        let answer = std::thread::spawn(move || {
            ureq::post(&format!("http://127.0.0.1:{}/rpc", connection["port"]))
                .set("Authorization", &format!("Bearer {}", connection["token"].as_str().unwrap()))
                .send_json(serde_json::json!({"method": "account_message", "params": {"kind": "device", "from": {"id": "a"}, "body": "x"}}))
                .expect("answer")
                .into_string()
                .expect("text")
        });
        let started = std::time::Instant::now();
        while !answer.is_finished() && started.elapsed().as_secs() < 10 {
            app.tick_hidden(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(answer.is_finished());
        assert!(answer.join().expect("client").contains("больше не сервер"));
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove hidden directory");
    }
}
