//! Где лежат программа и данные пользователя.
//!
//! При запуске из репозитория всё, как раньше, ищется относительно рабочей папки.
//! У установленной версии программа лежит в папке установки, а карта, журналы и
//! настройки — в `%USERPROFILE%\Polygram\Данные`, поэтому обновление их не трогает.
//! Решение описано в `docs/DECISIONS/ADR-010-installer-and-updates.md`.

use std::path::{Path, PathBuf};

/// Файл рядом с `polygram.exe`, по которому узнаётся установленная версия.
pub const INSTALL_MARKER: &str = "installed.txt";
/// Отдельная папка данных установленной версии: для проверок и пробной карты.
pub const DATA_DIR_ENV: &str = "POLYGRAM_DATA_DIR";

const VOICE_MODEL: &str = "voice/models/vosk-model-small-ru-0.22";

/// Папка установки, если запущена установленная версия.
pub fn install_dir() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable.parent()?;
    is_installed(directory).then(|| directory.to_path_buf())
}

fn is_installed(directory: &Path) -> bool {
    directory.join(INSTALL_MARKER).is_file()
}

/// Переходит в папку данных. Вызывается до создания приложения и его потоков.
pub fn prepare() -> Result<(), String> {
    if install_dir().is_none() {
        return Ok(());
    }
    let data = data_dir().ok_or("Не найдена папка пользователя Windows")?;
    std::fs::create_dir_all(&data)
        .and_then(|_| std::env::set_current_dir(&data))
        .map_err(|error| format!("Папка данных {} недоступна: {error}", data.display()))?;
    // Python-помощники по умолчанию ищут журналы рядом с программой.
    for (variable, path) in [
        ("POLYGRAM_MCP_CONNECTION", "logs/mcp-connection.json"),
        ("POLYGRAM_VOICE_EVENTS", "logs/poly-events"),
    ] {
        if std::env::var_os(variable).is_none() {
            std::env::set_var(variable, data.join(path));
        }
    }
    Ok(())
}

/// Карта открыта в отдельной папке данных, например для репетиции.
pub fn separate_data() -> bool {
    std::env::var_os(DATA_DIR_ENV).is_some()
}

fn data_dir() -> Option<PathBuf> {
    std::env::var_os(DATA_DIR_ENV)
        .map(PathBuf::from)
        .or_else(|| {
            Some(
                PathBuf::from(std::env::var_os("USERPROFILE")?)
                    .join("Polygram")
                    .join("Данные"),
            )
        })
}

/// Python, которым запускаются голос, тексты и производство.
pub fn python() -> PathBuf {
    python_in(install_dir().as_deref())
}

fn python_in(install: Option<&Path>) -> PathBuf {
    match install {
        Some(directory) => directory.join("voice/python/python.exe"),
        None => PathBuf::from("voice/.venv/Scripts/python.exe"),
    }
}

/// Сценарий из папки `voice`.
pub fn voice_script(name: &str) -> PathBuf {
    program_file(&format!("voice/{name}"))
}

/// Локальная модель распознавания речи.
pub fn voice_model() -> PathBuf {
    program_file(VOICE_MODEL)
}

fn program_file(relative: &str) -> PathBuf {
    match install_dir() {
        Some(directory) => directory.join(relative),
        None => PathBuf::from(relative),
    }
}

/// Служебная команда без мелькающего окна консоли.
pub fn hidden_command(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

/// Что сделать, если помощники Поли не найдены.
pub fn voice_missing() -> String {
    if install_dir().is_some() {
        "Файлы Поли повреждены. Установите Polygram заново: карта сохранится.".to_owned()
    } else {
        "Сначала выполните voice\\setup.ps1".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_run_keeps_relative_paths() {
        assert!(install_dir().is_none());
        assert_eq!(python(), PathBuf::from("voice/.venv/Scripts/python.exe"));
        assert_eq!(voice_script("a.py"), PathBuf::from("voice/a.py"));
        assert_eq!(voice_model(), PathBuf::from(VOICE_MODEL));
    }

    #[test]
    fn marker_distinguishes_installed_version() {
        let directory = std::env::temp_dir().join(format!("polygram_paths_{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        assert!(!is_installed(&directory));
        std::fs::write(directory.join(INSTALL_MARKER), "").unwrap();
        assert!(is_installed(&directory));
        assert_eq!(
            python_in(Some(&directory)),
            directory.join("voice/python/python.exe")
        );
        std::fs::remove_dir_all(directory).unwrap();
    }
}
