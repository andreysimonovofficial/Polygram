//! Автообновление установленного Polygram.
//!
//! Проверка и загрузка идут в фоне. Скачанная версия ставится сама, когда Polygram
//! свободен: работу человека, агента и производства обновление не прерывает.

mod download;
mod manifest;
pub(crate) mod window;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::app::backups::BackupKind;
use crate::app::log::LogCategory;
use crate::app::{paths, persistence, PolygramApp};
use manifest::Release;

/// Номер запущенной версии.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const CHECK_INTERVAL: Duration = Duration::from_secs(60);
/// После сбоя загрузки пауза дольше: установщик весит десятки мегабайт.
const RETRY_DOWNLOAD_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// Сколько должно быть тихо перед установкой без кнопки.
const QUIET_INTERVAL: Duration = Duration::from_secs(10);
/// Дольше этого открытые, но забытые настройки обновление не держат.
const SETTINGS_INTERVAL: Duration = Duration::from_secs(5 * 60);
const SETTINGS_FILE: &str = "updates.json";
const DOWNLOAD_DIR: &str = "updates";

/// Настройки обновления; хранятся отдельно от карты.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub(crate) automatic: bool,
    /// Версия, которую уже ставили без кнопки. Вторая попытка — только по кнопке,
    /// иначе неудачная установка перезапускала бы Polygram по кругу.
    attempted: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            automatic: true,
            attempted: None,
        }
    }
}

/// Что известно о новой версии.
#[derive(Clone, Debug, PartialEq)]
enum Stage {
    /// Новой версии нет.
    Current,
    /// Новая версия есть, установщик ещё не скачан.
    Available(Release),
    /// Установщик скачивается.
    Downloading(Release),
    /// Установщик скачан и проверен.
    Ready(Release, PathBuf),
}

enum Event {
    Checked(Result<Option<Release>, String>),
    Downloaded(Result<PathBuf, String>),
}

/// Состояние автообновления.
pub struct UpdateState {
    pub(crate) enabled: bool,
    pub(crate) settings: Settings,
    settings_path: PathBuf,
    directory: PathBuf,
    stage: Stage,
    receiver: Option<Receiver<Event>>,
    checking: bool,
    last_check_failed: bool,
    next_check: Instant,
    /// Последнее действие человека или агента.
    last_activity: Instant,
    /// Пользователь нажал «Обновить» до конца загрузки.
    install_requested: bool,
    /// Версия, уведомление о которой закрыто до следующего запуска.
    dismissed: Option<String>,
    error: Option<String>,
}

impl Default for UpdateState {
    fn default() -> Self {
        let state = Self::in_directory(paths::install_dir().is_some(), Path::new(""));
        if state.enabled {
            download::prune(&state.directory, CURRENT_VERSION);
        }
        state
    }
}

