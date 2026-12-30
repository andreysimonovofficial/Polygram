//! Подключение любого сервиса по названию: Поли находит адрес, способ входа и числа, Polygram проверяет адрес.

use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use super::catalog::Service;
use super::editor::SourceDraft;
use super::model::{AuthMode, FetchedMetric, HttpMethod, MetricBinding, SourceConfig};
use super::window::Step;
use crate::app::{claude, id::unique_id, voice::MemoryRequest, PolygramApp};

const RULES: &str = include_str!("finder_rules.txt");
/// Со второй попытки модель знает, чем не подошёл первый адрес.
const TRIES: usize = 2;
const NOT_FOUND: &str =
    "Поли не нашла простого способа. Попробуйте написать название иначе или подключите по ссылке.";

/// Число, которое Поли назвала по-русски: путь в ответе сервиса, название и единица.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct KnownValue {
    pub path: String,
    pub name: String,
    pub unit: String,
    /// Копейки и центы делятся на сто.
    pub divide: f64,
}

/// Что человек вписывает сам: номер магазина или имя аккаунта.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Ask {
    pub id: String,
    pub label: String,
    pub hint: String,
    #[serde(skip)]
    pub answer: String,
}

/// Найденный способ подключения.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Found {
    name: String,
    pub url: String,
    method: String,
    body: String,
    auth: String,
    auth_name: String,
    pub asks: Vec<Ask>,
    pub key_page: String,
    pub steps: Vec<String>,
    pub values: Vec<KnownValue>,
    problem: String,
}

enum Work {
    /// Claude ищет в интернете.
    Web(
        Receiver<Result<String, String>>,
        #[allow(dead_code)] Arc<()>,
    ),
    /// Без Claude отвечает модель Поли, по памяти.
    Model(String),
    /// Сам сервис подтверждает адрес.
    Check(Found, Receiver<Result<(), String>>),
}

/// Идущий поиск. Окно можно закрыть: найденное дождётся.
pub struct Finder {
    pub name: String,
    work: Work,
    tries: usize,
}

/// Имя сервера из адреса. Ключ не уйдёт ни в локальную сеть, ни на адрес без имени.
pub fn host(url: &str) -> Option<&str> {
    let host = url
        .strip_prefix("https://")?
        .split(['/', '?', '#'])
        .next()?;
    let named = host
        .split('.')
        .next_back()
        .is_some_and(|zone| zone.len() > 1 && zone.bytes().all(|byte| byte.is_ascii_alphabetic()));
    let plain = host
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'));
    (plain && named && host.contains('.') && !host.ends_with(".local")).then_some(host)
}

impl Found {
    fn read(answer: &str) -> Result<Self, String> {
        let json = answer
            .find('{')
            .zip(answer.rfind('}'))
            .and_then(|(start, end)| answer.get(start..=end));
        let mut found: Self = json
            .and_then(|json| serde_json::from_str(json).ok())
            .ok_or(NOT_FOUND)?;
        if found.url.trim().is_empty() {
            let problem: String = found.problem.trim().chars().take(400).collect();
            return Err(if problem.is_empty() {
                NOT_FOUND.to_owned()
            } else {
                problem
            });
        }
        let known = matches!(found.auth.as_str(), "none" | "bearer")
            || matches!(found.auth.as_str(), "header" | "query")
                && !found.auth_name.trim().is_empty();
        if host(&found.url).is_none() || !known || found.method == "POST" && !only_asks(&found.body)
        {
            return Err(NOT_FOUND.to_owned());
        }
        if host(&found.key_page).is_none() {
            found.key_page.clear();
        }
        found
            .asks
            .retain(|ask| !ask.id.is_empty() && found.url.contains(&format!("{{{}}}", ask.id)));
        found
            .values
            .retain(|value| value.path.starts_with('$') && !value.name.trim().is_empty());
        found.steps.truncate(8);
        Ok(found)
    }

