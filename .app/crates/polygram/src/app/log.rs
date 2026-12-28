//! Лог событий приложения Polygram.
//! Записывает события в память и в текстовый файл (один файл на сессию).
//! Отображается в боковой панели по кнопке «Открыть журнал» в разделе «Программа» настроек.

use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;

/// Категория события лога.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogCategory {
    /// События пользовательского интерфейса (клики, меню, панели).
    Ui,
    /// Изменения состояния приложения (объекты, показатели, соединения).
    State,
    /// Сетевые запросы и ответы.
    Network,
    /// Ошибки и исключения.
    Error,
}

impl LogCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            LogCategory::Ui => "ui",
            LogCategory::State => "state",
            LogCategory::Network => "network",
            LogCategory::Error => "error",
        }
    }

    pub fn color(&self) -> egui::Color32 {
        match self {
            LogCategory::Ui => egui::Color32::from_rgb(100, 181, 246),
            LogCategory::State => egui::Color32::from_rgb(166, 226, 46),
            LogCategory::Network => egui::Color32::from_rgb(255, 183, 77),
            LogCategory::Error => egui::Color32::from_rgb(244, 67, 54),
        }
    }
}

/// Одна запись лога.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: String,
    pub ts: String,
    pub cat: LogCategory,
    pub action: String,
    pub target: Option<String>,
    pub message: String,
    pub meta: Option<HashMap<String, serde_json::Value>>,
    pub trace_id: Option<String>,
}

impl LogEntry {
    pub fn new(
        id: String,
        cat: LogCategory,
        action: impl Into<String>,
        target: Option<&str>,
        message: impl Into<String>,
        meta: Option<HashMap<String, serde_json::Value>>,
        trace_id: Option<&str>,
    ) -> Self {
        let now = Local::now();
        Self {
            id,
            ts: now.format("%H:%M:%S%.3f").to_string(),
            cat,
            action: action.into(),
            target: target.map(|t| t.to_owned()),
            message: message.into(),
            meta,
            trace_id: trace_id.map(|t| t.to_owned()),
        }
    }

    /// Отформатировать запись как одну строку для отображения и записи в файл.
    pub fn format_line(&self) -> String {
        let target_part = self.target.as_deref().unwrap_or("-");
        let meta_part = self
            .meta
            .as_ref()
            .map(|m| {
                if m.is_empty() {
                    String::new()
                } else {
                    let pairs: Vec<String> = m
                        .iter()
                        .map(|(k, v)| format!("{}={}", k, v))
                        .collect();
                    format!(" [{}]", pairs.join(", "))
                }
            })
            .unwrap_or_default();
        let trace_part = self
            .trace_id
            .as_deref()
            .map(|t| format!(" [trace={}]", t))
            .unwrap_or_default();
        format!(
            "[{}] [{}] {} {} — {}{}{}",
            self.ts, self.cat.as_str(), self.action, target_part, self.message, meta_part, trace_part
        )
    }
}

/// Состояние лога: включён ли, записи, путь к файлу сессии, флаги скролла.
#[derive(Clone, Default)]
pub struct LogState {
    pub enabled: bool,
    pub entries: Vec<LogEntry>,
    pub session_id: String,
    pub log_file_path: Option<PathBuf>,
    pub entry_counter: u64,
    /// Скроллировать вниз при следующем рендере (установка при добавлении записи).
    pub scroll_to_bottom: bool,
    /// Пользователь вручную прокрутил вверх — не автоскроллировать новые записи.
    pub user_scrolled: bool,
}

impl LogState {
    pub fn new() -> Self {
        let session_id = format!(
            "{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        );
        let log_dir = PathBuf::from("logs");
        let _ = std::fs::create_dir_all(&log_dir);
        let log_file_path = log_dir.join(format!("session_{}.log", session_id));
        Self {
            enabled: false,
            entries: Vec::new(),
            session_id,
            log_file_path: Some(log_file_path),
            entry_counter: 0,
            scroll_to_bottom: false,
            user_scrolled: false,
        }
    }

    /// Добавить запись в лог (если лог включён).
    /// `auto_scroll` — автоматически прокручивать вниз после добавления.
    pub fn log(
        &mut self,
        cat: LogCategory,
        action: impl Into<String>,
        target: Option<&str>,
        message: impl Into<String>,
        meta: Option<HashMap<String, serde_json::Value>>,
        trace_id: Option<&str>,
        auto_scroll: bool,
    ) {
        if !self.enabled {
            return;
        }
        self.entry_counter += 1;
        let entry = LogEntry::new(
            format!("{}", self.entry_counter),
            cat,
            action.into(),
            target,
            message.into(),
            meta,
            trace_id,
        );
        self.entries.push(entry.clone());

        if auto_scroll {
            self.scroll_to_bottom = true;
            self.user_scrolled = false;
        }

        // Дописываем строку в файл сессии.
        if let Some(path) = &self.log_file_path {
            let line = entry.format_line();
            let _ = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut f| {
                    std::io::Write::write_all(&mut f, line.as_bytes())
                        .and_then(|_| f.write_all(b"\n"))
                });
        }
    }

    /// Переключить флаг включения лога. Возвращает новое состояние (вкл/выкл).
    pub fn toggle(&mut self) -> bool {
        self.enabled = !self.enabled;
        self.enabled
    }

    /// Отметить, что пользователь вручную прокрутил лог.
    pub fn mark_user_scrolled(&mut self) {
        self.user_scrolled = true;
        self.scroll_to_bottom = false;
    }

    /// Отрисовать боковую панель лога.
    pub fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        ui.vertical(|ui| {
            ui.heading("Лог");
            ui.separator();

            // Флаг «Активировать лог».
            let mut enabled = self.enabled;
            if crate::app::controls::checkbox(ui, &mut enabled, "Активировать лог").changed() {
                self.enabled = enabled;
                if enabled {
                    self.log(
                        LogCategory::Ui,
                        "toggle_log",
                        Some("Лог"),
                        "Лог включён",
                        None,
                        None,
                        true,
                    );
                }
            }

            ui.separator();

            // Область лога со скроллбаром, на всю высоту панели.
            let mut user_scrolled = false;
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    // Обнаружение прокрутки пользователем (колесо мыши над панелью лога).
                    if ui.input(|i| i.smooth_scroll_delta) != egui::Vec2::ZERO {
                        user_scrolled = true;
                    }

                    for entry in &self.entries {
                        ui.colored_label(entry.cat.color(), entry.format_line());
                    }

                    // Автоскролл вниз при новых записях, если пользователь не листал вверх.
                    if self.scroll_to_bottom && !self.user_scrolled {
                        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                    }
                });

            if user_scrolled {
                self.mark_user_scrolled();
            }
        });
    }
}