impl UpdateState {
    fn in_directory(enabled: bool, root: &Path) -> Self {
        let settings_path = root.join(SETTINGS_FILE);
        let settings = std::fs::read(&settings_path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Self {
            enabled,
            settings,
            settings_path,
            directory: root.join(DOWNLOAD_DIR),
            stage: Stage::Current,
            receiver: None,
            checking: false,
            last_check_failed: false,
            next_check: Instant::now(),
            last_activity: Instant::now(),
            install_requested: false,
            dismissed: None,
            error: None,
        }
    }

    pub(crate) fn set_automatic(&mut self, automatic: bool) {
        self.settings.automatic = automatic;
        self.save_settings();
    }

    fn save_settings(&mut self) {
        let saved = serde_json::to_vec(&self.settings)
            .map_err(|error| error.to_string())
            .and_then(|data| {
                std::fs::write(&self.settings_path, data).map_err(|error| error.to_string())
            });
        if let Err(error) = saved {
            self.error = Some(format!("Настройка не сохранена: {error}"));
        }
    }

    /// Откладывает установку без кнопки: в Polygram кто-то работает.
    pub(crate) fn note_activity(&mut self) {
        self.last_activity = Instant::now();
    }

    /// Скачанную версию можно поставить без кнопки, если её ещё не пробовали ставить.
    fn installs_itself(&self) -> bool {
        self.settings.automatic
            && matches!(&self.stage, Stage::Ready(release, _)
                if self.settings.attempted.as_ref() != Some(&release.version))
    }

    /// Просит проверить новую версию при ближайшем кадре.
    pub(crate) fn check_now(&mut self) {
        self.next_check = Instant::now();
        self.error = None;
    }

    fn run(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Event + Send + 'static) {
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        self.receiver = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint();
        });
    }

    fn start_download(&mut self, ctx: &egui::Context, release: Release) {
        let directory = self.directory.clone();
        self.error = None;
        self.stage = Stage::Downloading(release.clone());
        self.run(ctx, move || {
            Event::Downloaded(download::fetch(&release, &directory))
        });
    }

    /// Применяет ответ фонового потока. Ошибка проверки на экран не выводится.
    fn accept(&mut self, event: Event, now: Instant) -> Option<String> {
        match event {
            Event::Checked(Ok(found)) => {
                self.checking = false;
                self.last_check_failed = false;
                self.next_check = now + CHECK_INTERVAL;
                match (found, &self.stage) {
                    // Тот же проверенный установщик повторно не скачивается.
                    (Some(release), Stage::Ready(ready, _)) if *ready == release => {}
                    (Some(release), _) => self.stage = Stage::Available(release),
                    (None, _) => self.stage = Stage::Current,
                }
                None
            }
            Event::Checked(Err(error)) => {
                self.checking = false;
                self.next_check = now + CHECK_INTERVAL;
                // Без сети проверка падает каждую минуту: в журнал идёт только первый сбой.
                let repeated = std::mem::replace(&mut self.last_check_failed, true);
                (!repeated).then(|| format!("Проверка обновления не удалась: {error}"))
            }
            Event::Downloaded(result) => {
                let Stage::Downloading(release) = self.stage.clone() else {
                    return None;
                };
                match result {
                    Ok(path) => {
                        self.stage = Stage::Ready(release, path);
                        None
                    }
                    Err(error) => {
                        self.stage = Stage::Available(release);
                        // Автозагрузка повторится после следующей проверки.
                        self.next_check = now + RETRY_DOWNLOAD_INTERVAL;
                        if std::mem::take(&mut self.install_requested) {
                            self.error = Some(format!("Не удалось скачать обновление: {error}"));
                        }
                        Some(format!("Загрузка обновления не удалась: {error}"))
                    }
                }
            }
        }
    }

    /// Версия для уведомления. При автообновлении оно ждёт конца загрузки.
    fn notification(&self) -> Option<&Release> {
        let release = match &self.stage {
            Stage::Current => return None,
            Stage::Available(release) | Stage::Ready(release, _) => release,
            Stage::Downloading(release) if self.install_requested || !self.settings.automatic => {
                release
            }
            Stage::Downloading(_) => return None,
        };
        (self.dismissed.as_deref() != Some(release.version.as_str())).then_some(release)
    }
}