    /// Адрес с тем, что вписал человек.
    pub fn address(&self) -> Result<String, String> {
        let mut url = self.url.clone();
        for ask in &self.asks {
            let answer = ask.answer.trim();
            if answer.is_empty() {
                return Err(format!("Заполните поле «{}».", ask.label));
            }
            let safe: String = answer
                .bytes()
                .map(|byte| match byte {
                    b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'@' => {
                        char::from(byte).to_string()
                    }
                    _ => format!("%{byte:02X}"),
                })
                .collect();
            url = url.replace(&format!("{{{}}}", ask.id), &safe);
        }
        Ok(url)
    }

    fn draft(self) -> SourceDraft {
        let mut config = Service::Other.config();
        config.name = self.name.trim().chars().take(60).collect();
        config.url.clone_from(&self.url);
        if self.method == "POST" {
            config.method = HttpMethod::Post;
            config.body.clone_from(&self.body);
        }
        config.auth_mode = match self.auth.as_str() {
            "bearer" => AuthMode::Bearer,
            "header" => AuthMode::Header,
            "query" => AuthMode::Query,
            _ => AuthMode::None,
        };
        match config.auth_mode {
            AuthMode::Header => config.auth_header = self.auth_name.trim().to_owned(),
            AuthMode::Query => config.auth_query = self.auth_name.trim().to_owned(),
            _ => {}
        }
        config.values.clone_from(&self.values);
        SourceDraft {
            found: Some(self),
            ..SourceDraft::new(config)
        }
    }
}

/// Подключение только читает: из запросов с телом подходит лишь чтение GraphQL.
fn only_asks(body: &str) -> bool {
    let query = serde_json::from_str::<JsonValue>(body)
        .ok()
        .and_then(|body| Some(body.get("query")?.as_str()?.trim().to_lowercase()));
    query.is_some_and(|query| {
        (query.starts_with('{') || query.starts_with("query")) && !query.contains("mutation")
    })
}

/// Существует ли адрес. Без ключа живой сервис отвечает отказом, а не «не найдено».
fn check(found: &Found) -> Result<(), String> {
    let mut trial = found.clone();
    for ask in &mut trial.asks {
        "1".clone_into(&mut ask.answer);
    }
    let asked = !trial.asks.is_empty();
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(12))
        .build();
    let url = trial.address()?;
    let answer = if trial.method == "POST" {
        agent
            .post(&url)
            .set("Content-Type", "application/json")
            .send_string(&trial.body)
    } else {
        agent.get(&url).call()
    };
    match answer {
        Err(ureq::Error::Status(404 | 410, _)) if !asked => {
            Err("такого адреса у сервиса нет".to_owned())
        }
        Err(ureq::Error::Status(..)) => Ok(()),
        Err(_) => Err("сервер по этому адресу не отвечает".to_owned()),
        Ok(answer) if answer.content_type().contains("html") => {
            Err("там страница сайта, а не данные".to_owned())
        }
        Ok(_) => Ok(()),
    }
}

/// Названия и единицы, которые нашла Поли. Названные числа стоят первыми.
pub(super) fn name_values(
    config: &SourceConfig,
    mut found: Vec<FetchedMetric>,
) -> Vec<FetchedMetric> {
    let place = |path: &str| config.values.iter().position(|value| value.path == path);
    for item in &mut found {
        let Some(known) = place(&item.path).map(|at| &config.values[at]) else {
            continue;
        };
        item.name.clone_from(&known.name);
        item.unit.clone_from(&known.unit);
        let number = item
            .value
            .as_f64()
            .or_else(|| item.value.as_str()?.trim().parse().ok());
        if let Some(number) = number.filter(|_| known.divide > 1.0) {
            item.value = json!(number / known.divide);
        }
    }
    found.sort_by_key(|item| place(&item.path).unwrap_or(usize::MAX));
    found
}

