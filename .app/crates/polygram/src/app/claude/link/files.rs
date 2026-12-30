//! Файлы между этим компьютером и сервером: части, приложенное к задаче и готовые результаты.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;

use serde_json::{json, Value};

use super::client::Remote;
use super::map::{decode, encode, PART};
use crate::app::claude::run::Event;
use crate::app::claude::{default_folder, own_folder, Request};
use crate::app::sidebar::notes::MAX_FILE;

const UNFINISHED: &str = ".part";
/// Присланное лежит в общей папке агентов: читать её разрешено каждому из них.
const RECEIVED: &str = "Присланное";
const FROM_SERVER: &str = "С сервера";

/// Имя файла без папок: чужой компьютер не должен писать мимо своей папки.
pub(super) fn plain(name: &str) -> Option<&str> {
    let safe = !name.is_empty()
        && !name.starts_with('.')
        && !name.ends_with(UNFINISHED)
        && !name.contains(['/', '\\', ':', '\0']);
    safe.then_some(name)
}

pub(super) fn read_part(path: &Path, part: u64) -> std::io::Result<(Vec<u8>, bool)> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let size = file.metadata()?.len();
    let start = part.saturating_mul(PART as u64);
    file.seek(SeekFrom::Start(start))?;
    let mut data = Vec::new();
    file.take(PART as u64).read_to_end(&mut data)?;
    let last = start + data.len() as u64 >= size;
    Ok((data, last))
}

