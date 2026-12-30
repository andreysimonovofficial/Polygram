//! Готовые сервисы: как их подключить и как назвать их цифры человеческими словами.
//! Новый сервис — одна запись в `Service::ALL` и ветка в `read`.

use egui_lucide::Lucide;
use serde_json::{json, Value as JsonValue};

use super::model::{AuthMode, FetchedMetric, HttpMethod, RefreshMode, SourceConfig};
use super::service::flatten_json;

pub const EVERY: [(&str, Option<u64>); 4] = [
    ("каждые 5 минут", Some(300)),
    ("каждый час", Some(3_600)),
    ("раз в день", Some(86_400)),
    ("вручную", None),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Service {
    YouTube,
    LinkedIn,
    Analytics,
    Buffer,
    Monobank,
    Other,
}

impl Service {
    pub const ALL: [Self; 6] = [
        Self::YouTube,
        Self::LinkedIn,
        Self::Analytics,
        Self::Buffer,
        Self::Monobank,
        Self::Other,
    ];

    /// Сервис узнаётся по иконке: прежние подключения без неё читаются как раньше.
    pub fn of(source: &SourceConfig) -> Self {
        Self::ALL
            .into_iter()
            .find(|service| service.code() == source.icon)
            .unwrap_or(Self::Other)
    }

    /// Подключение, созданное агентом по ссылке.
    pub fn by_url(url: &str) -> Self {
        let has = |part: &str| url.contains(part);
        if has("googleapis.com/youtube/v3/channels") {
            Self::YouTube
        } else if has("//analyticsdata.googleapis.com/") {
            Self::Analytics
        } else if has("//api.buffer.com") {
            Self::Buffer
        } else if has("//api.monobank.ua/personal/client-info") {
            Self::Monobank
        } else {
            Self::Other
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::YouTube => "youtube",
            Self::LinkedIn => "linkedin",
            Self::Analytics => "analytics",
            Self::Buffer => "buffer",
            Self::Monobank => "monobank",
            Self::Other => "link",
        }
    }

    pub fn by_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|service| service.code() == code)
            .unwrap_or(Self::Other)
    }

    /// Подходит ли ключ одного сервиса другому: LinkedIn читается ключом Buffer.
    pub fn shares_key(self, other: Self) -> bool {
        let family = |service| {
            if service == Self::LinkedIn {
                Self::Buffer
            } else {
                service
            }
        };
        family(self) == family(other)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::LinkedIn => "LinkedIn",
            Self::Analytics => "Google Analytics",
            Self::Buffer => "Buffer",
            Self::Monobank => "Monobank",
            Self::Other => "Другой сервис",
        }
    }

    pub fn icon(self) -> Lucide {
        match self {
            Self::YouTube => Lucide::Play,
            Self::LinkedIn => Lucide::Briefcase,
            Self::Analytics => Lucide::ChartLine,
            Self::Buffer => Lucide::Layers,
            Self::Monobank => Lucide::Landmark,
            Self::Other => Lucide::Link,
        }
    }

    /// Что человеку сделать на экране подключения.
    pub fn explanation(self) -> &'static str {
        match self {
            Self::YouTube => "Укажите канал и вставьте ключ YouTube Data API v3.",
            Self::LinkedIn => "LinkedIn отдаёт цифры через Buffer: подключите там свою страницу и вставьте ключ Buffer.",
            Self::Buffer => "Вставьте ключ Buffer. Polygram только читает цифры.",
            Self::Analytics => "Откроется страница входа. Polygram сможет только читать цифры.",
            Self::Monobank => "Вставьте ключ Monobank. Polygram только читает остаток.",
            Self::Other => "Вставьте ссылку, по которой сервис отдаёт данные. Если понадобится ключ, Polygram спросит.",
        }
    }

    /// Как получить ключ, если его ещё нет.
    pub fn key_steps(self) -> &'static [&'static str] {
        match self {
            Self::YouTube => &[
                "Откройте страницу YouTube Data API v3 и войдите в свой аккаунт Google.",
                "Если Google попросит, создайте проект. Подойдёт любое название.",
                "Нажмите «Включить» (Enable).",
                "Слева откройте «Учётные данные» (Credentials), затем «Создать учётные данные» и «Ключ API».",
                "Если Google спросит, для каких API ключ, выберите YouTube Data API v3.",
                "Скопируйте ключ и вставьте его в поле.",
            ],
            Self::LinkedIn | Self::Buffer => &[
                "Откройте настройки Buffer, раздел API, и войдите.",
                "На вкладке «Personal Access» нажмите «+ New Key». Создать ключ может только владелец организации.",
                "Разрешите ключу только чтение, вместе с insightsRead: без него цифры не придут.",
                "Скопируйте ключ и вставьте его в поле.",
            ],
            Self::Monobank => &[
                "Откройте страницу Monobank и отсканируйте код приложением банка.",
                "Нажмите «Активувати токен», затем «Скопіювати токен»: скопировать его можно только один раз.",
                "Платежи для токена не включайте: Polygram только читает остаток.",
                "Вставьте токен в поле.",
            ],
            _ => &[],
        }
    }

    pub fn key_page(self) -> Option<&'static str> {
        match self {
            Self::YouTube => {
                Some("https://console.cloud.google.com/apis/library/youtube.googleapis.com")
            }
            Self::LinkedIn | Self::Buffer => Some("https://publish.buffer.com/settings/api"),
            Self::Monobank => Some("https://api.monobank.ua/"),
            Self::Analytics => Some("https://console.cloud.google.com/apis/credentials"),
            Self::Other => None,
        }
    }

    /// Новое подключение с уже заполненными техническими полями.
    pub fn config(self) -> SourceConfig {
        let mut config = SourceConfig::new();
        config.icon = self.code().to_owned();
        config.refresh_mode = RefreshMode::Interval;
        config.refresh_interval_secs = 3_600;
        if self != Self::Other {
            config.name = self.name().to_owned();
        }
        match self {
            Self::YouTube => config.auth_mode = AuthMode::Query,
            Self::LinkedIn | Self::Buffer => {
                config.url = super::buffer::URL.to_owned();
                config.method = HttpMethod::Post;
                config.auth_mode = AuthMode::Bearer;
                // Buffer обновляет цифры раз в сутки и считает каждый запрос.
                config.refresh_interval_secs = 86_400;
            }
            Self::Analytics => {
                config.method = HttpMethod::Post;
                config.auth_mode = AuthMode::OAuth2Refresh;
            }
            Self::Monobank => {
                config.url = "https://api.monobank.ua/personal/client-info".to_owned();
                config.auth_mode = AuthMode::Header;
            }
            Self::Other => {}
        }
        config
    }

    /// Значения ответа с понятными названиями и единицами.
    pub fn read(self, json: &JsonValue) -> Result<Vec<FetchedMetric>, String> {
        let mut found = Vec::new();
        match self {
            Self::YouTube => {
                let numbers = &json["items"][0]["statistics"];
                if !numbers.is_object() {
                    return Err("Канал не найден. Проверьте его адрес.".to_owned());
                }
                for (key, name) in [
                    ("viewCount", "Просмотры"),
                    ("subscriberCount", "Подписчики"),
                    ("videoCount", "Видео"),
                ] {
                    // YouTube присылает числа строками.
                    if let Some(number) = number(&numbers[key]) {
                        found.push(metric(
                            format!("$.items[0].statistics.{key}"),
                            name,
                            "",
                            number,
                        ));
                    }
                }
            }
            Self::Monobank => {
                for account in json["accounts"].as_array().into_iter().flatten() {
                    let (Some(id), Some(balance)) =
                        (account["id"].as_str(), account["balance"].as_f64())
                    else {
                        continue;
                    };
                    let card = account["maskedPan"][0]
                        .as_str()
                        .and_then(|pan| pan.get(pan.len().saturating_sub(4)..));
                    let name = match (card, account["type"].as_str()) {
                        (Some(digits), _) => format!("Остаток на карте {digits}"),
                        (None, Some("fop")) => "Остаток на счёте ФОП".to_owned(),
                        _ => "Остаток на счёте".to_owned(),
                    };
                    let unit = match account["currencyCode"].as_u64() {
                        Some(980) => "₴",
                        Some(840) => "$",
                        Some(978) => "€",
                        _ => "",
                    };
                    found.push(metric(
                        format!("$.accounts.{id}.balance"),
                        name,
                        unit,
                        balance / 100.0,
                    ));
                }
            }
            Self::Analytics => {
                flatten_json(json, "$", &mut found);
                for item in &mut found {
                    let name = match item.name.as_str() {
                        "sessions" => "Посещения за 28 дней",
                        "totalUsers" => "Посетители за 28 дней",
                        "screenPageViews" => "Просмотры страниц за 28 дней",
                        _ => continue,
                    };
                    item.name = name.to_owned();
                }
                found.retain(|item| {
                    !matches!(item.path.as_str(), "$.kind" | "$.rowCount")
                        && !item.path.starts_with("$.metadata")
                });
            }
            Self::LinkedIn | Self::Buffer | Self::Other => flatten_json(json, "$", &mut found),
        }
        Ok(found)
    }
}

