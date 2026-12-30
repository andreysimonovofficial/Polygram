//! Buffer: цифры постов за неделю по каждому подключённому каналу. Только чтение.

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde_json::{json, Value as JsonValue};

use super::catalog::metric;
use super::model::FetchedMetric;

pub const URL: &str = "https://api.buffer.com";
/// Buffer принимает не больше 30 именованных частей в одном запросе.
const CHANNELS_AT_ONCE: usize = 30;

/// `only` оставляет каналы одной сети. `ask` отправляет запрос GraphQL и возвращает ответ.
pub fn read(
    only: Option<&str>,
    now: DateTime<Utc>,
    mut ask: impl FnMut(&str) -> Result<JsonValue, String>,
) -> Result<Vec<FetchedMetric>, String> {
    let account = data(ask("query { account { organizations { id } } }")?)?;
    let mut found = Vec::new();
    let mut channels_seen = false;
    for organization in list(&account["account"]["organizations"]) {
        let organization = json!(organization["id"].as_str().unwrap_or_default());
        let answer = data(ask(&format!(
            "query {{ channels(input: {{organizationId: {organization}}}) {{ id name displayName service }} }}"
        ))?)?;
        let channels: Vec<&JsonValue> = list(&answer["channels"])
            .iter()
            .filter(|channel| only.is_none_or(|only| channel["service"] == only))
            .collect();
        channels_seen |= !channels.is_empty();
        for part in channels.chunks(CHANNELS_AT_ONCE) {
            let time =
                |moment: DateTime<Utc>| json!(moment.to_rfc3339_opts(SecondsFormat::Secs, true));
            let (from, to) = (time(now - Duration::days(7)), time(now));
            let numbers: String = part
                .iter()
                .enumerate()
                .map(|(index, channel)| {
                    format!(
                        "c{index}: aggregatedPostMetrics(input: {{organizationId: {organization}, startDateTime: {from}, \
                         endDateTime: {to}, channelIds: [{}]}}) {{ metrics {{ type value unit }} }} ",
                        channel["id"]
                    )
                })
                .collect();
            let answer = data(ask(&format!("query {{ {numbers}}}"))?)?;
            for (index, channel) in part.iter().enumerate() {
                let service = channel["service"].as_str().unwrap_or_default();
                let twins = channels
                    .iter()
                    .filter(|other| other["service"] == channel["service"])
                    .count()
                    > 1;
                let own = channel["displayName"]
                    .as_str()
                    .or(channel["name"].as_str())
                    .filter(|_| twins);
                let title = own.map_or_else(
                    || network(service),
                    |own| format!("{}, {own}", network(service)),
                );
                for item in list(&answer[format!("c{index}")]["metrics"]) {
                    let (Some(kind), Some(value)) = (item["type"].as_str(), item["value"].as_f64())
                    else {
                        continue;
                    };
                    let unit = if item["unit"] == "percentage" {
                        "%"
                    } else {
                        ""
                    };
                    let path = format!("$.{}.{kind}", channel["id"].as_str().unwrap_or_default());
                    found.push(metric(
                        path,
                        format!("{title}: {} за неделю", title_of(kind)),
                        unit,
                        value,
                    ));
                }
            }
        }
    }
    if !channels_seen {
        return Err(match only {
            Some(only) => format!(
                "В Buffer нет канала {}. Подключите его там и попробуйте снова.",
                network(only)
            ),
            None => "В Buffer пока нет каналов. Подключите их там и попробуйте снова.".to_owned(),
        });
    }
    Ok(found)
}

/// GraphQL отвечает «успешно» и при ошибке: она лежит внутри ответа.
fn data(mut answer: JsonValue) -> Result<JsonValue, String> {
    let error = answer["errors"][0]["message"].as_str().map(str::to_owned);
    let data = answer["data"].take();
    match error {
        Some(error) if data.is_null() => Err(format!("Buffer ответил: {error}")),
        None if data.is_null() => Err("Buffer прислал пустой ответ".to_owned()),
        _ => Ok(data),
    }
}

fn list(value: &JsonValue) -> &[JsonValue] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn network(service: &str) -> String {
    match service {
        "linkedin" => "LinkedIn".to_owned(),
        "youtube" => "YouTube".to_owned(),
        "tiktok" => "TikTok".to_owned(),
        "twitter" => "X".to_owned(),
        _ => {
            let mut letters = service.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        }
    }
}

fn title_of(kind: &str) -> &str {
    match kind {
        "postCount" => "посты",
        "impressions" => "показы",
        "reach" => "охват",
        "views" => "просмотры",
        "reactions" => "реакции",
        "comments" => "комментарии",
        "shares" => "поделились",
        "reposts" => "репосты",
        "saves" => "сохранения",
        "engagementRate" => "вовлечённость",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answers(query: &str) -> Result<JsonValue, String> {
        Ok(if query.contains("organizations") {
            json!({"data": {"account": {"organizations": [{"id": "o1"}]}}})
        } else if query.contains("channels(") {
            json!({"data": {"channels": [
                {"id": "a", "name": "one", "service": "linkedin"}, {"id": "b", "name": "two", "service": "youtube"}
            ]}})
        } else {
            assert!(
                query.contains("startDateTime: \"2026-12-19T09:00:00Z\""),
                "{query}"
            );
            json!({"data": {"c0": {"metrics": [
                {"type": "impressions", "value": 2460, "unit": "count"}, {"type": "engagementRate", "value": 3.5, "unit": "percentage"}
            ]}, "c1": null}, "errors": [{"message": "no metrics for one channel"}]})
        })
    }

    #[test]
    fn numbers_are_read_for_each_channel() {
        let now = "2026-12-26T09:00:00Z".parse().unwrap();
        let found = read(Some("linkedin"), now, answers).unwrap();
        assert_eq!(
            found
                .iter()
                .map(|item| (item.path.as_str(), item.name.as_str(), item.unit.as_str()))
                .collect::<Vec<_>>(),
            [
                ("$.a.impressions", "LinkedIn: показы за неделю", ""),
                (
                    "$.a.engagementRate",
                    "LinkedIn: вовлечённость за неделю",
                    "%"
                )
            ]
        );
        assert!(read(Some("tiktok"), now, answers)
            .unwrap_err()
            .contains("нет канала TikTok"));
        let refused = |_: &str| Ok(json!({"errors": [{"message": "Not authorized"}]}));
        assert_eq!(
            read(None, now, refused).unwrap_err(),
            "Buffer ответил: Not authorized"
        );
    }
}
