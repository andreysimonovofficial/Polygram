//! Минимальный HTTP-канал на loopback между MCP-прокси и UI-потоком.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::Sender;
use std::time::Duration;

use serde_json::{Value as JsonValue, json};

use super::ControlRequest;

const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// Запускает приёмник только на 127.0.0.1 со случайным портом и токеном экземпляра.
pub fn spawn(sender: Sender<ControlRequest>, ctx: egui::Context) -> Result<(u16, String), String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    let port = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    let token = format!("{:032x}", rand::random::<u128>());
    let worker_token = token.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                continue;
            };
            let sender = sender.clone();
            let ctx = ctx.clone();
            let token = worker_token.clone();
            std::thread::spawn(move || handle_connection(stream, sender, ctx, token));
        }
    });
    Ok((port, token))
}

fn handle_connection(
    mut stream: TcpStream,
    sender: Sender<ControlRequest>,
    ctx: egui::Context,
    token: String,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let request = match read_request(&mut stream, &token) {
        Ok(request) => request,
        Err((status, message)) => {
            let _ = write_response(&mut stream, status, json!({ "error": message }));
            return;
        }
    };
    let (response_sender, response_receiver) = std::sync::mpsc::channel();
    let control = ControlRequest {
        method: request.method,
        params: request.params,
        response: response_sender,
    };
    if sender.send(control).is_err() {
        let _ = write_response(
            &mut stream,
            503,
            json!({ "error": "Polygram UI is shutting down" }),
        );
        return;
    }
    ctx.request_repaint();
    match response_receiver.recv_timeout(Duration::from_secs(35)) {
        Ok(Ok(result)) => {
            let _ = write_response(&mut stream, 200, json!({ "result": result }));
        }
        Ok(Err(error)) => {
            let _ = write_response(&mut stream, 200, json!({ "error": error }));
        }
        Err(_) => {
            let _ = write_response(
                &mut stream,
                504,
                json!({ "error": "Polygram UI did not answer in time" }),
            );
        }
    }
}

#[derive(Debug)]
struct HttpRequest {
    method: String,
    params: JsonValue,
}

fn read_request(
    stream: &mut TcpStream,
    expected_token: &str,
) -> Result<HttpRequest, (u16, String)> {
    let mut reader = BufReader::new(
        stream
            .try_clone()
            .map_err(|error| (400, error.to_string()))?,
    );
    let mut first = String::new();
    reader
        .read_line(&mut first)
        .map_err(|error| (400, error.to_string()))?;
    if first.trim() != "POST /rpc HTTP/1.1" {
        return Err((404, "Only POST /rpc is supported".to_owned()));
    }
    let mut content_length = None;
    let mut authorized = false;
    loop {
        let mut line = String::new();
        let count = reader
            .read_line(&mut line)
            .map_err(|error| (400, error.to_string()))?;
        if count == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err((400, "Malformed HTTP header".to_owned()));
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim();
        match name.as_str() {
            "content-length" => {
                content_length = value.parse::<usize>().ok();
            }
            "authorization" => {
                authorized = value == format!("Bearer {expected_token}");
            }
            "origin" if !value.is_empty() => {
                return Err((403, "Browser-originated requests are rejected".to_owned()));
            }
            _ => {}
        }
    }
    if !authorized {
        return Err((401, "Invalid MCP connection token".to_owned()));
    }
    let length = content_length.ok_or((400, "Content-Length is required".to_owned()))?;
    if length > MAX_BODY_BYTES {
        return Err((413, "MCP request is too large".to_owned()));
    }
    let mut body = vec![0_u8; length];
    reader
        .read_exact(&mut body)
        .map_err(|error| (400, error.to_string()))?;
    let value: JsonValue = serde_json::from_slice(&body)
        .map_err(|error| (400, format!("Invalid JSON request: {error}")))?;
    let method = value
        .get("method")
        .and_then(JsonValue::as_str)
        .ok_or((400, "Command method is required".to_owned()))?
        .to_owned();
    Ok(HttpRequest {
        method,
        params: value.get("params").cloned().unwrap_or_else(|| json!({})),
    })
}

fn write_response(stream: &mut TcpStream, status: u16, body: JsonValue) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Error",
    };
    let body = serde_json::to_vec(&body)?;
    let headers = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        body.len()
    );
    stream.write_all(headers.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_required() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept request");
            let error = read_request(&mut stream, "secret").unwrap_err();
            assert_eq!(error.0, 401);
        });
        let mut client = TcpStream::connect(address).expect("connect test server");
        let body = r#"{"method":"get_workspace","params":{}}"#;
        write!(
            client,
            "POST /rpc HTTP/1.1\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        )
        .expect("write unauthorized request");
        server.join().expect("join test server");
    }
}
