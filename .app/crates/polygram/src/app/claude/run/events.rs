//! События Claude: разбор ответа и понятные слова об ошибке.

use super::*;

/// Сколько подписки израсходовано и когда она обновится.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlanLimit {
    pub(crate) percent: u8,
    pub(crate) resets: i64,
}

impl PlanLimit {
    /// Claude Code предупреждает, только когда предел близко.
    pub(super) fn read(info: &JsonValue) -> Option<Self> {
        let used = info["utilization"]
            .as_f64()
            .filter(|_| info["status"] != "allowed")?;
        Some(Self {
            percent: (used * 100.0).round() as u8,
            resets: info["resetsAt"].as_i64()?,
        })
    }
}

#[derive(Debug, PartialEq)]
pub(in super::super) enum Event {
    /// Номер сессии известен с первого события: после обрыва работа продолжится в ней.
    Session(String),
    Activity(String),
    /// Агент записал файл.
    Wrote(String),
    /// Написанная часть ответа. Новый абзац работы заменяет прежний: итогом станет последний.
    Text {
        fresh: bool,
        text: String,
    },
    /// Очередной ответ модели: от него можно начать ветку.
    Message(String),
    /// Итог сессии вместе с прежними запусками и токены только этого запуска.
    Spent {
        total: Usage,
        own: Usage,
    },
    /// Работа идёт по подписке, а не за деньги.
    Plan(bool),
    /// Очередной ответ модели: пока работа идёт, расход примерный.
    Live(String, Usage),
    /// Claude Code сжал разговор: переданное раньше состояние узла могло пропасть.
    Compacted,
    /// Подписка подходит к пределу.
    Limit(PlanLimit),
    Finished {
        result: Result<String, String>,
        session: String,
        /// Важный шаг, который ждёт разрешения человека.
        asked: Option<Step>,
    },
}

/// Одна строка потока `stream-json`. Незнакомые события пропускаются.
pub(in super::super) fn parse(line: &str) -> Vec<Event> {
    let Ok(event) = serde_json::from_str::<JsonValue>(line) else {
        return Vec::new();
    };
    let text = |key: &str| event[key].as_str().unwrap_or_default().to_owned();
    match event["type"].as_str() {
        Some("system") if event["subtype"] == "init" => {
            let version = text("claude_code_version");
            let numbers: Vec<u32> = version
                .split('.')
                .filter_map(|part| part.parse().ok())
                .collect();
            if !version.is_empty() && numbers.as_slice() < OLDEST.as_slice() {
                return vec![Event::Finished {
                    result: Err(OLD.to_owned()),
                    session: String::new(),
                    asked: None,
                }];
            }
            vec![
                Event::Session(text("session_id")),
                Event::Plan(event["apiKeySource"] == "none"),
            ]
        }
        Some("system") if event["subtype"] == "compact_boundary" => vec![Event::Compacted],
        // Помощники внутри Claude Code отвечают ему, а не чату.
        Some("assistant") if event["parent_tool_use_id"].is_null() => {
            let answer = &event["message"];
            let mut events = vec![Event::Message(text("uuid"))];
            if let Some(id) = answer["id"].as_str() {
                events.push(Event::Live(
                    id.to_owned(),
                    Usage::of_answer(&answer["usage"]),
                ));
            }
            for block in event["message"]["content"].as_array().into_iter().flatten() {
                if block["type"] == "tool_use" {
                    let name = block["name"].as_str().unwrap_or_default();
                    events.push(Event::Activity(activity(name).to_owned()));
                    if let Some(path) = block["input"]["file_path"]
                        .as_str()
                        .filter(|_| name == "Write")
                    {
                        events.push(Event::Wrote(path.to_owned()));
                    }
                }
            }
            events
        }
        Some("rate_limit_event") => PlanLimit::read(&event["rate_limit_info"])
            .map(Event::Limit)
            .into_iter()
            .collect(),
        Some("stream_event") if event["parent_tool_use_id"].is_null() => {
            let step = &event["event"];
            let written = |fresh, text: &JsonValue| {
                vec![Event::Text {
                    fresh,
                    text: text.as_str().unwrap_or_default().to_owned(),
                }]
            };
            if step["type"] == "content_block_start" && step["content_block"]["type"] == "text" {
                written(true, &step["content_block"]["text"])
            } else if step["delta"]["type"] == "text_delta" {
                written(false, &step["delta"]["text"])
            } else {
                Vec::new()
            }
        }
        Some("result") => {
            let answer = text("result");
            let failed = event["is_error"].as_bool().unwrap_or(false)
                || event["subtype"].as_str() != Some("success");
            let result = if failed {
                let errors = event["errors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(JsonValue::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                if event["subtype"] == "error_max_budget_usd" {
                    Err(REACHED.to_owned())
                } else {
                    Err(explain(if answer.is_empty() { &errors } else { &answer }))
                }
            } else if answer.trim().is_empty() {
                Ok("Готово.".to_owned())
            } else {
                Ok(answer)
            };
            let spent = event["total_cost_usd"].as_f64().map(|cost| Event::Spent {
                total: Usage {
                    cost: from_dollars(cost),
                    ..Usage::of_models(&event["modelUsage"])
                },
                own: Usage::of_answer(&event["usage"]),
            });
            let finished = Event::Finished {
                result,
                session: text("session_id"),
                asked: Step::from_json(&event["deferred_tool_use"]),
            };
            spent.into_iter().chain([finished]).collect()
        }
        _ => Vec::new(),
    }
}

pub(super) fn activity(tool: &str) -> &'static str {
    match tool {
        "Read" | "Glob" | "Grep" => "читает файлы",
        "Edit" | "Write" | "NotebookEdit" => "правит файлы",
        "Bash" | "PowerShell" => "выполняет команду",
        "WebSearch" | "WebFetch" => "ищет в интернете",
        "Agent" | "Task" => "поручает часть работы помощнику",
        name if name.starts_with("mcp__polygram") => "работает с картой",
        _ => "работает",
    }
}

/// Частые причины простыми словами; остальное показывается как есть.
pub(super) fn explain(error: &str) -> String {
    let folded = error.to_lowercase();
    if folded.contains("credit balance") {
        "На балансе ключа API нет средств. Пополните его или войдите по подписке в разделе «Настройки → Аккаунты»."
            .to_owned()
    } else if folded.contains("invalid api key") || folded.contains("invalid x-api-key") {
        "Ключ API не подошёл. Проверьте его в разделе «Настройки → Аккаунты».".to_owned()
    } else if folded.contains("/login") || folded.contains("not logged in") {
        "Claude Code не вошёл в аккаунт. Как войти, написано в разделе «Настройки → Аккаунты»."
            .to_owned()
    } else if folded.contains("no conversation found") {
        LOST.to_owned()
    } else if error.is_empty() {
        "Claude Code завершился без ответа.".to_owned()
    } else {
        format!("Claude Code: {error}")
    }
}