impl PolygramApp {
    /// Начинает искать, как подключить сервис. Готовый открывается сразу.
    pub(crate) fn find_service(&mut self, name: &str) {
        let name: String = name
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(80)
            .collect();
        if name.is_empty() {
            return;
        }
        self.sources.ui.error = None;
        let same = |service: &Service| service.name().to_lowercase() == name.to_lowercase();
        if let Some(service) = Service::ALL
            .into_iter()
            .filter(|service| *service != Service::Other)
            .find(same)
        {
            self.sources.ui.finder = None;
            self.sources.ui.editor = Some(SourceDraft::new(service.config()));
            self.sources.ui.window = Some(Step::Connect);
            return;
        }
        self.sources.ui.window = Some(Step::New);
        self.look_for(name, 1, "");
    }

    fn look_for(&mut self, name: String, tries: usize, before: &str) {
        let text = format!("Сервис: {name}{before}");
        let started = if self.claude_works() && claude::installed() {
            let (sender, receiver) = channel();
            let key = self.claude_key();
            // Поиск нужен, пока о нём помнит окно.
            let (kept, wanted) = {
                let kept = Arc::new(());
                (kept.clone(), Arc::downgrade(&kept))
            };
            std::thread::spawn(move || {
                let _ = sender.send(key.and_then(|key| {
                    claude::ask_web(&format!("{RULES}\n{text}"), key.as_deref(), || {
                        wanted.strong_count() > 0
                    })
                }));
            });
            Ok(Work::Web(receiver, kept))
        } else {
            self.ask_model(text)
        };
        match started {
            Ok(work) => self.sources.ui.finder = Some(Finder { name, work, tries }),
            Err(error) => self.sources.ui.error = Some(error),
        }
    }

    fn ask_model(&mut self, text: String) -> Result<Work, String> {
        if self.voice.text_request_active() {
            return Err("Поли сейчас отвечает в чате. Повторите через минуту.".to_owned());
        }
        let request_id = unique_id("find_service");
        self.voice.start_memory(MemoryRequest {
            request_id: request_id.clone(),
            text,
            rules: RULES.to_owned(),
        })?;
        Ok(Work::Model(request_id))
    }

    /// `true` — это был ответ о сервисе.
    pub(crate) fn service_answered(&mut self, request_id: &str, answer: &str) -> bool {
        let ours = self
            .sources
            .ui
            .finder
            .as_ref()
            .is_some_and(|finder| matches!(&finder.work, Work::Model(id) if id == request_id));
        if ours {
            self.service_named(Ok(answer.to_owned()));
        }
        ours || request_id.starts_with("find_service")
    }

    fn service_named(&mut self, answer: Result<String, String>) {
        let Some(finder) = &mut self.sources.ui.finder else {
            return;
        };
        match answer.and_then(|answer| Found::read(&answer)) {
            Ok(found) => {
                let (sender, receiver) = channel();
                let trial = found.clone();
                std::thread::spawn(move || sender.send(check(&trial)));
                finder.work = Work::Check(found, receiver);
            }
            Err(error) => self.service_missing(error),
        }
    }

    fn service_missing(&mut self, error: String) {
        self.sources.ui.finder = None;
        self.sources.ui.error = Some(error);
    }

    pub(crate) fn tick_finder(&mut self) {
        let Some(finder) = &self.sources.ui.finder else {
            return;
        };
        match &finder.work {
            Work::Web(receiver, _) => match receiver.try_recv() {
                Ok(answer) => self.service_named(answer),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.service_missing(NOT_FOUND.to_owned()),
            },
            // Ответ приходит через `service_answered`; без него модель уже не работает.
            Work::Model(_) if !self.voice.text_request_active() => {
                self.service_missing(NOT_FOUND.to_owned())
            }
            Work::Model(_) => {}
            Work::Check(found, receiver) => match receiver.try_recv() {
                Ok(Ok(())) => {
                    let draft = found.clone().draft();
                    self.sources.ui.finder = None;
                    // Человек мог уйти на другой экран: найденное покажет экран выбора сервиса.
                    self.sources.ui.ready = Some(draft);
                }
                Ok(Err(why)) if finder.tries < TRIES => {
                    let before = format!(
                        "\nТвой прошлый ответ не подошёл. Адрес {}: {why}. Найди верный.",
                        found.url
                    );
                    let (name, tries) = (finder.name.clone(), finder.tries + 1);
                    self.look_for(name, tries, &before);
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    self.service_missing(NOT_FOUND.to_owned())
                }
                Err(TryRecvError::Empty) => {}
            },
        }
    }

