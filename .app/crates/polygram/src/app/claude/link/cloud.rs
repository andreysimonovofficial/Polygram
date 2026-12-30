//! Копии карты в интернете: карта восстановится, даже если пропадут все компьютеры владельца.
//!
//! Отправляет сервер, а без него — этот компьютер. Решение: `docs/DECISIONS/ADR-017-internet-backups.md`.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use egui::Ui;
use serde::Deserialize;
use serde_json::json;

use super::account::{background, ready};
use super::api::{Api, Failure};
use super::secure::random_id;
use crate::app::guide;
use crate::app::shared_map::{self, hash};
use crate::app::{design, persistence, settings_window::Section, PolygramApp};

const HOUR: Duration = Duration::from_secs(3600);
/// Столько копий видно сразу, остальные — по кнопке.
const SHOWN: usize = 5;
const RETRY: Duration = Duration::from_secs(10 * 60);
const PART: usize = 700 * 1024;
const MAX_PARTS: usize = 64;
/// Распакованная копия больше этого — повреждённая или чужая.
const MAX_COPY: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Copy {
    id: String,
    /// Миллисекунды с 1970 года.
    created: i64,
    device: String,
}

impl Copy {
    fn time(&self) -> String {
        chrono::DateTime::from_timestamp_millis(self.created)
            .map(|time| {
                time.with_timezone(&chrono::Local)
                    .format("%d.%m.%Y %H:%M")
                    .to_string()
            })
            .unwrap_or_default()
    }
}

enum Answer {
    Listed(Result<Vec<Copy>, Failure>),
    /// Отпечаток отправленной карты.
    Sent(String, Result<Vec<Copy>, Failure>),
    Fetched(Result<PathBuf, String>),
}

#[derive(Default)]
pub(super) struct Cloud {
    copies: Vec<Copy>,
    waiting: Option<Receiver<Answer>>,
    pub(super) next: Option<Instant>,
    confirm: Option<Copy>,
    confirm_clear: bool,
    show_all: bool,
    notice: String,
}

fn unclear() -> Failure {
    Failure::Other("Копия в интернете не читается.".to_owned())
}

fn list(api: &Api) -> Result<Vec<Copy>, Failure> {
    let answer = api.backup("list", &json!({}))?;
    serde_json::from_value(answer["backups"].clone()).map_err(|_| unclear())
}

fn send(api: &Api, copy: &[u8]) -> Result<Vec<Copy>, Failure> {
    use base64::Engine as _;
    let failed = |error: String| Failure::Other(format!("Копия не подготовлена: {error}"));
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    packed
        .write_all(copy)
        .map_err(|error| failed(error.to_string()))?;
    let packed = packed.finish().map_err(|error| failed(error.to_string()))?;
    let parts = packed.len().div_ceil(PART);
    if parts > MAX_PARTS {
        return Err(failed("карта слишком большая".to_owned()));
    }
    let id = random_id().map_err(failed)?;
    for (part, data) in packed.chunks(PART).enumerate() {
        let data = base64::engine::general_purpose::STANDARD.encode(data);
        api.backup(
            "put",
            &json!({ "id": id, "part": part, "data": data, "last": part + 1 == parts }),
        )?;
    }
    list(api)
}

fn fetch(api: &Api, id: &str) -> Result<PathBuf, String> {
    use base64::Engine as _;
    let mut packed = Vec::new();
    for part in 0..MAX_PARTS {
        let answer = api
            .backup("get", &json!({ "id": id, "part": part }))
            .map_err(Failure::text)?;
        let data = answer["data"].as_str().unwrap_or_default();
        packed.extend(
            base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|_| unclear().text())?,
        );
        if answer["last"] == true {
            let mut copy = Vec::new();
            flate2::read::GzDecoder::new(packed.as_slice())
                .take(MAX_COPY)
                .read_to_end(&mut copy)
                .map_err(|_| unclear().text())?;
            let path =
                std::env::temp_dir().join(format!("polygram-internet-{}.json", random_id()?));
            std::fs::write(&path, copy).map_err(|error| format!("Копия не записана: {error}"))?;
            return Ok(path);
        }
    }
    Err(unclear().text())
}

