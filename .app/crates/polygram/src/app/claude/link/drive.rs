//! Google Диск владельца: подключение, копия заметок и возврат.
//!
//! Каждый компьютер ведёт на Диске собственную папку, поэтому компьютеры друг другу не мешают.
//! Решение описано в `docs/DECISIONS/ADR-027-google-drive-copy.md`.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local as Clock};
use egui::Ui;
use serde_json::json;

use super::account::{background, ready};
use super::api::{Api, Failure};
use super::drive_files::{copy, Disk, Found, Local, State};
use super::secure::random_id;
use crate::app::accounts::choice;
use crate::app::sidebar::{model::USER_ROOT_ID, notes};
use crate::app::{design, persistence, settings_window::Section, PolygramApp};

const EVERY: Duration = Duration::from_secs(3 * 60);
const RETRY: Duration = Duration::from_secs(10 * 60);
const STATE: &str = "Копия на Google Диске.json";

enum Answer {
    Page(Result<String, Failure>),
    Copied(Result<String, String>),
    Listed(Result<Vec<Found>, String>),
    Fetched(Result<notes::Imported, String>),
    Closed(Result<(), Failure>),
}

#[derive(Default)]
pub(super) struct Drive {
    waiting: Option<Receiver<Answer>>,
    next: Option<Instant>,
    folder: String,
    when: Option<DateTime<Clock>>,
    /// Папки, из которых можно вернуть заметки.
    copies: Option<Vec<Found>>,
    notice: String,
    #[cfg(test)]
    disk: Option<super::drive_files::tests::Fake>,
}

/// Часовой ключ к Диску.
fn open(api: &Api) -> Result<Disk, String> {
    let answer = api.drive("token").map_err(Failure::text)?;
    match answer["token"].as_str() {
        Some(token) => Ok(Disk::new(token.to_owned())),
        None if answer["linked"] == false => {
            Err("Доступ к Google Диску закрыт. Подключите его снова.".to_owned())
        }
        None => Err("Google сейчас не отвечает, копия продолжится сама.".to_owned()),
    }
}

impl Drive {
    fn opener(&self, api: Api) -> impl FnOnce() -> Result<Disk, String> + Send + 'static {
        #[cfg(test)]
        let fake = self.disk.clone();
        move || {
            #[cfg(test)]
            if let Some(fake) = fake {
                return Ok(fake.disk());
            }
            open(&api)
        }
    }

    /// Открывает страницу Google, где человек разрешает доступ.
    fn link(&mut self, api: Api) {
        self.start(move || {
            let page = api.drive("start").and_then(|answer| {
                let url = answer["url"]
                    .as_str()
                    .filter(|url| url.starts_with(super::api::ADDRESS))
                    .map(str::to_owned);
                url.ok_or_else(|| Failure::Other("Сервис аккаунта ответил непонятно.".to_owned()))
            });
            Answer::Page(page)
        });
    }

    fn start(&mut self, work: impl FnOnce() -> Answer + Send + 'static) {
        self.notice.clear();
        self.waiting = Some(background(work));
    }
}

impl PolygramApp {
    fn drive_linked(&self) -> bool {
        let account = &self.claude.links.account;
        account.signed_in()
            && account
                .listing
                .as_ref()
                .is_some_and(|listing| listing.drive)
    }

