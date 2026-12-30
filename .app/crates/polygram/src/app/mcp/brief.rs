//! Карта для агента: обзор целиком, подробно — только нужный узел.
//!
//! Прочитанное остаётся в разговоре и перечитывается на каждом шаге, поэтому лишнее стоит дорого.
//! Решение описано в `docs/DECISIONS/ADR-029-token-spending.md`.

use std::collections::BTreeSet;

use serde_json::{json, Value as JsonValue};

/// Карта до этого размера отдаётся целиком: второй запрос обошёлся бы дороже.
const WHOLE: usize = 12_000;

pub(super) struct Brief {
    node: Option<String>,
    query: Option<String>,
}

impl Brief {
    /// `None` — карту читает сам Polygram, ему нужна вся.
    pub(super) fn take(method: &str, params: &JsonValue) -> Option<Self> {
        if method != "get_workspace" || params["brief"] != true {
            return None;
        }
        let text = |name: &str| {
            let text = params[name].as_str()?.trim().trim_start_matches('#').trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        Some(Self {
            node: text("object_id"),
            query: text("query"),
        })
    }

    pub(super) fn answer(&self, mut map: JsonValue) -> Result<JsonValue, String> {
        let objects = map["objects"].as_array().cloned().unwrap_or_default();
        let whole = self.node.is_none() && self.query.is_none();
        let chosen: Vec<&JsonValue> = match &self.node {
            Some(node) => {
                if !objects.iter().any(|object| object["id"] == node.as_str()) {
                    return Err(format!(
                        "Узла #{node} здесь нет. Найди его через get_workspace с query."
                    ));
                }
                objects
                    .iter()
                    .filter(|object| within(&objects, object, node))
                    .collect()
            }
            None => objects.iter().collect(),
        };
        let chosen: Vec<&JsonValue> = chosen
            .into_iter()
            .filter(|object| {
                self.query
                    .as_ref()
                    .is_none_or(|query| matches(object, query))
            })
            .collect();

        // Сначала подробно всё выбранное, затем узел с прямыми детьми, затем только он сам.
        let every: BTreeSet<&str> = chosen.iter().map(|object| id(object)).collect();
        let mut levels = vec![every.clone()];
        if let Some(node) = self.node.as_deref().filter(|node| every.contains(node)) {
            let children = chosen
                .iter()
                .filter(|object| object["parent_id"] == node)
                .map(|object| id(object));
            levels.push(children.chain([node]).collect());
            levels.push(BTreeSet::from([node]));
        }
        let size = |level: &BTreeSet<&str>| -> usize {
            let full = chosen.iter().filter(|object| level.contains(id(object)));
            full.map(|object| compact((*object).clone()).to_string().chars().count())
                .sum()
        };
        // Спрошенный узел подробен всегда, даже если он один больше предела.
        let last = if levels.len() > 1 { levels.pop() } else { None };
        let detailed = levels
            .into_iter()
            .find(|level| size(level) <= WHOLE)
            .or(last)
            .unwrap_or_default();

        let shown = chosen
            .iter()
            .map(|object| {
                if detailed.contains(id(object)) {
                    compact((*object).clone())
                } else {
                    line(object, &objects, &map)
                }
            })
            .collect();
        let list = |value: &JsonValue| value.as_array().cloned().unwrap_or_default();
        let edges = list(&map["edges"]).into_iter().filter(|edge| {
            [&edge["from_object"], &edge["to_object"]]
                .iter()
                .any(|end| end.as_str().is_some_and(|end| detailed.contains(end)))
        });
        let works = list(&map["execution"]["processes"])
            .into_iter()
            .filter(|work| {
                work["process_id"]
                    .as_str()
                    .is_some_and(|id| detailed.contains(id))
            });
        let mut result = json!({
            "rev": map["rev"],
            "objects": JsonValue::Array(shown),
            "edges": edges.collect::<Vec<_>>(),
            "execution": works.map(compact).collect::<Vec<_>>(),
        });
        if detailed.len() < chosen.len() {
            result["note"] = json!("Узлы с «brief» показаны кратко. Подробно: get_workspace с object_id узла или с query.");
        }
        if chosen.is_empty() && !whole {
            result["note"] =
                json!("Ничего не найдено. Попробуй другое слово или прочитай обзор без query.");
        }
        if whole {
            let sources = list(&map["sources"])
                .into_iter()
                .filter(|source| source["deleted"] != true);
            result["sources"] = sources.map(|source| json!({ "id": source["id"], "name": source["name"], "last_error": source["last_error"] })).collect();
            result["node_models"] = map["node_models"].take();
        }
        for name in ["agent_id", "recipients"] {
            if let Some(value) = map.get_mut(name) {
                result[name] = value.take();
            }
        }
        Ok(without_empty(result))
    }
}

fn id(object: &JsonValue) -> &str {
    object["id"].as_str().unwrap_or_default()
}

fn entries(object: &JsonValue) -> impl Iterator<Item = &JsonValue> {
    ["requests", "results"]
        .into_iter()
        .flat_map(|side| object[side].as_array().into_iter().flatten())
}

fn within(objects: &[JsonValue], object: &JsonValue, node: &str) -> bool {
    let mut at = Some(object);
    for _ in 0..=objects.len() {
        let Some(object) = at else { return false };
        if id(object) == node {
            return true;
        }
        at = object["parent_id"]
            .as_str()
            .and_then(|parent| objects.iter().find(|object| id(object) == parent));
    }
    false
}

/// Все слова запроса есть в номере, названии, описании узла или в его показателях.
fn matches(object: &JsonValue, query: &str) -> bool {
    let fields = [object]
        .into_iter()
        .chain(entries(object))
        .flat_map(|item| {
            ["id", "name", "description"].map(|name| item[name].as_str().unwrap_or_default())
        });
    let text = fields.collect::<Vec<_>>().join("\n").to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| text.contains(word.trim_start_matches('#')))
}