impl PolygramApp {
    pub(crate) fn tick_internet_backups(&mut self, ctx: &egui::Context) {
        let links = &mut self.claude.links;
        match ready(ctx, &mut links.cloud.waiting) {
            Some(Answer::Listed(Ok(copies))) => links.cloud.copies = copies,
            Some(Answer::Sent(sent, Ok(copies))) => {
                links.cloud.copies = copies;
                links.cloud.notice.clear();
                links.map.remember_backup(sent);
            }
            Some(Answer::Listed(Err(error)) | Answer::Sent(_, Err(error))) => {
                links.cloud.notice = error.text();
                links.cloud.next = Some(Instant::now() + RETRY);
            }
            Some(Answer::Fetched(Ok(path))) => {
                if let Err(error) = self.restore_backup(ctx, &path) {
                    self.claude.links.cloud.notice = error;
                }
                let _ = std::fs::remove_file(path);
                return;
            }
            Some(Answer::Fetched(Err(error))) => links.cloud.notice = error,
            None => {}
        }
        let links = &mut self.claude.links;
        let now = Instant::now();
        // Когда сервер на связи, карту отправляет он: вторая такая же копия не нужна.
        if !self.sidebar.internet_backups
            || links.cloud.waiting.is_some()
            || links.cloud.next.is_some_and(|next| now < next)
            || links.ready()
            || persistence::is_frozen(self)
        {
            return;
        }
        let links = &mut self.claude.links;
        let Some(api) = links.account.api().filter(|_| links.account.online()) else {
            return;
        };
        links.cloud.next = Some(now + HOUR);
        let print = hash(&json!(shared_map::manifest(&shared_map::capture(self))));
        if self.engine.command_journal().is_empty() || self.claude.links.map.last_backup() == print
        {
            return;
        }
        match persistence::copy_for_internet(self) {
            Ok(copy) => {
                self.claude.links.cloud.waiting =
                    Some(background(move || Answer::Sent(print, send(&api, &copy))))
            }
            Err(error) => self.claude.links.cloud.notice = error,
        }
    }

    /// Раздел «Резервные копии» открыли: список мог измениться на другом компьютере.
    pub(crate) fn refresh_internet_backups(&mut self) {
        let links = &mut self.claude.links;
        links.cloud.confirm_clear = false;
        links.cloud.show_all = false;
        if let Some(api) = links
            .account
            .api()
            .filter(|_| links.cloud.waiting.is_none())
        {
            links.cloud.waiting = Some(background(move || Answer::Listed(list(&api))));
        }
    }
}

/// Часть раздела «Резервные копии».
pub(crate) fn render_internet_backups(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    design::section_title(ui, &theme, "Копии в интернете");
    if !app.claude.links.account.signed_in() {
        design::muted(
            ui,
            &theme,
            "Карта восстановится, даже если пропадут все компьютеры. Сначала войдите через Google.",
        );
        ui.add_space(8.0);
        if crate::app::controls::plain(ui, "Войти").clicked() {
            app.open_settings(Section::Accounts);
        }
        return;
    }
    let choice = crate::app::controls::checkbox(
        ui,
        &mut app.sidebar.internet_backups,
        "Хранить копии карты в интернете",
    );
    guide::mark_response(ui, "setting:internet_backups", &choice);
    if choice.changed() {
        app.claude.links.cloud.next = None;
    }
    design::muted(
        ui,
        &theme,
        "Карта восстановится, даже если пропадут все компьютеры: достаточно войти через Google на новом. \
         Копии зашифрованы, ключ хранит сервис Polygram.",
    );
    let enabled = app.sidebar.internet_backups;
    let cloud = &mut app.claude.links.cloud;
    if !cloud.notice.is_empty() {
        design::label(ui, &theme, &cloud.notice);
    }
    ui.add_space(8.0);
    let busy = cloud.waiting.is_some();
    if cloud.copies.is_empty() {
        let state = if busy {
            "Проверяю…"
        } else {
            "Копий в интернете пока нет."
        };
        design::muted(ui, &theme, state);
    }
    let shown = if cloud.show_all {
        cloud.copies.len()
    } else {
        SHOWN
    };
    for copy in cloud.copies.iter().take(shown) {
        ui.push_id(&copy.id, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    design::label(ui, &theme, copy.time());
                    design::muted(ui, &theme, &copy.device);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::app::controls::plain(ui, "Восстановить").clicked() {
                        cloud.confirm = Some(copy.clone());
                    }
                });
            });
            ui.separator();
        });
    }
    if cloud.copies.len() > shown && crate::app::controls::plain(ui, "Показать все").clicked()
    {
        cloud.show_all = true;
    }
    if !enabled && !cloud.copies.is_empty() && !busy {
        let text = if cloud.confirm_clear {
            "Точно удалить все? Вернуть их нельзя"
        } else {
            "Удалить копии из интернета"
        };
        if crate::app::controls::plain(ui, text).clicked() {
            if cloud.confirm_clear {
                if let Some(api) = app.claude.links.account.api() {
                    let clear = move || {
                        Answer::Listed(api.backup("clear", &json!({})).and_then(|_| list(&api)))
                    };
                    app.claude.links.cloud.waiting = Some(background(clear));
                }
            }
            let cloud = &mut app.claude.links.cloud;
            cloud.confirm_clear = !cloud.confirm_clear;
        }
    }
    render_confirmation(app, ui.ctx());
}

