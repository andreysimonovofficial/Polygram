//! Раздел настроек «Ключи»: все ключи этого компьютера, кто ими пользуется и какие пора заменить.
//!
//! Сами ключи лежат в хранилище Windows и на экран не выводятся. Список рассчитан на тысячи строк:
//! он собирается один раз на изменение, а рисуется только видимая часть.

use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver};

use egui::{Align, CornerRadius, Layout, Rect, Sense, Ui, Vec2};
use egui_lucide::Lucide;
use polygram_canvas::Theme;

use super::accounts::{steps, Page};
use super::settings_window::Section;
use super::sources::{
    catalog::{needs_key, Service},
    model::AuthMode,
    window::source_name,
};
use super::voice::key_store;
use super::{design, persistence, PolygramApp};

const ROW: f32 = 60.0;
/// Больше стольких ключей — появляются поиск и выбор сервиса.
const SEARCH_FROM: usize = 8;

/// Чей это ключ.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Kind {
    Account(Page),
    /// Ключ подключений; внутри — его номер в хранилище.
    Source(String),
}

#[derive(Clone, Debug)]
struct Row {
    kind: Kind,
    name: String,
    service: &'static str,
    icon: Lucide,
    users: Vec<String>,
    trouble: Option<&'static str>,
}

#[derive(Default)]
pub(crate) struct Keys {
    rows: Vec<Row>,
    /// Состояние, из которого собраны строки.
    built: Option<(u64, usize)>,
    /// Ключи подключений, которые есть на этом компьютере; `None`, пока хранилище читается.
    present: Option<HashSet<String>>,
    reading: Option<Receiver<HashSet<String>>>,
    stale: bool,
    search: String,
    service: Option<&'static str>,
    only_trouble: bool,
    open: Option<Kind>,
    /// Новый ключ: сервис выбран или ещё нет.
    adding: Option<Option<Service>>,
    input: String,
    removing: bool,
    notice: String,
}

impl Keys {
    /// Ключ пришёл с другого компьютера: список перечитывает хранилище, набранное человеком остаётся.
    pub(crate) fn read_again(&mut self) {
        self.stale = true;
    }

    /// Открыта страница одного ключа, а не список.
    pub(crate) fn has_page(&self) -> bool {
        self.open.is_some() || self.adding.is_some()
    }
}

impl PolygramApp {
    /// Открывает раздел заново и перечитывает хранилище, не задерживая окно.
    pub(crate) fn refresh_keys(&mut self) {
        self.keys = Keys::default();
        self.read_keys();
    }

    fn read_keys(&mut self) {
        let references = self.sources.registry().key_references();
        let (sender, receiver) = channel();
        self.keys.reading = Some(receiver);
        self.keys.stale = false;
        std::thread::spawn(move || {
            let _ = sender.send(
                references
                    .into_iter()
                    .filter(|reference| key_store::has_source_secret(reference))
                    .collect(),
            );
        });
    }

    /// Раздел «Ключи» показывается, когда в нём есть что показать.
    pub(crate) fn has_keys(&self) -> bool {
        self.voice.poly_key().is_some()
            || self.claude.has_key()
            || self.sources.registry().has_key_references()
    }

    fn key_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut account = |page, service, icon, user: &str, trouble| {
            rows.push(Row {
                kind: Kind::Account(page),
                name: service_name(service),
                service,
                icon,
                users: vec![user.to_owned()],
                trouble,
            });
        };
        if self.voice.poly_key().is_some() {
            account(Page::Gemini, "Gemini", Lucide::AudioLines, "Поли", None);
        }
        if self.voice.litellm_key_saved() {
            account(Page::LiteLlm, "LiteLLM", Lucide::Network, "Поли", None);
        }
        if self.claude.has_key() {
            account(
                Page::ClaudeKey,
                "Claude Console",
                Lucide::Bot,
                "Claude Code",
                None,
            );
        }
        let registry = self.sources.registry();
        let mut places = std::collections::HashMap::new();
        for key in registry.keys() {
            let service = Service::by_code(&key.service);
            places.insert(key.id.clone(), rows.len());
            rows.push(Row {
                kind: Kind::Source(key.id.clone()),
                name: key.name.clone(),
                service: service.name(),
                icon: service.icon(),
                users: Vec::new(),
                trouble: None,
            });
        }
        for source in registry.sources() {
            let reference = &source.auth_secret_ref;
            // Вход через Google — не ключ: им управляют в подключении.
            if reference.is_empty()
                || matches!(source.auth_mode, AuthMode::None | AuthMode::OAuth2Refresh)
            {
                continue;
            }
            let place = *places.entry(reference.clone()).or_insert_with(|| {
                let service = Service::of(source);
                rows.push(Row {
                    kind: Kind::Source(reference.clone()),
                    name: source_name(source),
                    service: service.name(),
                    icon: service.icon(),
                    users: Vec::new(),
                    trouble: None,
                });
                rows.len() - 1
            });
            rows[place].users.push(source_name(source));
            if !source.deleted && source.last_error.as_deref().is_some_and(needs_key) {
                rows[place].trouble = Some("Нужен новый ключ");
            }
        }
        if let Some(present) = &self.keys.present {
            for row in &mut rows {
                if matches!(&row.kind, Kind::Source(reference) if !present.contains(reference)) {
                    row.trouble = Some("Нужен ключ: на этом компьютере его ещё не вводили");
                }
            }
        }
        rows
    }
}