    /// Поли в чате или звонке открывает то же окно: ключ человек вставляет только в форму.
    pub(crate) fn connect_service(&mut self, params: &JsonValue) -> Result<JsonValue, String> {
        let text = |name: &str| {
            params
                .get(name)
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
        };
        let name = text("name").ok_or("Назови сервис.")?;
        let binding = match (text("object_id"), text("entry_id")) {
            (Some(object), Some(entry)) => {
                self.engine
                    .find_entry(object, entry)
                    .map_err(|error| error.to_string())?;
                Some(MetricBinding {
                    object: object.to_owned(),
                    entry: entry.to_owned(),
                })
            }
            _ => None,
        };
        let another = params
            .get("another")
            .and_then(JsonValue::as_bool)
            .unwrap_or_default();
        let known = self
            .sources
            .registry()
            .sources()
            .iter()
            .filter(|source| source.enabled && !source.deleted && is_named(source, name));
        // Из нескольких подключений одного сервиса берётся работающее.
        let known = known
            .max_by_key(|source| source.last_sync)
            .cloned()
            .filter(|_| !another);
        if let Some(source) = known.as_ref().filter(|source| source.last_sync.is_some()) {
            let numbers: Vec<JsonValue> = source.metrics.iter().map(|metric| json!({ "external_metric_id": metric.id, "name": metric.name, "value": metric.value, "unit": metric.unit })).collect();
            return Ok(json!({
                "already_connected": true,
                "source_id": source.id,
                "numbers": numbers,
                "message": "Сервис уже подключён, ключ не нужен. Привяжи число через bind_source_metric. Если подходят несколько счетов или чисел, назови их человеку и спроси, какое взять. Другой аккаунт того же сервиса — another=true."
            }));
        }
        if self.sources.ui.editor.is_some() {
            return Err(
                "Окно подключения уже открыто: пусть человек закончит или закроет его.".to_owned(),
            );
        }
        self.close_settings();
        self.sources.ui.pending_binding = binding;
        match known {
            // Начатое, но не законченное подключение продолжается, а не заводится второй раз.
            Some(source) => {
                self.sources.edit_source(&source.id);
                self.sources.ui.window = Some(Step::Connect);
            }
            None => self.find_service(name),
        }
        if let Some(error) = &self.sources.ui.error {
            return Err(error.clone());
        }
        Ok(json!({
            "opened": true,
            "message": "Открыто окно «Подключения». Если сервис не из готовых, поиск займёт до двух минут. Человек вставит ключ в форму и выберет числа. Скажи об этом одной фразой, ключ в чат не проси."
        }))
    }
}