fn render_confirmation(app: &mut PolygramApp, ctx: &egui::Context) {
    let theme = app.canvas.theme;
    let links = &mut app.claude.links;
    let Some(copy) = links.cloud.confirm.clone() else {
        return;
    };
    let mut answer = None;
    egui::Modal::new(egui::Id::new("restore_internet_backup"))
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .frame(design::window_frame(&theme))
        .show(ctx, |ui| {
            ui.set_width(420.0);
            egui::Frame::new().inner_margin(egui::Margin::same(24)).show(ui, |ui| {
                design::window_title(ui, &theme, "Восстановить карту из интернета");
                ui.add_space(12.0);
                let text = format!(
                    "Карта вернётся к состоянию от {}. Нынешняя сначала сохранится копией, затем Polygram перезапустится. \
                     Если у Вас есть сервер, карта вернётся на всех компьютерах.",
                    copy.time()
                );
                ui.add(egui::Label::new(text).wrap());
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if crate::app::controls::main(ui, "Восстановить").clicked() {
                        answer = Some(true);
                    }
                    if crate::app::controls::plain(ui, "Отмена").clicked() {
                        answer = Some(false);
                    }
                });
            });
        });
    if answer.is_some() {
        links.cloud.confirm = None;
    }
    if answer == Some(true) {
        if let Some(api) = links.account.api() {
            links.cloud.notice = "Забираю копию…".to_owned();
            links.cloud.waiting = Some(background(move || Answer::Fetched(fetch(&api, &copy.id))));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::Value;

    use super::*;

    #[test]
    fn a_copy_returns_from_the_internet_unchanged() {
        let parts: Arc<Mutex<Vec<Value>>> = Arc::default();
        let stored = parts.clone();
        let api = Api::with_transport(Arc::new(move |path, body| {
            let mut parts = stored.lock().unwrap();
            match path {
                "backup/put" => {
                    assert_eq!(body["part"], parts.len());
                    parts.push(body["data"].clone());
                    Ok(json!({ "ok": true }))
                }
                "backup/get" => {
                    let part = body["part"].as_u64().unwrap() as usize;
                    Ok(json!({ "data": parts[part], "last": part + 1 == parts.len() }))
                }
                _ => Ok(
                    json!({ "backups": [{ "id": "1", "created": 0, "size": 1, "device": "Ноутбук" }] }),
                ),
            }
        }));
        // Случайные байты не сжимаются, поэтому копия идёт несколькими частями.
        let copy: Vec<u8> = (0..1_800_000).map(|_| rand::random::<u8>()).collect();
        assert_eq!(send(&api, &copy).unwrap()[0].device, "Ноутбук");
        assert_eq!(parts.lock().unwrap().len(), 3);
        let path = fetch(&api, "1").unwrap();
        assert!(std::fs::read(&path).unwrap() == copy);
        std::fs::remove_file(path).unwrap();
        parts.lock().unwrap()[0] = json!("AAAA");
        assert!(fetch(&api, "1").is_err());
    }

    #[test]
    fn copies_are_sent_only_with_consent_and_only_when_the_map_changed() {
        let (mut app, directory) = crate::app::test_support::test_app("internet_backups");
        let calls: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen = calls.clone();
        app.claude.links.account.api = Some(Api::with_transport(Arc::new(move |path, _| {
            seen.lock().unwrap().push(path.to_owned());
            Ok(json!({ "backups": [] }))
        })));
        app.apply_cmd(polygram_core::Command::AddMetricDef {
            id: Some("d".to_owned()),
            name: "Доля".to_owned(),
            kind: Default::default(),
            unit: String::new(),
            api: None,
        });
        let context = egui::Context::default();
        let run = |app: &mut PolygramApp| {
            app.claude.links.cloud.next = None;
            for _ in 0..40 {
                app.tick_internet_backups(&context);
                std::thread::sleep(Duration::from_millis(3));
            }
            std::mem::take(&mut *calls.lock().unwrap())
        };
        assert!(run(&mut app).is_empty());
        app.sidebar.internet_backups = true;
        assert_eq!(run(&mut app), ["backup/put", "backup/list"]);
        assert!(run(&mut app).is_empty());
        app.sidebar.poly_description = "Новое".to_owned();
        assert_eq!(run(&mut app), ["backup/put", "backup/list"]);
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