fn service_name(service: &str) -> String {
    format!("Ключ {service}")
}

pub(super) fn render(app: &mut PolygramApp, ui: &mut Ui) {
    if app.keys.stale && app.keys.reading.is_none() {
        app.read_keys();
    }
    if let Some(present) = app
        .keys
        .reading
        .as_ref()
        .and_then(|reading| reading.try_recv().ok())
    {
        app.keys.present = Some(present);
        app.keys.reading = None;
        app.keys.built = None;
    }
    if app.keys.reading.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let state = (
        app.sources.registry().revision(),
        app.sources.registry().sources().len(),
    );
    if app.keys.built != Some(state) {
        app.keys.rows = app.key_rows();
        app.keys.built = Some(state);
    }
    if app.keys.adding.is_some() {
        render_new(app, ui);
    } else if let Some(kind) = app.keys.open.clone() {
        render_one(app, ui, &kind);
    } else {
        render_list(app, ui);
    }
}

fn render_list(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    let keys = &mut app.keys;
    if keys.rows.is_empty() {
        let about = "Добавьте ключ, и показатели начнут получать данные сами.";
        if crate::app::controls::empty(
            ui,
            egui_lucide::Lucide::KeyRound,
            "Ключей пока нет",
            about,
            Some("Добавить ключ"),
        ) {
            keys.adding = Some(None);
        }
        return;
    }
    let troubles = keys.rows.iter().filter(|row| row.trouble.is_some()).count();
    ui.horizontal(|ui| {
        for (only, text) in [
            (false, format!("Все: {}", keys.rows.len())),
            (true, format!("Требуют внимания: {troubles}")),
        ] {
            if (!only || troubles > 0)
                && crate::app::controls::tab(ui, &text, keys.only_trouble == only)
            {
                keys.only_trouble = only;
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if crate::app::controls::main(ui, "Добавить ключ").clicked() {
                keys.adding = Some(None);
            }
        });
    });
    keys.only_trouble &= troubles > 0;
    if keys.rows.len() > SEARCH_FROM {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let mut services: Vec<&'static str> = keys.rows.iter().map(|row| row.service).collect();
            services.sort_unstable();
            services.dedup();
            crate::app::controls::choice("keys_service")
                .selected_text(keys.service.unwrap_or("Все сервисы"))
                .show_ui(ui, |ui| {
                    crate::app::controls::option(ui, &mut keys.service, None, "Все сервисы");
                    for service in services {
                        crate::app::controls::option(ui, &mut keys.service, Some(service), service);
                    }
                });
            ui.add(crate::app::controls::field(&mut keys.search).hint_text("Найти ключ"));
        });
    }
    ui.add_space(8.0);
    let found = found(keys);
    if found.is_empty() {
        design::muted(ui, &theme, "Ничего не нашлось.");
    }
    let mut opened = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt("keys_list")
        .auto_shrink([false, false])
        .show_rows(ui, ROW, found.len(), |ui, range| {
            for index in range {
                let row = &keys.rows[found[index]];
                if render_row(ui, &theme, row) {
                    opened = Some(row.kind.clone());
                }
            }
        });
    match opened {
        Some(Kind::Account(page)) => {
            app.open_settings(Section::Accounts);
            app.accounts.page = Some(page);
        }
        opened => keys.open = opened,
    }
}

fn found(keys: &Keys) -> Vec<usize> {
    let search = keys.search.trim().to_lowercase();
    let fits = |row: &Row| {
        (!keys.only_trouble || row.trouble.is_some())
            && keys.service.is_none_or(|service| row.service == service)
            && (search.is_empty()
                || row.name.to_lowercase().contains(&search)
                || row.service.to_lowercase().contains(&search)
                || row
                    .users
                    .iter()
                    .any(|user| user.to_lowercase().contains(&search)))
    };
    keys.rows
        .iter()
        .enumerate()
        .filter(|(_, row)| fits(row))
        .map(|(index, _)| index)
        .collect()
}

