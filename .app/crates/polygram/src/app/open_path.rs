//! Открытие сохранённого доказательства средствами операционной системы.

/// Эти файлы только показывают содержимое. Остальные могли бы запустить программу.
const SHOWN: [&str; 26] = [
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "pdf", "txt", "md", "csv", "json", "log", "docx",
    "xlsx", "pptx", "odt", "rtf", "mp3", "wav", "ogg", "m4a", "mp4", "mov", "webm", "mkv", "zip",
];

/// Обращение к сетевой папке выдаёт вход Windows её серверу.
pub(super) fn is_network(path: &std::path::Path) -> bool {
    path.to_string_lossy()
        .replace('/', "\\")
        .starts_with("\\\\")
}

/// Открывает папку или документ. Файл, который мог бы запустить программу, только показывает в папке.
pub(super) fn open_path(path: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let path = path.trim().replace('/', "\\");
    if path.is_empty() {
        return Err("Путь к файлу пуст.".to_owned());
    }
    let file = std::path::Path::new(&path);
    if is_network(file) || path.contains('"') || !file.is_absolute() {
        return Err(format!("Этот путь не открывается: {path}"));
    }
    if !file.exists() {
        return Err(format!("Файла на этом компьютере нет: {path}"));
    }
    let extension = file
        .extension()
        .map(|text| text.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let arg = if file.is_dir() || SHOWN.contains(&extension.as_str()) {
        format!("\"{path}\"")
    } else {
        format!("/select,\"{path}\"")
    };
    std::process::Command::new("explorer")
        .raw_arg(arg)
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("Не удалось открыть путь: {error}"))
}