    pub(crate) fn tick_drive(&mut self, ctx: &egui::Context) {
        let drive = &mut self.claude.links.drive;
        match ready(ctx, &mut drive.waiting) {
            Some(Answer::Page(Ok(url))) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            Some(Answer::Copied(Ok(folder))) => {
                drive.folder = folder;
                drive.when = Some(Clock::now());
                drive.next = Some(Instant::now() + EVERY);
            }
            Some(Answer::Copied(Err(error))) => {
                drive.notice = error;
                drive.next = Some(Instant::now() + RETRY);
            }
            Some(Answer::Listed(Ok(copies))) => drive.copies = Some(copies),
            Some(Answer::Fetched(Ok(imported))) => {
                let names = self.note_names();
                let notes = &mut self.sidebar.notes;
                notes.adopt(USER_ROOT_ID, imported.at_home(&names));
                self.claude.links.drive.notice = std::mem::take(&mut notes.notice);
                persistence::save_now(self);
            }
            Some(Answer::Closed(Ok(()))) => {
                *drive = Drive::default();
                self.claude.links.account.refresh();
            }
            Some(Answer::Listed(Err(error)) | Answer::Fetched(Err(error))) => drive.notice = error,
            Some(Answer::Page(Err(error)) | Answer::Closed(Err(error))) => {
                drive.notice = error.text()
            }
            None => {}
        }
        let drive = &self.claude.links.drive;
        let resting = drive.waiting.is_some()
            || drive.copies.is_some()
            || drive.next.is_some_and(|next| Instant::now() < next);
        if resting
            || !self.drive_linked()
            || !self.claude.links.account.online()
            || persistence::is_frozen(self)
        {
            return;
        }
        let disk = &self.sidebar.notes.disk;
        let local = Local {
            root: disk.root().to_path_buf(),
            notes: disk
                .paths()
                .iter()
                .map(|(id, path)| (id.clone(), path.clone()))
                .collect(),
        };
        // Папка заметок ещё не прочитана.
        if local.root.as_os_str().is_empty() {
            return;
        }
        let saved = self.drive_state();
        let links = &mut self.claude.links;
        let Some(api) = links.account.api() else {
            return;
        };
        let email = links
            .account
            .listing
            .as_ref()
            .map(|listing| listing.email.clone())
            .unwrap_or_default();
        let computer = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Компьютер".to_owned());
        let title = format!(
            "Заметки Polygram ({computer}, {})",
            Clock::now().format("%d.%m.%Y")
        );
        let opened = links.drive.opener(api);
        links.drive.waiting = Some(background(move || {
            Answer::Copied(opened().and_then(|disk| {
                copy(&disk, &saved, &email, &title, &local).map_err(|error| error.text())
            }))
        }));
    }

    fn drive_state(&self) -> PathBuf {
        self.persistence.backups.dir().join(STATE)
    }
}

/// Строка карточки аккаунта; подробности остаются в «Резервных копиях».
pub(super) fn render_drive_row(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    let linked = app.drive_linked();
    let (mut allow, mut open) = (false, false);
    let about = if linked {
        "Копии заметок сохраняются сами"
    } else {
        "Копии заметок. Тот же аккаунт Google, отдельное разрешение"
    };
    choice(ui, &theme, "Google Диск", about, false, |ui| {
        if linked {
            open = crate::app::controls::plain(ui, "Копии").clicked();
        } else {
            allow = crate::app::controls::plain(ui, "Разрешить").clicked();
        }
    });
    let links = &mut app.claude.links;
    if !links.drive.notice.is_empty() {
        design::label(ui, &theme, &links.drive.notice);
    }
    if let Some(api) = links
        .account
        .api()
        .filter(|_| allow && links.drive.waiting.is_none())
    {
        links.drive.link(api);
    }
    if open {
        app.open_settings(Section::Backups);
    }
}