fn render_row(ui: &mut Ui, theme: &Theme, row: &Row) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
    if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), theme.hover_bg);
    }
    design::paint_icon(
        ui,
        Rect::from_center_size(rect.left_center() + Vec2::new(20.0, 0.0), Vec2::splat(18.0)),
        row.icon,
        theme.text_secondary,
    );
    let line = |text: &str, size: f32, color, top: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(
            text.to_owned(),
            egui::FontId::proportional(size),
            color,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 56.0).max(0.0));
        let galley = ui.painter().layout_job(job);
        ui.painter()
            .galley(rect.min + Vec2::new(44.0, top), galley, color);
    };
    line(&row.name, 13.0, theme.text, 12.0);
    let users = match row.users.as_slice() {
        [] => "пока никто не использует".to_owned(),
        [one] => one.clone(),
        [one, rest @ ..] => format!("{one} и ещё {}", rest.len()),
    };
    match row.trouble {
        Some(trouble) => line(trouble, 11.0, theme.status_deficit, 33.0),
        None => line(
            &format!("{} · {users}", row.service),
            11.0,
            theme.text_muted,
            33.0,
        ),
    }
    let label = row.name.clone();
    response.widget_info(move || egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn secret(ui: &mut Ui, text: &mut String, hint: &str) {
    ui.add(
        crate::app::controls::field(text)
            .password(true)
            .hint_text(hint),
    );
    ui.add_space(8.0);
}

fn guide(ui: &mut Ui, theme: &Theme, service: Service) {
    if !service.key_steps().is_empty() {
        steps(ui, theme, service.key_steps());
        ui.add_space(8.0);
    }
    if let Some(page) = service.key_page() {
        if crate::app::controls::plain(ui, "Открыть страницу").clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(page));
        }
        ui.add_space(12.0);
    }
}

fn render_one(app: &mut PolygramApp, ui: &mut Ui, kind: &Kind) {
    let theme = app.canvas.theme;
    let mut back = crate::app::controls::plain(ui, "Назад").clicked();
    let (Kind::Source(reference), Some(row)) = (
        kind,
        app.keys.rows.iter().find(|row| row.kind == *kind).cloned(),
    ) else {
        app.keys.open = None;
        return;
    };
    ui.add_space(12.0);
    design::section_title(ui, &theme, &row.name);
    if let Some(trouble) = row.trouble {
        design::label(ui, &theme, trouble);
    }
    ui.add_space(8.0);
    design::muted(
        ui,
        &theme,
        if row.users.is_empty() {
            "Этим ключом пока никто не пользуется."
        } else {
            "Кто пользуется:"
        },
    );
    for user in row.users.iter().take(20) {
        design::label(ui, &theme, user);
    }
    if row.users.len() > 20 {
        design::muted(ui, &theme, format!("и ещё {}", row.users.len() - 20));
    }
    ui.add_space(12.0);
    if let Some(service) = Service::ALL
        .into_iter()
        .find(|service| service.name() == row.service)
    {
        guide(ui, &theme, service);
    }
    secret(ui, &mut app.keys.input, "Вставьте новый ключ");
    if app.keys.removing {
        design::label(ui, &theme, "Удалить ключ на всех Ваших компьютерах? Подключения с ним перестанут обновляться, последние значения останутся на карте.");
    }
    ui.horizontal(|ui| {
        if app.keys.removing {
            if crate::app::controls::main(ui, "Оставить").clicked() {
                app.keys.removing = false;
            }
            if crate::app::controls::plain(ui, "Удалить").clicked() {
                match key_store::delete_source_secret(reference) {
                    Ok(()) => {
                        app.sources.registry_mut().remove_key(reference);
                        back = true;
                    }
                    Err(error) => app.keys.notice = error,
                }
            }
        } else {
            if crate::app::controls::main(ui, "Заменить").clicked() {
                match key_store::save_source_secret(reference, &app.keys.input) {
                    Ok(()) => {
                        app.sources.key_replaced(reference);
                        back = true;
                    }
                    Err(error) => app.keys.notice = error,
                }
            }
            app.keys.removing = crate::app::controls::plain(ui, "Удалить").clicked();
        }
    });
    if !app.keys.notice.is_empty() {
        design::label(ui, &theme, &app.keys.notice);
    }
    if back {
        app.refresh_keys();
        persistence::save_now(app);
    }
}

