//! Открытие сохранённого доказательства средствами операционной системы.

pub(super) fn open_path(path: &str) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("Путь к файлу пуст.".to_owned());
    }
    #[cfg(windows)]
    std::process::Command::new("explorer")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Не удалось открыть путь: {error}"))
}