/// Узел одной строкой обзора.
fn line(object: &JsonValue, objects: &[JsonValue], map: &JsonValue) -> JsonValue {
    // О деле Отдела говорят показатели Процессов внутри него.
    let inside = objects
        .iter()
        .filter(|other| within(objects, other, id(object)));
    let status: BTreeSet<&str> = inside
        .flat_map(entries)
        .filter_map(|entry| entry["status_text"].as_str())
        .collect();
    let work = map["execution"]["processes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|work| work["process_id"] == object["id"]);
    without_empty(json!({
        "id": object["id"],
        "name": object["name"],
        "kind": object["kind"],
        "parent_id": object["parent_id"],
        "brief": true,
        "status": status,
        "state": work.map(|work| work["state"].clone()),
    }))
}

/// Подробный узел без пустых полей и того, что совпадает с общими настройками.
fn compact(mut object: JsonValue) -> JsonValue {
    if let Some(fields) = object.as_object_mut() {
        if fields.get("accepts_calls") == Some(&json!(true)) {
            fields.remove("accepts_calls");
        }
        if fields
            .get("model_override")
            .is_some_and(|model| model == "")
        {
            fields.remove("effective_model");
            fields.remove("model_provider");
        }
    }
    without_empty(object)
}

fn without_empty(value: JsonValue) -> JsonValue {
    let empty = |value: &JsonValue| match value {
        JsonValue::Null => true,
        JsonValue::String(text) => text.is_empty(),
        JsonValue::Array(items) => items.is_empty(),
        JsonValue::Object(fields) => fields.is_empty(),
        _ => false,
    };
    match value {
        JsonValue::Object(fields) => fields
            .into_iter()
            .map(|(name, value)| (name, without_empty(value)))
            .filter(|(name, value)| name == "objects" || !empty(value))
            .collect(),
        JsonValue::Array(items) => items.into_iter().map(without_empty).collect(),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Отдел «1» с Процессами, рядом Отдел «2».
    fn map(processes: usize) -> JsonValue {
        let entry = |name: &str| json!({ "id": format!("m-{name}"), "name": name, "description": "Сколько готово за неделю", "value": 3, "required": 5, "max": null, "status_text": "Ожидается" });
        let mut objects = vec![
            json!({ "id": "1", "name": "Видео", "kind": "department", "parent_id": null, "requests": [], "results": [] }),
            json!({ "id": "2", "name": "Бухгалтерия", "kind": "department", "parent_id": null, "requests": [], "results": [] }),
        ];
        objects.extend((0..processes).map(|index| json!({
            "id": format!("p{index}"), "name": format!("Ролик {index}"), "kind": "process", "parent_id": "1", "description": "", "model_override": "",
            "effective_model": "x", "accepts_calls": true, "requests": [entry(&format!("Сценарий {index}"))], "results": [entry("Просмотры")],
        })));
        json!({
            "rev": 7, "objects": objects,
            "edges": [{ "from_object": "p0", "to_object": "p1" }, { "from_object": "p2", "to_object": "p3" }],
            "sources": [], "node_models": {},
            "execution": { "processes": (0..processes).map(|index| json!({ "process_id": format!("p{index}"), "state": "paused" })).collect::<Vec<_>>() },
        })
    }

    fn ask(map: &JsonValue, params: JsonValue) -> Result<JsonValue, String> {
        let mut params = params;
        params["brief"] = json!(true);
        Brief::take("get_workspace", &params)
            .unwrap()
            .answer(map.clone())
    }

    fn full(answer: &JsonValue) -> Vec<&str> {
        answer["objects"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|object| object.get("results").is_some())
            .map(id)
            .collect()
    }

    #[test]
    fn large_map_is_an_overview_and_a_node_is_read_in_full() {
        let large = map(60);
        let overview = ask(&large, json!({})).unwrap();
        assert_eq!(overview["objects"].as_array().unwrap().len(), 62);
        assert!(full(&overview).is_empty() && overview["note"].is_string());
        assert_eq!(overview["objects"][0]["status"], json!(["Ожидается"]));
        assert_eq!(overview["objects"][5]["state"], "paused");
        assert!(overview.to_string().len() * 3 < large.to_string().len());

        let one = ask(&large, json!({ "object_id": "#p1" })).unwrap();
        assert_eq!(full(&one), ["p1"]);
        assert_eq!(
            (
                one["edges"].as_array().unwrap().len(),
                one["execution"][0]["process_id"].as_str()
            ),
            (1, Some("p1"))
        );
        assert_eq!(one["objects"][0]["requests"][0]["required"], 5);
        assert!(one["objects"][0].get("effective_model").is_none() && one.get("note").is_none());

        // Большой Отдел: он сам виден подробно, дети — строками.
        let department = ask(&large, json!({ "object_id": "1" })).unwrap();
        assert_eq!(department["objects"].as_array().unwrap().len(), 61);
        assert!(department["objects"][0].get("brief").is_none() && department["note"].is_string());

        assert_eq!(
            full(&ask(&large, json!({ "query": "сценарий 42" })).unwrap()),
            ["p42"]
        );
        assert!(
            ask(&large, json!({ "query": "нет такого" })).unwrap()["note"]
                .as_str()
                .unwrap()
                .starts_with("Ничего")
        );
        assert!(ask(&large, json!({ "object_id": "нет" })).is_err());
    }

    #[test]
    fn small_map_needs_one_question_and_polygram_reads_everything() {
        let small = ask(&map(4), json!({})).unwrap();
        assert_eq!(full(&small).len(), 4);
        assert!(small.get("note").is_none());
        assert_eq!(small["edges"].as_array().unwrap().len(), 2);
        assert!(Brief::take("get_workspace", &json!({})).is_none());
    }
}