pub fn metric(path: String, name: impl Into<String>, unit: &str, value: f64) -> FetchedMetric {
    FetchedMetric {
        path,
        name: name.into(),
        unit: unit.to_owned(),
        value: json!(value),
    }
}

fn number(value: &JsonValue) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.parse().ok())
}

/// Адрес запроса по тому, что вставил человек: `@имя`, ссылка на канал или его ID.
pub fn youtube_url(channel: &str) -> Option<String> {
    let text = channel.trim().trim_end_matches('/');
    let text = text
        .split_once("youtube.com/")
        .map_or(text, |(_, rest)| rest);
    let text = text.split(['?', '#']).next()?;
    let (filter, name) = match text.strip_prefix("channel/") {
        Some(id) => ("id", id),
        None if text.len() == 24 && text.starts_with("UC") => ("id", text),
        None => ("forHandle", text.strip_prefix('@').unwrap_or(text)),
    };
    let name = name.split('/').next()?;
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let name: String = name
        .bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect();
    let handle = if filter == "id" { "" } else { "@" };
    Some(format!(
        "https://www.googleapis.com/youtube/v3/channels?part=statistics&{filter}={handle}{name}"
    ))
}

/// Тело запроса Google Analytics для выбранного ресурса.
pub fn analytics_body() -> String {
    json!({
        "dateRanges": [{"startDate": "28daysAgo", "endDate": "today"}],
        "metrics": [{"name": "totalUsers"}, {"name": "sessions"}, {"name": "screenPageViews"}],
    })
    .to_string()
}

