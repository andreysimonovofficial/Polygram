//! Видимое управление локальной Поли или Gemini Live, микрофоном и диагностикой.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::{design, PolygramApp};

/// Выбранный голосовой контур; автономный режим остаётся режимом по умолчанию.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum VoiceMode {
    #[default]
    Local,
    GeminiLive,
}

impl VoiceMode {
    /// Аргумент командной строки локального посредника.
    fn argument(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::GeminiLive => "gemini",
        }
    }

    /// Понятное название режима в окне Поли.
    fn title(self) -> &'static str {
        match self {
            Self::Local => "Локально",
            Self::GeminiLive => "Gemini Live",
        }
    }
}

/// Диагностика, которую локальный посредник атомарно пишет в JSON.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct VoiceStatus {
    #[serde(default)]
    pub mode: String,
    pub state: String,
    pub last_heard: String,
    pub response: String,
    pub error: String,
    pub level: f32,
    pub pid: u32,
    pub updated_at: String,
}

/// Процесс прослушивания и состояние окна; голосовой режим по умолчанию выключен.
pub struct VoiceState {
    pub open: bool,
    mode: VoiceMode,
    child: Option<Child>,
    status: VoiceStatus,
    last_read: Option<Instant>,
}

impl Default for VoiceState {
    fn default() -> Self {
        Self {
            open: false,
            mode: VoiceMode::Local,
            child: None,
            status: VoiceStatus {
                state: "stopped".to_owned(),
                ..VoiceStatus::default()
            },
            last_read: None,
        }
    }
}

impl VoiceState {
    fn active(&self) -> bool {
        self.child.is_some()
    }

    fn start(&mut self) {
        if self.active() {
            return;
        }
        let python = PathBuf::from("voice/.venv/Scripts/python.exe");
        let script = PathBuf::from("voice/polygram_voice.py");
        if !python.exists() || !script.exists() {
            self.fail("Сначала выполните voice\\setup.ps1".to_owned());
            return;
        }
        match self.mode {
            VoiceMode::Local => {
                let model = PathBuf::from("voice/models/vosk-model-small-ru-0.22");
                if !model.exists() {
                    self.fail("Сначала выполните voice\\setup.ps1".to_owned());
                    return;
                }
            }
            VoiceMode::GeminiLive => {
                let key_present = std::env::var_os("GEMINI_API_KEY")
                    .is_some_and(|key| !key.is_empty())
                    || std::env::var_os("GOOGLE_API_KEY").is_some_and(|key| !key.is_empty());
                if !key_present {
                    self.fail(
                        "Задайте GEMINI_API_KEY в переменных среды Windows и перезапустите Polygram. Локальный режим работает без ключа."
                            .to_owned(),
                    );
                    return;
                }
            }
        }
        let log = std::fs::create_dir_all("logs").and_then(|_| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("logs/voice.log")
        });
        let log = match log {
            Ok(log) => log,
            Err(error) => {
                self.fail(format!("Не удалось открыть журнал Поли: {error}"));
                return;
            }
        };
        let stderr = match log.try_clone() {
            Ok(stderr) => stderr,
            Err(error) => {
                self.fail(error.to_string());
                return;
            }
        };
        let _ = std::fs::remove_file("logs/voice-status.json");
        let mut command = Command::new(python);
        command
            .arg(script)
            .args(["--mode", self.mode.argument()])
            .current_dir(std::env::current_dir().unwrap_or_default())
            .env("PYTHONIOENCODING", "utf-8")
            .env("POLYGRAM_VOICE_STATUS", "logs/voice-status.json")
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(stderr));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        match command.spawn() {
            Ok(child) => {
                self.child = Some(child);
                self.status = VoiceStatus {
                    mode: self.mode.argument().to_owned(),
                    state: "starting".to_owned(),
                    ..VoiceStatus::default()
                };
                self.last_read = None;
                self.open = true;
            }
            Err(error) => self.fail(format!("Не удалось запустить Поли: {error}")),
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let pid = child.id().to_string();
            let result = Command::new("taskkill")
                .args(["/PID", &pid, "/T", "/F"])
                .status();
            if result.is_err() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        self.status.state = "stopped".to_owned();
        self.status.error.clear();
        self.status.level = 0.0;
        self.last_read = None;
        let _ = std::fs::remove_file("logs/voice-status.json");
    }

    fn toggle(&mut self) {
        if self.active() {
            self.stop();
        } else {
            self.start();
        }
    }

    /// Переключает контур только в остановленном состоянии и очищает старую ошибку.
    fn set_mode(&mut self, mode: VoiceMode) {
        if self.active() || self.mode == mode {
            return;
        }
        self.mode = mode;
        self.status = VoiceStatus {
            mode: mode.argument().to_owned(),
            state: "stopped".to_owned(),
            ..VoiceStatus::default()
        };
        self.last_read = None;
        let _ = std::fs::remove_file("logs/voice-status.json");
    }

    fn tick(&mut self) {
        if self
            .last_read
            .is_some_and(|last| last.elapsed() < Duration::from_millis(200))
        {
            return;
        }
        self.last_read = Some(Instant::now());
        if let Ok(text) = std::fs::read_to_string("logs/voice-status.json") {
            if let Ok(status) = serde_json::from_str::<VoiceStatus>(&text) {
                self.status = status;
            }
        }
        let exited = self
            .child
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten())
            .is_some();
        if exited {
            self.child = None;
            self.status.level = 0.0;
            if self.status.error.is_empty() {
                self.status.state = "stopped".to_owned();
            }
        }
    }

    fn fail(&mut self, error: String) {
        self.status.state = "error".to_owned();
        self.status.error = error;
        self.open = true;
        let _ = std::fs::remove_file("logs/voice-status.json");
    }

    fn state_text(&self) -> &str {
        if !self.active() && self.status.error.is_empty() {
            return "Выключена";
        }
        match self.status.state.as_str() {
            "starting" => "Запускается",
            "connecting" => "Подключается",
            "reconnecting" => "Переподключается",
            "loading_model" => "Загружает русскую модель",
            "listening" => "Слушает",
            "armed" => "Ждёт команду",
            "executing" => "Выполняет команду",
            "speaking" => "Отвечает",
            "error" => "Ошибка",
            "stopped" => "Остановлена",
            _ => "Проверьте статус",
        }
    }

    /// Название активного контура и его текущее состояние для индикатора.
    fn status_title(&self) -> String {
        format!("{} · {}", self.mode.title(), self.state_text())
    }
}

