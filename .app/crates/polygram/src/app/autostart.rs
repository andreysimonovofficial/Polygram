//! Запуск установленного Polygram вместе с Windows.
//!
//! Нужен серверу: после перезагрузки агенты и ноутбук снова находят Polygram без человека.
//! Запись лежит в разделе `Run` текущего пользователя, права администратора не нужны.

use crate::app::paths;

/// С этим ключом Polygram открывается свёрнутым и не закрывает чужие окна.
pub const MINIMIZED_ARG: &str = "--minimized";

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
/// Имя записи; его же убирает удаление программы в `installer/polygram.iss`.
const VALUE: &str = "Polygram";

/// Запуск из репозитория в автозапуск не ставится.
pub fn available() -> bool {
    paths::install_dir().is_some()
}

/// Polygram запущен с просьбой остаться свёрнутым.
pub fn starts_minimized() -> bool {
    std::env::args().any(|argument| argument == MINIMIZED_ARG)
}

pub fn enabled() -> bool {
    is_set(RUN_KEY)
}

pub fn set(enabled: bool) -> Result<(), String> {
    if !enabled {
        return remove(RUN_KEY);
    }
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    add(
        RUN_KEY,
        &format!("\"{}\" {MINIMIZED_ARG}", program.display()),
    )
}

fn is_set(key: &str) -> bool {
    reg(&["query", key, "/v", VALUE]).is_ok()
}

fn add(key: &str, command: &str) -> Result<(), String> {
    reg(&["add", key, "/v", VALUE, "/t", "REG_SZ", "/d", command, "/f"]).map(|_| ())
}

fn remove(key: &str) -> Result<(), String> {
    if !is_set(key) {
        return Ok(());
    }
    reg(&["delete", key, "/v", VALUE, "/f"]).map(|_| ())
}

fn reg(arguments: &[&str]) -> Result<String, String> {
    let output = paths::hidden_command("reg")
        .args(arguments)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err("Windows не изменила автозапуск".to_owned())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn entry_is_added_with_quoted_path_and_removed() {
        // Настоящий раздел автозапуска тест не трогает.
        let key = format!(r"HKCU\Software\PolygramTest{}", std::process::id());
        assert!(!is_set(&key));
        remove(&key).expect("nothing to remove");
        add(
            &key,
            r#""C:\Program Files\Polygram\polygram.exe" --minimized"#,
        )
        .expect("add");
        let stored = reg(&["query", &key, "/v", VALUE]).expect("query");
        remove(&key).expect("remove");
        let left = is_set(&key);
        reg(&["delete", &key, "/f"]).expect("delete test key");
        assert!(
            stored.contains(r#""C:\Program Files\Polygram\polygram.exe" --minimized"#),
            "{stored}"
        );
        assert!(!left);
    }
}
