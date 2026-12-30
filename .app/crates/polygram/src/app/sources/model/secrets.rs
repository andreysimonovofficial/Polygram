//! Ключи в адресах: найти, вынуть, скрыть.

use super::*;

pub fn url_contains_secret_query(url: &str) -> bool {
    let query = url
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default()
        .split('#')
        .next()
        .unwrap_or_default();
    query.split('&').any(|pair| {
        is_sensitive_query_parameter(pair)
            && pair
                .split_once('=')
                .is_some_and(|(_, value)| !value.is_empty())
    })
}

/// Отделяет ключ, вставленный прямо в ссылку: (ссылка без ключа, имя параметра, ключ).
pub fn split_url_secret(url: &str) -> Option<(String, String, String)> {
    let (base, query) = url.split_once('?')?;
    let query = query.split('#').next()?;
    let secret = query
        .split('&')
        .find(|pair| is_sensitive_query_parameter(pair))?;
    let (name, key) = secret.split_once('=').filter(|(_, key)| !key.is_empty())?;
    let rest: Vec<_> = query.split('&').filter(|pair| *pair != secret).collect();
    let url = if rest.is_empty() {
        base.to_owned()
    } else {
        format!("{base}?{}", rest.join("&"))
    };
    Some((url, name.to_owned(), key.to_owned()))
}

pub(super) fn is_sensitive_query_parameter(pair: &str) -> bool {
    let name = pair
        .split_once('=')
        .map(|(name, _)| name)
        .unwrap_or(pair)
        .replace("%5F", "_")
        .replace("%5f", "_")
        .replace("%2D", "-")
        .replace("%2d", "-")
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        "key"
            | "api_key"
            | "api-key"
            | "apikey"
            | "access_key"
            | "access-key"
            | "access_token"
            | "client_secret"
            | "client-secret"
            | "private_key"
            | "private-key"
            | "secret_key"
            | "secret-key"
            | "auth"
            | "auth_token"
            | "auth-token"
            | "token"
            | "secret"
            | "password"
            | "credential"
    )
}

pub fn redact_url_secrets(url: &str) -> String {
    let Some((base, query_and_fragment)) = url.split_once('?') else {
        return url.to_owned();
    };
    let (query, fragment) = query_and_fragment
        .split_once('#')
        .map(|(query, fragment)| (query, Some(fragment)))
        .unwrap_or((query_and_fragment, None));
    let redacted = query
        .split('&')
        .map(|pair| {
            if is_sensitive_query_parameter(pair) {
                format!(
                    "{}=••••",
                    pair.split_once('=').map(|(name, _)| name).unwrap_or(pair)
                )
            } else {
                pair.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("&");
    match fragment {
        Some(fragment) => format!("{base}?{redacted}#{fragment}"),
        None => format!("{base}?{redacted}"),
    }
}
