//! Получение описания выпуска и установщика. Работает только в фоновом потоке.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::manifest::{self, Release};

/// Описание последнего выпуска.
const RELEASE_URL: &str =
    "https://github.com/andreysimonovofficial/Polygram/releases/latest/download/polygram-update.json";
/// Другой адрес описания для проверок. Подпись проверяется всегда.
const RELEASE_URL_ENV: &str = "POLYGRAM_UPDATE_URL";

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build()
}

/// Новый выпуск, если он есть.
pub fn check(current: &str) -> Result<Option<Release>, String> {
    let url = std::env::var(RELEASE_URL_ENV).unwrap_or_else(|_| RELEASE_URL.to_owned());
    let mut data = Vec::new();
    agent()
        .get(&url)
        .call()
        .map_err(|error| error.to_string())?
        .into_reader()
        .take(64 * 1024)
        .read_to_end(&mut data)
        .map_err(|error| error.to_string())?;
    let release = manifest::verify(&data, &manifest::public_key()?)?;
    Ok(manifest::is_newer(&release.version, current).then_some(release))
}

/// Скачивает установщик и возвращает путь только к проверенному файлу.
pub fn fetch(release: &Release, directory: &Path) -> Result<PathBuf, String> {
    let target = directory.join(file_name(&release.version));
    if verify_file(&target, release).is_ok() {
        return Ok(target);
    }
    let response = agent()
        .get(&release.url)
        .call()
        .map_err(|error| error.to_string())?;
    store(response.into_reader(), release, directory)
}

fn file_name(version: &str) -> String {
    format!("Polygram-Setup-{version}.exe")
}

fn store(reader: impl Read, release: &Release, directory: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    let target = directory.join(file_name(&release.version));
    let partial = target.with_extension("partial");
    let result = write_partial(reader, release, &partial)
        .and_then(|_| verify_file(&partial, release))
        .and_then(|_| std::fs::rename(&partial, &target).map_err(|error| error.to_string()));
    if let Err(error) = result {
        let _ = std::fs::remove_file(&partial);
        return Err(error);
    }
    Ok(target)
}

fn write_partial(reader: impl Read, release: &Release, partial: &Path) -> Result<(), String> {
    let mut file = std::fs::File::create(partial).map_err(|error| error.to_string())?;
    // Лишний байт выдаёт файл, который больше обещанного.
    std::io::copy(&mut reader.take(release.size + 1), &mut file)
        .and_then(|_| file.flush())
        .and_then(|_| file.sync_all())
        .map_err(|error| error.to_string())
}

/// Сверяет размер и контрольную сумму файла с подписанным описанием.
pub fn verify_file(path: &Path, release: &Release) -> Result<(), String> {
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    if size != release.size {
        return Err(format!(
            "файл скачан не полностью: {size} из {} байт",
            release.size
        ));
    }
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    let actual: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual.eq_ignore_ascii_case(&release.sha256) {
        Ok(())
    } else {
        Err("контрольная сумма установщика не совпала".to_owned())
    }
}

/// Удаляет установщики, которые уже не новее текущей версии, и обрывки загрузок.
pub fn prune(directory: &Path, current: &str) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(rest) = name.strip_prefix("Polygram-Setup-") else {
            continue;
        };
        let outdated = rest
            .strip_suffix(".exe")
            .is_some_and(|version| !manifest::is_newer(version, current));
        if outdated || rest.ends_with(".partial") {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(content: &[u8]) -> Release {
        Release {
            version: "0.1.6".to_owned(),
            url: "https://example.com/a.exe".to_owned(),
            size: content.len() as u64,
            sha256: Sha256::digest(content)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        }
    }

    fn directory(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("polygram_update_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        path
    }

    #[test]
    fn only_complete_and_genuine_file_is_kept() {
        let directory = directory("verify");
        let release = release(b"installer");
        for bad in [&b"instal"[..], b"INSTALLER", b"installer plus"] {
            assert!(store(bad, &release, &directory).is_err());
            assert_eq!(
                std::fs::read_dir(&directory).unwrap().count(),
                0,
                "обрывок удалён"
            );
        }
        let path = store(&b"installer"[..], &release, &directory).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"installer");
        std::fs::write(&path, b"INSTALLER").unwrap();
        assert!(
            verify_file(&path, &release).is_err(),
            "подмена после загрузки"
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn broken_connection_leaves_nothing_to_run() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("обрыв"))
            }
        }
        let directory = directory("broken");
        assert!(store(Broken, &release(b"installer"), &directory).is_err());
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 0);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn prune_keeps_only_newer_installer_and_foreign_files() {
        let directory = directory("prune");
        std::fs::create_dir_all(&directory).unwrap();
        for name in [
            "Polygram-Setup-0.1.5.exe",
            "Polygram-Setup-0.1.6.exe",
            "Polygram-Setup-0.1.7.partial",
            "заметка.txt",
        ] {
            std::fs::write(directory.join(name), "").unwrap();
        }
        prune(&directory, "0.1.5");
        let mut left: Vec<_> = std::fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["Polygram-Setup-0.1.6.exe", "заметка.txt"]);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