fn render_new(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    let mut back = crate::app::controls::plain(ui, "Назад").clicked();
    ui.add_space(12.0);
    let Some(Some(service)) = app.keys.adding else {
        design::section_title(ui, &theme, "Чей это ключ?");
        ui.add_space(8.0);
        let mut page = None;
        ui.horizontal_wrapped(|ui| {
            for (name, target) in [
                ("Gemini", Page::Gemini),
                ("Claude Console", Page::ClaudeKey),
                ("LiteLLM", Page::LiteLlm),
            ] {
                if crate::app::controls::plain(ui, name).clicked() {
                    page = Some(target);
                }
            }
            for service in Service::ALL
                .into_iter()
                .filter(|service| *service != Service::Analytics)
            {
                if crate::app::controls::plain(ui, service.name()).clicked() {
                    app.keys.adding = Some(Some(service));
                }
            }
        });
        if let Some(page) = page {
            app.open_settings(Section::Accounts);
            app.accounts.page = Some(page);
        } else if back {
            app.keys.adding = None;
        }
        return;
    };
    design::section_title(ui, &theme, service_name(service.name()));
    ui.add_space(8.0);
    guide(ui, &theme, service);
    secret(ui, &mut app.keys.input, "Вставьте ключ");
    if crate::app::controls::main(ui, "Сохранить").clicked() {
        let reference = crate::app::id::unique_id("source_secret");
        match key_store::save_source_secret(&reference, &app.keys.input) {
            Ok(()) => {
                app.sources.registry_mut().name_key(&reference, service);
                back = true;
            }
            Err(error) => app.keys.notice = error,
        }
    }
    design::muted(
        ui,
        &theme,
        format!(
            "{} Его можно выбрать в любом подключении этого сервиса.",
            key_store::WHERE_KEPT
        ),
    );
    if !app.keys.notice.is_empty() {
        design::label(ui, &theme, &app.keys.notice);
    }
    if back {
        app.refresh_keys();
        persistence::save_now(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sources::model::SourceConfig;
    use crate::app::test_support::{drawn, test_app};

    fn connect(app: &mut PolygramApp, name: &str, reference: &str, error: Option<&str>) {
        let mut source: SourceConfig = Service::YouTube.config();
        (source.name, source.auth_secret_ref) = (name.to_owned(), reference.to_owned());
        source.last_error = error.map(str::to_owned);
        app.sources.registry_mut().add_source(source);
    }

    #[test]
    fn one_key_lists_everyone_who_uses_it_and_asks_for_attention() {
        let (mut app, directory) = test_app("keys_list");
        app.voice.forget_key();
        connect(&mut app, "Мой канал", "a", None);
        connect(&mut app, "Второй канал", "a", None);
        connect(&mut app, "Магазин", "b", Some("HTTP 401"));
        app.keys.present = Some(["a".to_owned(), "b".to_owned()].into());
        let shown = drawn(&mut app, 560.0, render);
        assert!(shown.contains("YouTube · Мой канал и ещё 1"), "{shown}");
        assert!(
            shown.contains("Нужен новый ключ") && shown.contains("Требуют внимания: 1"),
            "{shown}"
        );
        app.keys.only_trouble = true;
        let shown = drawn(&mut app, 560.0, render);
        assert!(
            shown.contains("Магазин") && !shown.contains("Мой канал"),
            "{shown}"
        );
        // Второй компьютер получил карту, но не сами ключи.
        app.keys.present = Some(HashSet::new());
        app.keys.built = None;
        let shown = drawn(&mut app, 560.0, render);
        assert!(
            shown.contains("на этом компьютере его ещё не вводили"),
            "{shown}"
        );
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove keys directory");
    }

    #[test]
    fn ten_thousand_keys_stay_quick() {
        let (mut app, directory) = test_app("keys_many");
        app.voice.forget_key();
        for index in 0..10_000 {
            app.sources
                .registry_mut()
                .name_key(&format!("key-{index}"), Service::Other);
        }
        app.keys.present = Some((0..10_000).map(|index| format!("key-{index}")).collect());
        assert!(drawn(&mut app, 560.0, render).contains("Найти ключ"));
        let started = std::time::Instant::now();
        let shown = drawn(&mut app, 560.0, render);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "три кадра: {:?}",
            started.elapsed()
        );
        assert!(
            shown.contains("Все: 10000") && shown.lines().count() < 60,
            "рисуется только видимое"
        );
        app.keys.search = "другой сервис 9999".to_owned();
        assert_eq!(found(&app.keys).len(), 1);
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove keys directory");
    }
}