/// Дописывает часть; целый файл сразу получает своё имя. Готовый файл не заменяет.
/// Повтор последней части после обрыва связи ничего не меняет.
pub(super) fn write_part(
    folder: &Path,
    name: &str,
    part: u64,
    data: &[u8],
    last: bool,
) -> Result<(), String> {
    use std::io::Write as _;
    let fail = |error: std::io::Error| format!("Файл не записан: {error}");
    let (target, partial) = (
        folder.join(name),
        folder.join(format!(".{name}{UNFINISHED}")),
    );
    std::fs::create_dir_all(folder).map_err(fail)?;
    let start = part.saturating_mul(PART as u64);
    let end = start + data.len() as u64;
    let size = |path: &Path| std::fs::metadata(path).map(|data| data.len()).ok();
    let have = if part == 0 {
        0
    } else {
        size(&partial).unwrap_or_default()
    };
    if part > 0 && last && have == 0 && size(&target) == Some(end) {
        return Ok(());
    }
    let repeated = part > 0 && have == end;
    if !repeated {
        if have != start || end > MAX_FILE {
            return Err("Передача файла прервалась.".to_owned());
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(part > 0)
            .truncate(part == 0)
            .open(&partial)
            .map_err(fail)?;
        file.write_all(data).map_err(fail)?;
    }
    if !last {
        return Ok(());
    }
    if target.exists() {
        std::fs::remove_file(&partial)
    } else {
        std::fs::rename(&partial, &target)
    }
    .map_err(fail)
}

/// Свободное имя в папке: `Отчёт 2.pdf`. Такой же файл второй раз не нужен.
fn keep(file: &Path, folder: &Path) -> std::io::Result<PathBuf> {
    let part =
        |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let (stem, extension) = (
        part(file.file_stem()),
        file.extension()
            .map(|text| format!(".{}", text.to_string_lossy()))
            .unwrap_or_default(),
    );
    let mut target = folder.join(format!("{stem}{extension}"));
    for number in 2.. {
        if !target.exists() {
            std::fs::rename(file, &target)?;
            break;
        }
        let size = |path: &Path| std::fs::metadata(path).map(|data| data.len());
        if size(&target)? == size(file)? && std::fs::read(&target)? == std::fs::read(file)? {
            std::fs::remove_file(file)?;
            break;
        }
        target = folder.join(format!("{stem} {number}{extension}"));
    }
    Ok(target)
}

impl Remote {
    /// Отправляет приложенное до начала работы. Задача возвращается с путями сервера; `None` — работу остановили.
    pub(super) fn bring(
        &self,
        request: &Request,
        boot: &Value,
        stopped: &AtomicBool,
        events: &Sender<Event>,
    ) -> Result<Option<String>, String> {
        let mut prompt = request.prompt.clone();
        let mut files = request.attached.clone();
        // Длинный путь раньше короткого, который может быть его началом.
        files.sort_by_key(|path| std::cmp::Reverse(path.len()));
        for (index, path) in files.iter().enumerate() {
            if !prompt.contains(path.as_str()) {
                continue;
            }
            let file = Path::new(path);
            let name = file
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .trim_start_matches('.')
                .to_owned();
            if !std::fs::metadata(file).is_ok_and(|data| data.is_file() && data.len() <= MAX_FILE)
                || plain(&name).is_none()
            {
                prompt = prompt.replace(
                    path,
                    &format!("{path} (остался на другом компьютере, на сервере его нет)"),
                );
                continue;
            }
            let _ = events.send(Event::Activity(format!("отправляет на сервер «{name}»")));
            for part in 0.. {
                let (data, last) = read_part(file, part)
                    .map_err(|error| format!("Файл «{name}» не прочитан: {error}"))?;
                let command = json!({ "op": "file_put", "boot": boot, "run": request.request_id, "index": index, "name": name,
                    "part": part, "last": last, "data": encode(&data) });
                let Some(answer) = self.insist(stopped, &command, None)? else {
                    return Ok(None);
                };
                if last {
                    prompt = prompt.replace(path, answer["path"].as_str().unwrap_or(path));
                    break;
                }
            }
        }
        Ok(Some(prompt))
    }

    /// Забирает готовые файлы в папку узла. Не пришедший файл ответа не отменяет.
    pub(super) fn collect(
        &self,
        request: &Request,
        names: &[String],
        stopped: &AtomicBool,
        events: &Sender<Event>,
    ) -> Result<(), String> {
        if names.is_empty() {
            return Ok(());
        }
        let folder = PathBuf::from(own_folder(&request.own_folder)?).join(FROM_SERVER);
        let loading = folder.join(".приём").join(&request.request_id);
        for (index, name) in names
            .iter()
            .enumerate()
            .filter(|(_, name)| plain(name).is_some())
        {
            let _ = events.send(Event::Activity(format!("забирает с сервера «{name}»")));
            let mut take = || -> Result<bool, String> {
                for part in 0.. {
                    let command = json!({ "op": "file_get", "run": request.request_id, "index": index, "part": part });
                    let Some(answer) = self.insist(stopped, &command, None)? else {
                        return Ok(false);
                    };
                    let data = decode(&answer["data"]).ok_or("Файл пришёл повреждённым.")?;
                    let last = answer["last"] == true;
                    write_part(&loading, name, part, &data, last)?;
                    if last {
                        break;
                    }
                }
                let path = keep(&loading.join(name), &folder).map_err(|error| error.to_string())?;
                let _ = events.send(Event::Wrote(path.to_string_lossy().into_owned()));
                Ok(true)
            };
            match take() {
                Ok(true) => {}
                Ok(false) => break,
                Err(error) => eprintln!("Файл «{name}» остался на сервере: {error}"),
            }
        }
        let _ = std::fs::remove_dir_all(&loading);
        let _ = std::fs::remove_dir(folder.join(".приём"));
        Ok(())
    }
}

/// Сторона сервера: складывает присланное и называет его путь здесь.
pub(super) fn receive(run: &str, command: &Value) -> Result<Value, String> {
    let safe = !run.is_empty()
        && run
            .chars()
            .all(|sign| sign.is_ascii_alphanumeric() || matches!(sign, '-' | '_'));
    let name = command["name"]
        .as_str()
        .and_then(plain)
        .filter(|_| safe)
        .ok_or("Неверное имя файла.")?;
    let index = command["index"].as_u64().unwrap_or_default().to_string();
    let folder = PathBuf::from(default_folder()?)
        .join(RECEIVED)
        .join(run)
        .join(index);
    let data = decode(&command["data"]).ok_or("Часть файла повреждена.")?;
    write_part(
        &folder,
        name,
        command["part"].as_u64().unwrap_or_default(),
        &data,
        command["last"] == true,
    )?;
    Ok(json!({ "path": folder.join(name) }))
}

/// Отдаёт только файлы, которые назвала сама законченная работа.
pub(super) fn give(finished: Option<&Value>, command: &Value) -> Result<Value, String> {
    let index = command["index"].as_u64().unwrap_or(u64::MAX);
    let path = finished
        .and_then(|finished| {
            finished["files"]
                .get(usize::try_from(index).ok()?)?
                .as_str()
        })
        .ok_or("Этого файла в ответе нет.")?;
    let (data, last) = read_part(
        Path::new(path),
        command["part"].as_u64().unwrap_or_default(),
    )
    .map_err(|error| format!("Файл не прочитан: {error}"))?;
    Ok(json!({ "data": encode(&data), "last": last }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_travels_in_parts_and_a_repeated_part_changes_nothing() {
        let root = std::env::temp_dir().join(format!("polygram_file_parts_{}", std::process::id()));
        let (from, to) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(&from).unwrap();
        let data: Vec<u8> = (0..PART * 2 + 7).map(|index| index as u8).collect();
        std::fs::write(from.join("фото.png"), &data).unwrap();
        for part in 0..3 {
            let (piece, last) = read_part(&from.join("фото.png"), part).unwrap();
            assert_eq!(last, part == 2);
            assert!(!to.join("фото.png").exists(), "незаконченный файл не виден");
            write_part(&to, "фото.png", part, &piece, last).unwrap();
            // Ответ потерялся, и компьютер прислал ту же часть снова.
            write_part(&to, "фото.png", part, &piece, last).unwrap();
        }
        assert_eq!(std::fs::read(to.join("фото.png")).unwrap(), data);
        assert!(
            write_part(&to, "фото.png", 5, b"x", true).is_err(),
            "оборванная передача не склеивается"
        );
        write_part(&to, "фото.png", 0, b"x", true).unwrap();
        assert_eq!(
            std::fs::read(to.join("фото.png")).unwrap(),
            data,
            "готовый файл не заменяется"
        );
        for name in ["../карта.json", "a\\b", "C:x", ".скрытый", ""] {
            assert_eq!(plain(name), None, "{name}");
        }
        // Такой же файл не повторяется, другой с тем же именем получает номер.
        std::fs::write(from.join("итог.txt"), "один").unwrap();
        assert_eq!(
            keep(&from.join("итог.txt"), &to).unwrap(),
            to.join("итог.txt")
        );
        std::fs::write(from.join("итог.txt"), "один").unwrap();
        assert_eq!(
            keep(&from.join("итог.txt"), &to).unwrap(),
            to.join("итог.txt")
        );
        std::fs::write(from.join("итог.txt"), "два").unwrap();
        assert_eq!(
            keep(&from.join("итог.txt"), &to).unwrap(),
            to.join("итог 2.txt")
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_server_takes_files_into_its_own_folder_and_gives_only_named_ones() {
        let run = format!("files-{}", std::process::id());
        let put = |run: &str, name: &str| {
            receive(
                run,
                &json!({ "name": name, "index": 1, "part": 0, "last": true, "data": encode(b"x") }),
            )
        };
        let path = PathBuf::from(
            put(&run, "план.txt").unwrap()["path"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
        assert!(
            path.starts_with(default_folder().unwrap()) && std::fs::read(&path).unwrap() == b"x"
        );
        assert!(put("../чужое", "план.txt").is_err() && put(&run, "..\\план.txt").is_err());

        let finished = json!({ "files": [path] });
        assert_eq!(
            give(Some(&finished), &json!({ "index": 0, "part": 0 })).unwrap()["last"],
            true
        );
        assert!(give(Some(&finished), &json!({ "index": 1 })).is_err());
        assert!(give(None, &json!({ "index": 0 })).is_err());
        std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }
}