/// Часть раздела «Резервные копии».
pub(crate) fn render_drive(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    design::section_title(ui, &theme, "Заметки на Google Диске");
    if !app.claude.links.account.signed_in() {
        design::muted(
            ui,
            &theme,
            "Заметки не пропадут, даже если сломается компьютер. Сначала войдите через Google.",
        );
        ui.add_space(8.0);
        if crate::app::controls::plain(ui, "Войти").clicked() {
            app.open_settings(Section::Accounts);
        }
        return;
    }
    let linked = app.drive_linked();
    if app.claude.links.drive.folder.is_empty() && linked {
        app.claude.links.drive.folder = State::load(&app.drive_state()).folder;
    }
    let links = &mut app.claude.links;
    let (drive, api) = (&mut links.drive, links.account.api());
    let busy = drive.waiting.is_some();
    let state = match (&drive.when, linked) {
        (_, false) => "Заметки и вложения сохранятся на Ваш Google Диск обычными файлами. Polygram видит там только свои файлы.".to_owned(),
        _ if busy => "Сохраняю…".to_owned(),
        (Some(when), true) => format!("Последняя копия сегодня в {}. Удалённые заметки остаются в папке «Удалённые».", when.format("%H:%M")),
        (None, true) => "Копия обновляется сама, пока Polygram открыт.".to_owned(),
    };
    design::muted(ui, &theme, state);
    if !drive.notice.is_empty() {
        design::label(ui, &theme, &drive.notice);
    }
    ui.add_space(8.0);
    let Some(api) = api else { return };
    ui.horizontal_wrapped(|ui| {
        if !linked {
            if crate::app::controls::main(ui, "Подключить Google Диск").clicked() && !busy
            {
                drive.link(api);
            }
            return;
        }
        let folder = drive.folder.clone();
        if !folder.is_empty() && crate::app::controls::plain(ui, "Открыть на Диске").clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                "https://drive.google.com/drive/folders/{folder}"
            )));
        }
        if crate::app::controls::plain(ui, "Вернуть заметки").clicked() && !busy {
            let opened = drive.opener(api.clone());
            drive.start(move || {
                Answer::Listed(
                    opened().and_then(|disk| disk.copies().map_err(|error| error.text())),
                )
            });
        }
        if crate::app::controls::plain(ui, "Отключить").clicked() && !busy {
            drive.start(move || Answer::Closed(api.drive("unlink").map(|_| ())));
        }
    });
    render_return(app, ui.ctx());
}

fn render_return(app: &mut PolygramApp, ctx: &egui::Context) {
    let theme = app.canvas.theme;
    let files = app.sidebar.notes.files.clone();
    let links = &mut app.claude.links;
    let Some(copies) = &links.drive.copies else {
        return;
    };
    let (mut chosen, mut closed) = (None, false);
    egui::Modal::new(egui::Id::unique("return_drive_notes"))
        .backdrop_color(egui::Color32::from_black_alpha(128))
        .frame(design::window_frame(&theme))
        .show(ctx, |ui| {
            ui.set_width(460.0);
            egui::Frame::new()
                .inner_margin(egui::Margin::same(24))
                .show(ui, |ui| {
                    design::window_title(ui, &theme, "Вернуть заметки с Google Диска");
                    ui.add_space(12.0);
                    let text = if copies.is_empty() {
                        "На Диске пока нет копий заметок."
                    } else {
                        "Вернутся заметки, которых здесь нет. Нынешние не изменятся."
                    };
                    ui.add(egui::Label::new(text).wrap());
                    ui.add_space(12.0);
                    egui::ScrollArea::vertical()
                        .max_height(280.0)
                        .show(ui, |ui| {
                            for copy in copies {
                                ui.push_id(&copy.id, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if crate::app::controls::main(ui, "Вернуть")
                                                    .clicked()
                                                {
                                                    chosen = Some(copy.id.clone());
                                                }
                                                ui.with_layout(
                                                    egui::Layout::left_to_right(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.add(
                                                            egui::Label::new(&copy.name).truncate(),
                                                        )
                                                    },
                                                );
                                            },
                                        );
                                    });
                                });
                                ui.add_space(8.0);
                            }
                        });
                    ui.add_space(12.0);
                    closed = crate::app::controls::plain(ui, "Закрыть").clicked();
                });
        });
    if closed || chosen.is_some() {
        links.drive.copies = None;
    }
    let (Some(id), Some(api)) = (chosen, links.account.api()) else {
        return;
    };
    let opened = links.drive.opener(api);
    links.drive.start(move || {
        Answer::Fetched((|| {
            let place = std::env::temp_dir().join(format!("polygram-drive-{}", random_id()?));
            let imported = opened()
                .and_then(|disk| disk.fetch(&id, &place).map_err(|error| error.text()))
                .and_then(|()| notes::read_folder(&place, &files));
            let _ = std::fs::remove_dir_all(&place);
            imported
        })())
    });
}

