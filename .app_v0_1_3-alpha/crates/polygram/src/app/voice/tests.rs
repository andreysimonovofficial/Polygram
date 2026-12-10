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
    assert!(!state.settings_open);
    state.status.error = "old error".to_owned();
    state.set_mode(VoiceMode::Local);
    assert_eq!(state.mode, VoiceMode::Local);
    assert_eq!(state.status.mode, "local");
    assert!(state.status.error.is_empty());
}

#[test]
fn voice_control_window_is_visible_when_opened() {
    let context = egui::Context::default();
    context.set_pixels_per_point(1.0);
    let mut app = PolygramApp::new();
    app.engine = polygram_core::Engine::new();
    app.sources = crate::app::sources::SourcesState::new();
    app.sync_canvas_from_engine();
    app.open_voice();
    let mut raw_input = egui::RawInput::default();
    raw_input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(1280.0, 800.0),
    ));
    let mut output = context.run_ui(raw_input.clone(), |ctx| {
        render(&mut app, ctx);
    });
    output.textures_delta.clear();
    let panel_rect = context
        .memory(|memory| memory.area_rect(egui::Id::new("voice_control_window")))
        .expect("voice panel rect");
    assert!(!app.voice.active());
    assert!(!app.voice.settings_open);

    let gear_position = egui::pos2(panel_rect.right() - 70.0, panel_rect.top() + 34.0);
    raw_input.events = vec![
        egui::Event::PointerMoved(gear_position),
        egui::Event::PointerButton {
            pos: gear_position,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        },
    ];
    let mut output = context.run_ui(raw_input.clone(), |ctx| {
        render(&mut app, ctx);
    });
    output.textures_delta.clear();
    raw_input.events = vec![egui::Event::PointerButton {
        pos: gear_position,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::default(),
    }];
    let mut output = context.run_ui(raw_input.clone(), |ctx| {
        render(&mut app, ctx);
    });
    output.textures_delta.clear();
    raw_input.events = vec![egui::Event::PointerButton {
        pos: gear_position,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::default(),
    }];
    let mut output = context.run_ui(raw_input.clone(), |ctx| {
        render(&mut app, ctx);
    });
    output.textures_delta.clear();
    raw_input.events = vec![egui::Event::PointerButton {
        pos: gear_position,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::default(),
    }];
    let mut output = context.run_ui(raw_input, |ctx| {
        render(&mut app, ctx);
    });
    output.textures_delta.clear();
    assert!(
        app.voice.settings_open,
        "panel={panel_rect:?}, click={gear_position:?}, open={}",
        app.voice.open
    );
}
