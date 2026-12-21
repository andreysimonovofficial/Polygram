//! Google OAuth authorization-code flow for the installed desktop application.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use base64::Engine;
use serde::Serialize;
use serde_json::Value as JsonValue;
use sha2::{Digest, Sha256};

const GOOGLE_AUTHORIZATION_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_ANALYTICS_ADMIN_URL: &str =
    "https://analyticsadmin.googleapis.com/v1beta/accountSummaries";
pub(super) const DEFAULT_ANALYTICS_SCOPE: &str =
    "https://www.googleapis.com/auth/analytics.readonly";
const CALLBACK_PATH: &str = "/";
const AUTHORIZATION_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_CALLBACK_LINE_BYTES: usize = 8 * 1024;
const MAX_PROPERTY_PAGES: usize = 20;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct GoogleAnalyticsProperty {
    pub(crate) property_id: String,
    pub(crate) display_name: String,
    pub(crate) account_name: String,
}

pub(super) enum OAuthEvent {
    Authorized {
        refresh_token: String,
        client_secret: Option<String>,
    },
    Properties(Result<Vec<GoogleAnalyticsProperty>, String>),
    Failure(String),
}

/// Opens a loopback callback and returns the Google consent URL and async result.
pub(super) fn begin_authorization(
    client_id: &str,
    scope: &str,
    client_secret: Option<String>,
) -> Result<(String, Receiver<OAuthEvent>), String> {
    if client_id.trim().is_empty() {
        return Err("Укажите OAuth client ID типа Desktop app.".to_owned());
    }
    if scope.trim().is_empty() {
        return Err("Укажите хотя бы один OAuth scope.".to_owned());
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|error| format!("Не удалось открыть локальный OAuth callback: {error}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|error| format!("Не удалось настроить OAuth callback: {error}"))?;
    let redirect_uri = format!(
        "http://127.0.0.1:{}",
        listener
            .local_addr()
            .map_err(|error| format!("Не удалось определить OAuth callback: {error}"))?
            .port()
    );
    let state = random_hex();
    let verifier = random_hex();
    let challenge = pkce_challenge(&verifier);
    let client_id = client_id.trim().to_owned();
    let authorization_url =
        authorization_url(&client_id, scope.trim(), &redirect_uri, &state, &challenge);
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("polygram-google-oauth".to_owned())
        .spawn(move || {
            match finish_authorization(
                listener,
                &state,
                &verifier,
                &client_id,
                &redirect_uri,
                client_secret.as_deref(),
            ) {
                Ok((access_token, refresh_token)) => {
                    if sender
                        .send(OAuthEvent::Authorized {
                            refresh_token,
                            client_secret,
                        })
                        .is_ok()
                    {
                        let properties = discover_google_analytics_properties(&access_token);
                        let _ = sender.send(OAuthEvent::Properties(properties));
                    }
                }
                Err(error) => {
                    let _ = sender.send(OAuthEvent::Failure(error));
                }
            }
        })
        .map_err(|error| format!("Не удалось запустить OAuth callback: {error}"))?;

    Ok((authorization_url, receiver))
}

fn finish_authorization(
    listener: TcpListener,
    expected_state: &str,
    verifier: &str,
    client_id: &str,
    redirect_uri: &str,
    client_secret: Option<&str>,
) -> Result<(String, String), String> {
    let deadline = Instant::now() + AUTHORIZATION_TIMEOUT;
    let code = loop {
        if Instant::now() >= deadline {
            return Err("Время ожидания согласия Google истекло.".to_owned());
        }
        match listener.accept() {
            Ok((mut stream, _)) => match read_callback(&mut stream, expected_state) {
                Ok(CallbackResult::Code(code)) => break code,
                Ok(CallbackResult::Denied) => {
                    return Err("Авторизация Google отменена.".to_owned());
                }
                Err(error) => {
                    let _ = write_callback_response(&mut stream, 400, &error);
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(error) => {
                return Err(format!("Ошибка локального OAuth callback: {error}"));
            }
        }
    };

    exchange_authorization_code(client_id, &code, verifier, redirect_uri, client_secret)
}

enum CallbackResult {
    Code(String),
    Denied,
}

fn read_callback(stream: &mut TcpStream, expected_state: &str) -> Result<CallbackResult, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|error| format!("Не удалось прочитать OAuth callback: {error}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .map_err(|error| format!("Не удалось отправить OAuth callback-ответ: {error}"))?;
    let reader = BufReader::new(
        stream
            .try_clone()
            .map_err(|error| format!("Не удалось прочитать OAuth callback: {error}"))?,
    );
    let mut request_line = String::new();
    reader
        .take((MAX_CALLBACK_LINE_BYTES + 1) as u64)
        .read_line(&mut request_line)
        .map_err(|error| format!("Не удалось прочитать OAuth callback: {error}"))?;
    if request_line.len() > MAX_CALLBACK_LINE_BYTES {
        return Err("Слишком длинный OAuth callback.".to_owned());
    }
    let mut parts = request_line.split_whitespace();
    if parts.next() != Some("GET") {
        return Err("Ожидался GET-запрос OAuth callback.".to_owned());
    }
    let target = parts
        .next()
        .ok_or_else(|| "В OAuth callback отсутствует адрес.".to_owned())?;
    let protocol = parts.next();
    if protocol != Some("HTTP/1.1") && protocol != Some("HTTP/1.0") {
        return Err("Некорректный HTTP-запрос OAuth callback.".to_owned());
    }
    let result = parse_callback_target(target, expected_state)?;
    if matches!(result, CallbackResult::Denied) {
        let _ = write_callback_response(stream, 200, "Авторизация отменена. Вернитесь в Polygram.");
        return Ok(result);
    }
    let CallbackResult::Code(_) = &result else {
        unreachable!("denial was returned above");
    };
    write_callback_response(
        stream,
        200,
        "Ответ Google получен. Вернитесь в Polygram, приложение завершает подключение.",
    )
    .map_err(|error| format!("Не удалось подтвердить OAuth callback: {error}"))?;
    Ok(result)
}

fn parse_callback_target(target: &str, expected_state: &str) -> Result<CallbackResult, String> {
    let (path, query) = target
        .split_once('?')
        .ok_or_else(|| "В OAuth callback отсутствуют параметры.".to_owned())?;
    if path != CALLBACK_PATH {
        return Err("Неизвестный адрес OAuth callback.".to_owned());
    }
    let parameters = parse_query(query)?;
    if parameters.get("state").map(String::as_str) != Some(expected_state) {
        return Err("Не удалось проверить состояние OAuth callback.".to_owned());
    }
    if let Some(error) = parameters.get("error") {
        let safe_error = error
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || *character == '_')
            .take(80)
            .collect::<String>();
        return if safe_error == "access_denied" {
            Ok(CallbackResult::Denied)
        } else {
            Err(format!("Google отказал в авторизации ({safe_error})."))
        };
    }
    let code = parameters
        .get("code")
        .filter(|code| !code.trim().is_empty())
        .cloned()
        .ok_or_else(|| "Google не вернул код авторизации.".to_owned())?;
    Ok(CallbackResult::Code(code))
}

fn exchange_authorization_code(
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
    client_secret: Option<&str>,
) -> Result<(String, String), String> {
    exchange_authorization_code_with_secret_and_endpoint(
        client_id,
        code,
        verifier,
        redirect_uri,
        client_secret,
        GOOGLE_TOKEN_URL,
    )
}

fn exchange_authorization_code_with_endpoint(
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
    token_url: &str,
) -> Result<(String, String), String> {
    exchange_authorization_code_with_secret_and_endpoint(
        client_id,
        code,
        verifier,
        redirect_uri,
        None,
        token_url,
    )
}

fn exchange_authorization_code_with_secret_and_endpoint(
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
    client_secret: Option<&str>,
    token_url: &str,
) -> Result<(String, String), String> {
    let mut fields = vec![
        ("grant_type", "authorization_code"),
        ("client_id", client_id),
        ("code", code),
        ("code_verifier", verifier),
        ("redirect_uri", redirect_uri),
    ];
    if let Some(client_secret) = client_secret.filter(|secret| !secret.trim().is_empty()) {
        fields.push(("client_secret", client_secret));
    }
    let body = form_body(&fields);
    let response = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build()
        .post(token_url)
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&body);
    let response = match response {
        Ok(response) => response,
        Err(ureq::Error::Status(status, response)) => {
            let detail = super::service::response_error_detail(
                response,
                &[code, verifier, client_secret.unwrap_or_default()],
            );
            return Err(match detail {
                Some(detail) => {
                    format!("Google OAuth token endpoint вернул HTTP {status}: {detail}")
                }
                None => format!("Google OAuth token endpoint вернул HTTP {status}"),
            });
        }
        Err(ureq::Error::Transport(error)) => {
            let mut message = error
                .to_string()
                .replace(code, "••••")
                .replace(verifier, "••••");
            if let Some(secret) = client_secret.filter(|secret| !secret.is_empty()) {
                message = message.replace(secret, "••••");
            }
            return Err(format!("Ошибка соединения с Google OAuth: {message}"));
        }
    };
    let response = response
        .into_json::<JsonValue>()
        .map_err(|_| "Google OAuth token endpoint вернул некорректный JSON.".to_owned())?;
    let access_token = response
        .get("access_token")
        .and_then(JsonValue::as_str)
        .filter(|token| !token.trim().is_empty())
        .ok_or_else(|| "Google OAuth не вернул access token.".to_owned())?;
    let refresh_token = response
        .get("refresh_token")
        .and_then(JsonValue::as_str)
        .filter(|token| !token.trim().is_empty())
        .ok_or_else(|| {
            "Google не вернул refresh token. Повторите вход с подтверждением доступа.".to_owned()
        })?;
    Ok((access_token.to_owned(), refresh_token.to_owned()))
}

fn discover_google_analytics_properties(
    access_token: &str,
) -> Result<Vec<GoogleAnalyticsProperty>, String> {
    discover_properties_with_endpoint(access_token, GOOGLE_ANALYTICS_ADMIN_URL)
}

fn discover_properties_with_endpoint(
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
                let detail = super::service::response_error_detail(response, &[access_token]);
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

fn authorization_url(
    client_id: &str,
    scope: &str,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
) -> String {
    let parameters = [
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("scope", scope),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("state", state),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
    ];
    format!("{GOOGLE_AUTHORIZATION_URL}?{}", form_body(&parameters))
}

fn pkce_challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn random_hex() -> String {
    rand::random::<[u8; 32]>()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn form_body(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(name, value)| {
            format!(
                "{}={}",
                super::service::percent_encode_query_component(name),
                super::service::percent_encode_query_component(value)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn append_query_parameter(url: &str, name: &str, value: &str) -> String {
    let separator = if url.contains('?') { "&" } else { "?" };
    format!("{url}{separator}{}", form_body(&[(name, value)]))
}

fn parse_query(query: &str) -> Result<std::collections::HashMap<String, String>, String> {
    let mut parameters = std::collections::HashMap::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        parameters.insert(
            decode_query_component(name)?,
            decode_query_component(value)?,
        );
    }
    Ok(parameters)
}

fn decode_query_component(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes.get(index + 1).and_then(|byte| hex_value(*byte));
                let low = bytes.get(index + 2).and_then(|byte| hex_value(*byte));
                let (Some(high), Some(low)) = (high, low) else {
                    return Err("Некорректное кодирование OAuth callback.".to_owned());
                };
                decoded.push((high << 4) | low);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| "Некорректный UTF-8 в OAuth callback.".to_owned())
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn write_callback_response(
    stream: &mut TcpStream,
    status: u16,
    message: &str,
) -> std::io::Result<()> {
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let body =
        format!("<!doctype html><meta charset=\"utf-8\"><title>Polygram</title><p>{message}</p>");
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes())?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, Read, Write};

    #[test]
    fn pkce_challenge_uses_rfc_7636_s256_vector() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn authorization_url_requests_offline_read_only_consent_with_pkce() {
        let url = authorization_url(
            "desktop-client.apps.googleusercontent.com",
            "https://www.googleapis.com/auth/analytics.readonly",
            "http://127.0.0.1:43123",
            "random-state",
            "challenge",
        );
        assert!(url.starts_with(GOOGLE_AUTHORIZATION_URL));
        assert!(url.contains("access_type=offline"));
        assert!(url.contains("prompt=consent"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fanalytics.readonly"));
        assert!(!url.contains("client_secret"));
    }

    #[test]
    fn callback_query_decodes_code_and_rejects_malformed_encoding() {
        let query = parse_query("state=s&code=abc%2Bdef%2Fghi").expect("parse query");
        assert_eq!(query.get("code").map(String::as_str), Some("abc+def/ghi"));
        assert!(parse_query("state=%XY").is_err());
        assert!(parse_callback_target("/?state=wrong&code=abc", "expected").is_err());
        assert!(matches!(
            parse_callback_target("/?state=expected&error=access_denied", "expected"),
            Ok(CallbackResult::Denied)
        ));
    }

    #[test]
    fn loopback_callback_accepts_only_the_expected_state() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind callback listener");
        let address: std::net::SocketAddr = listener.local_addr().expect("callback address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept callback");
            read_callback(&mut stream, "expected-state").expect("validate callback")
        });
        let mut client = TcpStream::connect(address).expect("connect callback");
        client
            .write_all(
                b"GET /?code=authorization-code&state=expected-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            )
            .expect("send callback");
        let mut response = String::new();
        client
            .read_to_string(&mut response)
            .expect("read callback response");

        assert!(response.contains("HTTP/1.1 200 OK"));
        assert!(response.contains("приложение завершает подключение"));
        assert!(matches!(
            server.join().expect("join callback server"),
            CallbackResult::Code(code) if code == "authorization-code"
        ));
    }

    #[test]
    fn discovers_ga4_properties_by_id_and_name() {
        let response = serde_json::json!({
            "accountSummaries": [{
                "displayName": "Main account",
                "propertySummaries": [
                    {"property": "properties/123456", "displayName": "Website"},
                    {"property": "properties/123456", "displayName": "Duplicate"}
                ]
            }]
        });
        let properties = parse_properties(&response);
        assert_eq!(properties.len(), 1);
        assert_eq!(properties[0].property_id, "123456");
        assert_eq!(properties[0].display_name, "Website");
        assert_eq!(properties[0].account_name, "Main account");
    }

    #[test]
    fn authorization_code_exchange_uses_pkce_without_a_client_secret() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind token endpoint");
        let address = listener.local_addr().expect("token endpoint address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept token request");
            let request = read_http_request(&mut stream);
            assert!(request.contains("grant_type=authorization_code"));
            assert!(request.contains("client_id=desktop-client"));
            assert!(request.contains("code=authorization-code"));
            assert!(request.contains("code_verifier=verifier-value"));
            assert!(request.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A4567"));
            assert!(!request.contains("client_secret"));
            write_json_response(
                &mut stream,
                r#"{"access_token":"temporary-access","refresh_token":"durable-refresh"}"#,
            );
        });

        let tokens = exchange_authorization_code_with_endpoint(
            "desktop-client",
            "authorization-code",
            "verifier-value",
            "http://127.0.0.1:4567",
            &format!("http://{address}/token"),
        )
        .expect("exchange authorization code");

        assert_eq!(
            tokens,
            ("temporary-access".to_owned(), "durable-refresh".to_owned())
        );
        server.join().expect("join token server");
    }

    #[test]
    fn authorization_code_exchange_includes_optional_client_secret() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind token endpoint");
        let address = listener.local_addr().expect("token endpoint address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept token request");
            let request = read_http_request(&mut stream);
            assert!(request.contains("client_secret=client%2Fsecret"));
            write_json_response(
                &mut stream,
                r#"{"access_token":"temporary-access","refresh_token":"durable-refresh"}"#,
            );
        });

        let tokens = exchange_authorization_code_with_secret_and_endpoint(
            "desktop-client",
            "authorization-code",
            "verifier-value",
            "http://127.0.0.1:4567",
            Some("client/secret"),
            &format!("http://{address}/token"),
        )
        .expect("exchange authorization code");

        assert_eq!(
            tokens,
            ("temporary-access".to_owned(), "durable-refresh".to_owned())
        );
        server.join().expect("join token server");
    }

    #[test]
    fn stored_oauth_credentials_preserve_client_secret_for_refresh() {
        assert_eq!(
            client_secret_from_stored_secret("client-secret"),
            Some("client-secret".to_owned())
        );
        assert_eq!(
            client_secret_from_stored_secret(
                r#"{"client_secret":"saved-secret","refresh_token":"refresh"}"#
            ),
            Some("saved-secret".to_owned())
        );
        assert_eq!(
            client_secret_from_stored_secret(r#"{"refresh_token":"refresh"}"#),
            None
        );
    }

    #[test]
    fn lists_ga4_properties_across_pages_without_exposing_access_token() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind Admin API");
        let address = listener.local_addr().expect("Admin API address");
        let server = std::thread::spawn(move || {
            for page in 0..2 {
                let (mut stream, _) = listener.accept().expect("accept Admin API request");
                let request = read_http_request(&mut stream);
                assert!(
                    request
                        .to_ascii_lowercase()
                        .contains("authorization: bearer temporary-access")
                );
                let body = if page == 0 {
                    r#"{"accountSummaries":[{"displayName":"Account","propertySummaries":[{"property":"properties/111","displayName":"Site"}]}],"nextPageToken":"page/2"}"#
                } else {
                    assert!(request.contains("pageToken=page%2F2"));
                    r#"{"accountSummaries":[{"displayName":"Account","propertySummaries":[{"property":"properties/222","displayName":"App"}]}]}"#
                };
                write_json_response(&mut stream, body);
            }
        });

        let properties = discover_properties_with_endpoint(
            "temporary-access",
            &format!("http://{address}/summaries"),
        )
        .expect("list all properties");

        assert_eq!(
            properties
                .iter()
                .map(|property| property.property_id.as_str())
                .collect::<Vec<_>>(),
            ["111", "222"]
        );
        server.join().expect("join Admin API server");
    }

    fn read_http_request(stream: &mut TcpStream) -> String {
        let mut reader = BufReader::new(stream.try_clone().expect("clone request stream"));
        let mut request_line = String::new();
        reader
            .read_line(&mut request_line)
            .expect("read request line");
        let mut headers = Vec::new();
        let mut content_length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).expect("read header");
            if line == "\r\n" || line == "\n" || line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    content_length = value.trim().parse::<usize>().expect("content length");
                }
            }
            headers.push(line);
        }
        let mut body = vec![0_u8; content_length];
        reader.read_exact(&mut body).expect("read request body");
        let body = String::from_utf8_lossy(&body);
        format!("{request_line}{}{body}", headers.join(""))
    }

    fn write_json_response(stream: &mut TcpStream, body: &str) {
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream
            .write_all(response.as_bytes())
            .expect("write JSON response");
    }
}

fn parse_properties(response: &JsonValue) -> Vec<GoogleAnalyticsProperty> {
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

pub(super) fn client_secret_from_stored_secret(secret: &str) -> Option<String> {
    if let Ok(JsonValue::Object(credentials)) = serde_json::from_str::<JsonValue>(secret) {
        return credentials
            .get("client_secret")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|secret| !secret.is_empty())
            .map(str::to_owned);
    }

    let secret = secret.trim();
    (!secret.is_empty()).then(|| secret.to_owned())
}