impl Api {
    fn drive(&self, action: &str) -> Result<serde_json::Value, Failure> {
        self.call(&format!("drive/{action}"), &json!({}))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::{api::Listing, drive_files::tests::Fake};
    use super::*;
    use crate::app::test_support::{drawn, test_app};

    fn wait(app: &mut PolygramApp) {
        let context = egui::Context::default();
        for _ in 0..500 {
            app.tick_drive(&context);
            if app.claude.links.drive.waiting.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("Диск не ответил");
    }

    #[test]
    fn notes_reach_the_disk_and_return_to_their_departments() {
        let (mut app, directory) = test_app("drive");
        let add = |app: &mut PolygramApp| {
            app.apply_cmd(polygram_core::Command::AddObject {
                id: Some("d".to_owned()),
                name: "Маркетинг".to_owned(),
                kind: polygram_core::NodeKind::Department,
                author: None,
                at: Some([0, 0]),
                parent: None,
                direction: None,
                icon: None,
                description: None,
            });
        };
        add(&mut app);
        app.sidebar.notes.add("d", "План", "Текст плана");
        app.sidebar.notes.add(USER_ROOT_ID, "Моё", "Личное");
        app.store_notes();
        let fake = Fake::default();
        let link = |app: &mut PolygramApp, drive| {
            let links = &mut app.claude.links;
            links.account.api = Some(Api::with_transport(Arc::new(|_, _| Ok(json!({})))));
            links.account.listing = Some(Listing {
                email: "a@example.com".to_owned(),
                drive,
                ..Listing::default()
            });
            links.drive.disk = Some(fake.clone());
        };
        link(&mut app, false);
        wait(&mut app);
        assert!(
            fake.tree().is_empty(),
            "без согласия на Диск ничего не уходит"
        );
        assert!(drawn(&mut app, 600.0, render_drive).contains("Подключить Google Диск"));
        link(&mut app, true);
        wait(&mut app);
        let paths: Vec<String> = fake
            .tree()
            .into_keys()
            .map(|path| path.split_once('/').unwrap().1.to_owned())
            .collect();
        assert_eq!(paths, ["Маркетинг/План.md", "Моё.md"]);
        assert!(drawn(&mut app, 600.0, render_drive).contains("Последняя копия"));

        // Новый компьютер: карта с тем же отделом, заметок нет.
        let (mut fresh, other) = test_app("drive_fresh");
        add(&mut fresh);
        fresh.store_notes();
        link(&mut fresh, true);
        let place = fresh.sidebar.notes.files.clone();
        let disk = fake.disk();
        let copies = disk.copies().unwrap();
        fresh.claude.links.drive.start(move || {
            let folder = std::env::temp_dir().join(crate::app::id::unique_id("drive-back"));
            disk.fetch(&copies[0].id, &folder).unwrap();
            let read = notes::read_folder(&folder, &place);
            std::fs::remove_dir_all(folder).unwrap();
            Answer::Fetched(read)
        });
        for _ in 0..500 {
            fresh.tick_drive(&egui::Context::default());
            if !fresh.sidebar.notes.items().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut found: Vec<(String, String)> = fresh
            .sidebar
            .notes
            .items()
            .values()
            .map(|note| (note.owner.clone(), note.text.clone()))
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                ("d".to_owned(), "Текст плана".to_owned()),
                (USER_ROOT_ID.to_owned(), "Личное".to_owned())
            ]
        );
        wait(&mut fresh);
        drop((app, fresh));
        std::fs::remove_dir_all(directory).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }
}