/// Человек называет сервис так, как подписано подключение, или его обычным именем.
fn is_named(source: &SourceConfig, name: &str) -> bool {
    let name = name.to_lowercase();
    let service = Service::by_url(&source.url);
    source.name.trim().to_lowercase() == name
        || service != Service::Other && service.name().to_lowercase() == name
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::test_app;

    const VIMEO: &str = r#"Вот ответ: {"name":"Vimeo","url":"https://api.vimeo.com/users/{user}","method":"GET","auth":"bearer",
        "asks":[{"id":"user","label":"Имя","hint":"polygram"},{"id":"лишнее","label":"x"}],"key_page":"javascript:alert(1)","steps":["Войдите"],
        "values":[{"path":"$.stats.plays","name":"Просмотры","unit":""},{"path":"$.money","name":"Доход","unit":"$","divide":100}]}"#;

    #[test]
    fn a_found_way_is_checked_before_the_key_is_asked() {
        let mut found = Found::read(VIMEO).unwrap();
        assert!(found.key_page.is_empty() && found.asks.len() == 1);
        assert!(found.address().is_err());
        found.asks[0].answer = "../я?x".to_owned();
        assert_eq!(
            found.address().unwrap(),
            "https://api.vimeo.com/users/..%2F%D1%8F%3Fx"
        );
        assert_eq!(
            Found::read(r#"{"url":"","problem":"Нужен договор"}"#).unwrap_err(),
            "Нужен договор"
        );
        for url in [
            "http://api.vimeo.com",
            "https://127.0.0.1/x",
            "https://localhost/x",
            "https://a@b.com/x",
            "https://{id}.com/x",
            "https://nas.local/x",
        ] {
            assert!(
                Found::read(&json!({ "url": url, "auth": "none" }).to_string()).is_err(),
                "{url}"
            );
        }
        let post = |query: &str| {
            Found::read(&json!({ "url": "https://a.com/g", "method": "POST", "auth": "none", "body": json!({ "query": query }).to_string() }).to_string())
        };
        assert!(post("{ me { id } }").is_ok() && post("mutation { drop }").is_err());

        let draft = found.draft();
        let read = Service::Other
            .read(&json!({ "id": 7, "money": 1250, "stats": { "plays": "980" } }))
            .unwrap();
        let named = name_values(&draft.config, read);
        assert_eq!(
            named
                .iter()
                .map(|item| (item.name.as_str(), item.unit.as_str()))
                .collect::<Vec<_>>(),
            [("Просмотры", ""), ("Доход", "$"), ("id", "")]
        );
        assert_eq!(named[1].value, json!(12.5));
    }

    /// В эфире Поли дважды просила ключ Monobank, хотя он был подключён.
    #[test]
    fn a_connected_service_does_not_ask_for_the_key_again() {
        let (mut app, folder) = test_app("finder_known");
        let mut bank = Service::Monobank.config();
        bank.last_sync = Some(chrono::Utc::now());
        let id = bank.id.clone();
        app.sources.registry_mut().add_source(bank);
        let answer = app.connect_service(&json!({ "name": "monobank" })).unwrap();
        assert_eq!(
            (&answer["already_connected"], &answer["source_id"]),
            (&json!(true), &json!(id))
        );
        assert!(app.sources.ui.window.is_none(), "форма с ключом не нужна");
        let started = Service::Analytics.config();
        app.sources.registry_mut().add_source(started);
        let name = Service::Analytics.name();
        app.connect_service(&json!({ "name": name })).unwrap();
        assert!(app.sources.ui.editor.is_some());
        assert_eq!(
            app.sources.registry().sources().len(),
            2,
            "второго такого же подключения нет"
        );
        drop(app);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn poly_opens_the_ready_service_and_says_why_another_is_not_found() {
        let (mut app, folder) = test_app("finder");
        app.connect_service(&json!({ "name": "youtube" })).unwrap();
        assert_eq!(app.sources.ui.window, Some(Step::Connect));
        assert!(
            app.connect_service(&json!({ "name": "Vimeo" })).is_err(),
            "открытую форму Поли не закрывает"
        );
        app.sources.ui.editor = None;
        app.sources.ui.finder = Some(Finder {
            name: "Vimeo".to_owned(),
            work: Work::Model("find_service:1".to_owned()),
            tries: 1,
        });
        assert!(app.service_answered(
            "find_service:1",
            r#"{"url":"","problem":"Сервис не отдаёт числа"}"#
        ));
        assert_eq!(
            app.sources.ui.error.as_deref(),
            Some("Сервис не отдаёт числа")
        );
        assert!(app.sources.ui.finder.is_none() && !app.service_answered("memory:1", ""));
        drop(app);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