impl PolygramApp {
    /// Обновляет диагностику Поли и обнаруживает завершение её процесса.
    pub(crate) fn tick_voice(&mut self) {
        self.voice.tick();
    }

    /// Открывает окно управления Поли из меню настроек.
    pub(crate) fn open_voice(&mut self) {
        self.voice.open = true;
    }

    /// Останавливает микрофон при закрытии приложения.
    pub(crate) fn stop_voice(&mut self) {
        self.voice.stop();
    }
}

/// Рисует постоянный индикатор и окно включения с последней слышимой фразой.
pub fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    let mut open = app.voice.open;
    let mut toggle = false;
    let mut selected_mode = app.voice.mode;
    if app.voice.active() && !open {
        egui::Area::new(egui::Id::new("voice_activity_indicator"))
            .fixed_pos(egui::pos2(16.0, 16.0))
            .show(ctx, |ui| {
                let text = format!("● Поли · {}", app.voice.status_title());
                if design::secondary_button(ui, &app.canvas.theme, text).clicked() {
                    open = true;
                }
            });
    }
    if open {
        let screen = ctx.viewport_rect();
        egui::Window::new("")
            .id(egui::Id::new("voice_control_window"))
            .title_bar(false)
            .drag_area(egui::containers::WindowDrag::Off)
            .frame(design::window_frame(&app.canvas.theme))
            .default_pos(egui::pos2((screen.right() - 380.0).max(16.0), 70.0))
            .default_size([360.0, 470.0])
            .min_size([320.0, 300.0])
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                let theme = &app.canvas.theme;
                egui::Frame::new()
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            design::window_title(ui, theme, "Поли");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if design::icon_button(
                                        ui,
                                        theme,
                                        egui_lucide::Lucide::X,
                                        "Скрыть",
                                    )
                                    .clicked()
                                    {
                                        open = false;
                                    }
                                },
                            );
                        });
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            let color = if !app.voice.status.error.is_empty() {
                                theme.status_deficit
                            } else if app.voice.active() {
                                theme.status_ok
                            } else {
                                theme.text_muted
                            };
                            design::status_dot(ui, color);
                            design::section_title(ui, theme, app.voice.status_title());
                        });
                        ui.add_space(16.0);
                        design::muted(ui, theme, "Режим");
                        ui.add_enabled_ui(!app.voice.active(), |ui| {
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
                        design::muted(ui, theme, "Микрофон");
                        ui.add(
                            egui::ProgressBar::new(app.voice.status.level.clamp(0.0, 1.0))
                                .fill(theme.accent),
                        );
                        ui.add_space(16.0);
                        design::muted(ui, theme, "Слышу");
                        design::label(
                            ui,
                            theme,
                            if app.voice.status.last_heard.is_empty() {
                                "—"
                            } else {
                                &app.voice.status.last_heard
                            },
                        );
                        ui.add_space(12.0);
                        design::muted(ui, theme, "Ответ Поли");
                        design::label(
                            ui,
                            theme,
                            if app.voice.status.response.is_empty() {
                                "—"
                            } else {
                                &app.voice.status.response
                            },
                        );
                        if !app.voice.status.error.is_empty() {
                            ui.add_space(12.0);
                            ui.colored_label(theme.status_deficit, &app.voice.status.error);
                        }
                        ui.add_space(20.0);
                        let button = if app.voice.active() {
                            design::secondary_button(ui, theme, "Отключить Поли")
                        } else {
                            design::primary_button(ui, theme, "Включить Поли")
                        };
                        if button.clicked() {
                            toggle = true;
                        }
                        ui.add_space(12.0);
                        let hint = match selected_mode {
                            VoiceMode::Local => {
                                "Скажите: «Поли, создай процесс Проверка голоса»."
                            }
                            VoiceMode::GeminiLive => {
                                "Говорите естественно. Поли ответит голосом и сможет изменить карту."
                            }
                        };
                        design::muted(ui, theme, hint);
                    });
            });
    }
    app.voice.open = open;
    app.voice.set_mode(selected_mode);
    if toggle {
        app.voice.toggle();
    }
}

#[cfg(test)]
mod tests {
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
        state.status.error = "old error".to_owned();
        state.set_mode(VoiceMode::GeminiLive);
        assert_eq!(state.mode, VoiceMode::GeminiLive);
        assert_eq!(state.status.mode, "gemini");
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
        let mut output = context.run_ui(raw_input, |ctx| {
            render(&mut app, ctx);
        });
        output.textures_delta.clear();
        assert!(context
            .memory(|memory| memory.area_rect(egui::Id::new("voice_control_window")))
            .is_some());
        assert!(!app.voice.active());
    }
}