/// Причина сбоя словами человека; незнакомая показывается как есть.
pub fn explain(error: &str) -> String {
    let has = |part: &str| error.contains(part);
    if has("API key not valid") || has("HTTP 401") {
        "Сервис не принял ключ. Проверьте его и вставьте ещё раз.".to_owned()
    } else if has("invalid_grant") {
        "Вход в Google закончился. Войдите снова.".to_owned()
    } else if has("HTTP 429") {
        "Сервис просит подождать. Polygram попробует позже сам.".to_owned()
    } else if has("ошибка соединения") || has("ошибка OAuth-соединения")
    {
        "Нет связи с сервисом. Проверьте интернет и ссылку.".to_owned()
    } else if has("не является JSON") {
        "По этой ссылке открывается страница, а не данные. Нужна ссылка на API сервиса.".to_owned()
    } else {
        error.to_owned()
    }
}

/// Нужен новый ключ или вход: без человека подключение не заработает.
pub fn needs_key(error: &str) -> bool {
    [
        "HTTP 401",
        "API key not valid",
        "invalid_grant",
        crate::app::voice::key_store::NO_SOURCE_KEY,
    ]
    .iter()
    .any(|part| error.contains(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_is_understood_in_any_form() {
        for text in [
            "@polygram",
            "polygram",
            "https://www.youtube.com/@polygram/videos",
            "youtube.com/@polygram?x=1",
        ] {
            assert!(
                youtube_url(text).unwrap().ends_with("&forHandle=@polygram"),
                "{text}"
            );
        }
        let id = "UC_x5XG1OV2P6uZZ5FSM9Ttw";
        assert!(youtube_url(&format!("https://youtube.com/channel/{id}"))
            .unwrap()
            .ends_with(&format!("&id={id}")));
        assert!(youtube_url(id).unwrap().ends_with(&format!("&id={id}")));
        assert_eq!(youtube_url("  "), None);
        assert_eq!(youtube_url("мой канал"), None);
    }

    #[test]
    fn services_give_named_numbers() {
        let found = Service::YouTube
            .read(&json!({"items": [{"statistics": {"viewCount": "980", "subscriberCount": "1118", "hiddenSubscriberCount": false}}]}))
            .unwrap();
        assert_eq!(
            found
                .iter()
                .map(|item| (item.name.as_str(), item.value.as_f64()))
                .collect::<Vec<_>>(),
            [("Просмотры", Some(980.0)), ("Подписчики", Some(1118.0))]
        );
        assert!(Service::YouTube.read(&json!({"pageInfo": {}})).is_err());

        let found = Service::Monobank
            .read(&json!({"name": "x", "accounts": [{"id": "a", "balance": 4_820_050, "currencyCode": 980, "maskedPan": ["537541******1234"]}]}))
            .unwrap();
        assert_eq!(
            (
                found[0].name.as_str(),
                found[0].unit.as_str(),
                found[0].value.as_f64()
            ),
            ("Остаток на карте 1234", "₴", Some(48_200.5))
        );
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn service_is_kept_by_its_icon() {
        for service in Service::ALL {
            assert_eq!(Service::of(&service.config()), service);
        }
        assert_eq!(
            Service::by_url("https://example.test/?u=api.buffer.com"),
            Service::Other
        );
    }
}
