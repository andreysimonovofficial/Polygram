//! Вход через Google в обычном браузере. Пароль Polygram не видит: браузер возвращает
//! на этот компьютер одноразовый код, бесполезный без проверочного значения из памяти.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::json;

use super::api::{post, Failure, ADDRESS};
use super::secure::{hex, random};

const PATIENCE: Duration = Duration::from_secs(10 * 60);
const PAGE: &str = "<!doctype html><html lang=\"ru\"><meta charset=\"utf-8\"><title>Polygram</title><p>Готово. Вернитесь в Polygram, эту страницу можно закрыть.</p></html>";

/// Начатый вход: адрес для браузера и ожидание ответа на `127.0.0.1`.
pub(super) struct SignIn {
    pub(super) url: String,
    listener: TcpListener,
    state: String,
    verifier: String,
}

impl SignIn {
    pub(super) fn new() -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|error| format!("Вход не начат: {error}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        let port = listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port();
        let (state, verifier) = (hex(&random::<32>()?), hex(&random::<32>()?));
        let challenge = URL_SAFE_NO_PAD.encode(ring::digest::digest(
            &ring::digest::SHA256,
            verifier.as_bytes(),
        ));
        let url = format!("{ADDRESS}/app?challenge={challenge}&port={port}&state={state}");
        Ok(Self {
            url,
            listener,
            state,
            verifier,
        })
    }

    /// Ждёт человека и меняет код на ключ этого устройства.
    pub(super) fn finish(self, name: &str, cancelled: &AtomicBool) -> Result<String, String> {
        let code = self.wait(cancelled)?;
        let body = json!({ "code": code, "verifier": self.verifier, "name": name });
        let answer = post("/app/token", None, &body).map_err(Failure::text)?;
        answer["token"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "Вход не завершён. Повторите.".to_owned())
    }

    fn wait(&self, cancelled: &AtomicBool) -> Result<String, String> {
        let started = Instant::now();
        while started.elapsed() < PATIENCE {
            if cancelled.load(Ordering::Relaxed) {
                return Err(String::new());
            }
            if let Ok((stream, _)) = self.listener.accept() {
                if let Some(result) = self.answer(stream) {
                    return result;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("Время входа вышло. Нажмите «Войти через Google» ещё раз.".to_owned())
    }

    /// `None` — посторонний запрос: вход продолжает ждать свой ответ.
    fn answer(&self, mut stream: TcpStream) -> Option<Result<String, String>> {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buffer = [0; 4096];
        let count = stream.read(&mut buffer).ok()?;
        let request = String::from_utf8_lossy(&buffer[..count]).into_owned();
        let result = self.parse(request.lines().next()?);
        let (status, page) = if result.is_some() {
            ("200 OK", PAGE)
        } else {
            ("404 Not Found", "")
        };
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        result
    }

    fn parse(&self, line: &str) -> Option<Result<String, String>> {
        let query = line.strip_prefix("GET /?")?.split(' ').next()?;
        let value = |name: &str| {
            query
                .split('&')
                .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
        };
        if value("state") != Some(self.state.as_str()) {
            return None;
        }
        Some(match value("code") {
            Some(code) if code.len() == 64 && code.bytes().all(|byte| byte.is_ascii_hexdigit()) => {
                Ok(code.to_owned())
            }
            _ => Err("Вход отменён.".to_owned()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_answer_to_this_sign_in_is_accepted() {
        let sign_in = SignIn::new().unwrap();
        let code = "a".repeat(64);
        assert!(
            !sign_in.url.contains(&sign_in.verifier),
            "проверочное значение не покидает программу"
        );
        assert!(sign_in
            .parse(&format!("GET /?code={code}&state=чужой HTTP/1.1"))
            .is_none());
        assert!(sign_in.parse("GET /favicon.ico HTTP/1.1").is_none());
        let own =
            |rest: &str| sign_in.parse(&format!("GET /?state={}{rest} HTTP/1.1", sign_in.state));
        assert_eq!(own(&format!("&code={code}")), Some(Ok(code.clone())));
        assert!(own("&error=denied").unwrap().is_err());
        assert!(own("&code=../../x").unwrap().is_err());
    }

    #[test]
    fn browser_gets_a_page_and_the_program_gets_the_code() {
        let sign_in = SignIn::new().unwrap();
        let address = sign_in.listener.local_addr().unwrap();
        let line = format!(
            "GET /?state={}&code={} HTTP/1.1\r\n\r\n",
            sign_in.state,
            "b".repeat(64)
        );
        let browser = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();
            stream.write_all(line.as_bytes()).unwrap();
            let mut page = String::new();
            stream.read_to_string(&mut page).unwrap();
            page
        });
        assert_eq!(sign_in.wait(&AtomicBool::new(false)), Ok("b".repeat(64)));
        assert!(browser.join().unwrap().contains("Вернитесь в Polygram"));
    }
}
