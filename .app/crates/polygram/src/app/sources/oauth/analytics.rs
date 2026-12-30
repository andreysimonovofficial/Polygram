//! Ресурсы Google Analytics.

use super::*;

pub(super) fn discover_google_analytics_properties(
    access_token: &str,
) -> Result<Vec<GoogleAnalyticsProperty>, String> {
    discover_properties_with_endpoint(access_token, GOOGLE_ANALYTICS_ADMIN_URL)
}

pub(super) fn discover_properties_with_endpoint(
    access_token: &str,
    endpoint: &str,
) -> Result<Vec<GoogleAnalyticsProperty>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build();
    let mut page_token = None;
    let mut properties = Vec::new();
    let mut seen = HashSet::new();
    for _ in 0..MAX_PROPERTY_PAGES {
        let mut url = endpoint.to_owned();
        url = append_query_parameter(&url, "pageSize", "200");
        if let Some(token) = page_token.as_deref() {
            url = append_query_parameter(&url, "pageToken", token);
        }
        let response = agent
            .get(&url)
            .set("Authorization", &format!("Bearer {access_token}"))
            .call();
        let response = match response {
            Ok(response) => response,
            Err(ureq::Error::Status(code, response)) => {
                let detail =
                    super::super::service::response_error_detail(response, &[access_token]);
                return Err(match detail {
                    Some(detail) => {
                        format!("Google Analytics Admin API вернул HTTP {code}: {detail}")
                    }
                    None => format!("Google Analytics Admin API вернул HTTP {code}"),
                });
            }
            Err(ureq::Error::Transport(error)) => {
                let message = error.to_string().replace(access_token, "••••");
                return Err(format!(
                    "Ошибка соединения с Google Analytics Admin API: {message}"
                ));
            }
        };
        let response = response
            .into_json::<JsonValue>()
            .map_err(|_| "Google Analytics Admin API вернул некорректный JSON.".to_owned())?;
        for property in parse_properties(&response) {
            if seen.insert(property.property_id.clone()) {
                properties.push(property);
            }
        }
        page_token = response
            .get("nextPageToken")
            .and_then(JsonValue::as_str)
            .filter(|token| !token.is_empty())
            .map(str::to_owned);
        if page_token.is_none() {
            return Ok(properties);
        }
    }
    Err("Слишком много страниц GA4-ресурсов; список не был полностью загружен.".to_owned())
}

pub(super) fn parse_properties(response: &JsonValue) -> Vec<GoogleAnalyticsProperty> {
    let mut properties = Vec::new();
    let mut seen = HashSet::new();
    if let Some(accounts) = response
        .get("accountSummaries")
        .and_then(JsonValue::as_array)
    {
        for account in accounts {
            let account_name = account
                .get("displayName")
                .and_then(JsonValue::as_str)
                .unwrap_or_default()
                .to_owned();
            if let Some(summaries) = account
                .get("propertySummaries")
                .and_then(JsonValue::as_array)
            {
                for summary in summaries {
                    if let Some(property) = summary
                        .get("property")
                        .and_then(JsonValue::as_str)
                        .and_then(|property| property.strip_prefix("properties/"))
                    {
                        if seen.insert(property.to_owned()) {
                            properties.push(GoogleAnalyticsProperty {
                                property_id: property.to_owned(),
                                display_name: summary
                                    .get("displayName")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                                account_name: account_name.clone(),
                            });
                        }
                    }
                }
            }
        }
    }
    properties
}