impl PolygramApp {
    /// Проверяет, скачивает и по просьбе пользователя ставит новую версию.
    pub(crate) fn tick_updates(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| !input.events.is_empty() || input.pointer.any_down()) {
            self.updates.note_activity();
        }
        self.advance_updates(ctx, false);
    }

    /// У свёрнутого окна ввод остаётся от последнего кадра, поэтому здесь он не читается.
    pub(crate) fn advance_updates(&mut self, ctx: &egui::Context, hidden: bool) {
        if !self.updates.enabled {
            return;
        }
        let event = self
            .updates
            .receiver
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok());
        if let Some(event) = event {
            self.updates.receiver = None;
            let checked = matches!(event, Event::Checked(_));
            if let Some(problem) = self.updates.accept(event, Instant::now()) {
                self.log_event(
                    LogCategory::Network,
                    "update_error",
                    None,
                    problem,
                    None,
                    None,
                    true,
                );
            }
            if let Stage::Available(release) = self.updates.stage.clone() {
                if checked && self.updates.settings.automatic {
                    self.updates.start_download(ctx, release);
                }
            }
        }
        if self.updates.receiver.is_none() && Instant::now() >= self.updates.next_check {
            self.updates.checking = true;
            self.updates
                .run(ctx, || Event::Checked(download::check(CURRENT_VERSION)));
        }
        if self.updates.install_requested && matches!(self.updates.stage, Stage::Ready(..)) {
            self.updates.install_requested = false;
            self.install_update_with(ctx, |path| spawn_installer(path, hidden));
        } else {
            self.install_when_free(ctx, |path| spawn_installer(path, hidden));
        }
    }

    /// Ставит скачанную версию без кнопки, если ничего не выполняется.
    fn install_when_free(
        &mut self,
        ctx: &egui::Context,
        spawn: impl FnOnce(&Path) -> std::io::Result<()>,
    ) {
        if !self.updates.installs_itself() || self.is_working() {
            return;
        }
        if let Stage::Ready(release, _) = &self.updates.stage {
            self.updates.settings.attempted = Some(release.version.clone());
            self.updates.save_settings();
        }
        self.install_update_with(ctx, spawn);
    }

    /// Идёт работа, которую перезапуск прервал бы или потерял.
    fn is_working(&self) -> bool {
        let dialogs = &self.dialogs;
        self.updates.last_activity.elapsed() < QUIET_INTERVAL
            || self.runs.creates_images()
            || self.voice.active()
            || self.voice.dictating()
            || self.voice.text_request_active()
            || self.meetings.call.is_some()
            || self
                .sidebar
                .meetings
                .values()
                .any(|meeting| meeting.round.is_some())
            || self.claude.working()
            || (self.settings_window.is_open()
                && self.updates.last_activity.elapsed() < SETTINGS_INTERVAL)
            || self.sidebar.editing_in_window()
            || self.actions.waiting()
            || self.rename.target.is_some()
            || self.sidebar.settings_target.is_some()
            || self.sidebar.editing_description
            || !self.sidebar.composer.trim().is_empty()
            || !self.sidebar.pending_attachments.is_empty()
            || dialogs.rename_target.is_some()
            || dialogs.edit_target.is_some()
            || dialogs.place_object_confirm.is_some()
            || dialogs.metric.is_some()
            || dialogs.delete_confirm.is_some()
            || dialogs.cover_modal_open
    }

    /// Кнопка «Обновить»: ставит скачанную версию или сначала докачивает её.
    pub(crate) fn request_update(&mut self, ctx: &egui::Context) {
        self.updates.install_requested = true;
        self.updates.error = None;
        if let Stage::Available(release) = self.updates.stage.clone() {
            self.updates.start_download(ctx, release);
        }
    }

    /// Проверенный установщик запускается только после сохранения карты и её копии.
    fn install_update_with(
        &mut self,
        ctx: &egui::Context,
        spawn: impl FnOnce(&Path) -> std::io::Result<()>,
    ) {
        let Stage::Ready(release, path) = self.updates.stage.clone() else {
            return;
        };
        if let Err(error) = download::verify_file(&path, &release) {
            let _ = std::fs::remove_file(&path);
            self.updates.stage = Stage::Available(release);
            self.updates.error = Some(format!("Обновление отменено: {error}"));
            return;
        }
        let result = persistence::backup_now(self, BackupKind::BeforeUpdate)
            .map_err(|error| format!("карта не сохранена: {error}"))
            .and_then(|_| {
                spawn(&path).map_err(|error| format!("установщик не запустился: {error}"))
            });
        match result {
            Ok(()) => Self::close_application(ctx),
            Err(error) => self.updates.error = Some(format!("Обновление отменено, {error}")),
        }
    }
}

/// Установщик сам дождётся закрытия Polygram и запустит новую версию.
/// /SILENT оставляет на экране только окно с полосой загрузки. Свёрнутый Polygram
/// и после обновления открывается свёрнутым.
fn spawn_installer(path: &Path, minimized: bool) -> std::io::Result<()> {
    std::process::Command::new(path)
        .args([
            "/SILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/POLYGRAMUPDATE=1",
        ])
        .args(minimized.then_some("/POLYGRAMMINIMIZED=1"))
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests;
