use super::*;

#[test]
fn reads_python_diagnostic_status() {
    let status: VoiceStatus = serde_json::from_str(
        r#"{"mode":"gemini","state":"listening","last_heard":"Поли","response":"Слушаю","error":"","level":0.25,"pid":42,"updated_at":"now"}"#,
    )
    .expect("voice status");
    assert_eq!(status.mode, "gemini");
    assert_eq!(status.state, "listening");
    assert_eq!(status.last_heard, "Поли");
    assert_eq!(status.pid, 42);
    assert_eq!(status.level, 0.25);
}

#[test]
fn changing_stopped_voice_mode_clears_previous_error() {
    let mut state = VoiceState::default();
    assert_eq!(state.mode, VoiceMode::GeminiLive);
    state.status.error = "old error".to_owned();
    state.set_mode(VoiceMode::Local);
    assert_eq!(state.mode, VoiceMode::Local);
    assert_eq!(state.status.mode, "local");
    assert!(state.status.error.is_empty());
    assert!(!state.active());
}

#[test]
fn talk_action_always_selects_gemini_live() {
    let (mut app, directory) = crate::app::test_support::test_app("voice_talk_gemini_live");
    app.voice.set_mode(VoiceMode::Local);
    app.toggle_gemini_live();
    assert_eq!(app.voice.mode(), VoiceMode::GeminiLive);
    assert!(!app.voice.active());
    assert!(!app.voice.status.error.is_empty());
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove Gemini Live toggle test directory");
}

#[test]
fn voice_diagnostics_render_inside_sidebar_without_legacy_window() {
    let (app, directory) = crate::app::test_support::test_app("voice_sidebar_panel");
    let data = app.voice.panel_data();
    assert!(!data.active);
    assert!(!data.working);
    assert!(data.status_title.contains("Gemini Live"));

    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    polygram_canvas::register_inter_fonts(&context);
    let mut raw_input = egui::RawInput::default();
    raw_input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(400.0, 600.0),
    ));
    let mut output = context.run_ui(raw_input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| render_panel(ui, &data));
    });
    let text = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("МИКРОФОН"));
    assert!(text.contains("Слышу"));
    assert!(text.contains("Ответ Поли"));
    assert!(context
        .memory(|memory| memory.area_rect(egui::Id::unique("voice_control_window")))
        .is_none());
    output.textures_delta.clear();
    drop(app);
    std::fs::remove_dir_all(directory).expect("remove voice panel test directory");
}
