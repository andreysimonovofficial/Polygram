//! Ответ браузера после входа.

use super::*;

pub(super) enum CallbackResult {
    Code(String),
    Denied,
}

pub(super) fn read_callback(
    stream: &mut TcpStream,
    expected_state: &str,
) -> Result<CallbackResult, String> {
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

pub(super) fn parse_callback_target(
    target: &str,
    expected_state: &str,
) -> Result<CallbackResult, String> {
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

pub(super) fn parse_query(
    query: &str,
) -> Result<std::collections::HashMap<String, String>, String> {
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

pub(super) fn decode_query_component(value: &str) -> Result<String, String> {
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

pub(super) fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(super) fn write_callback_response(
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
