//! Создание и изменение изображений: этим умеют пользоваться все агенты.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde_json::{json, Value as JsonValue};

use super::image_worker::{self, Worker};
use crate::app::{claude::ClaudeAccess, id::unique_id, PolygramApp};

const TIMEOUT: Duration = Duration::from_secs(300);
const FOLDER: &str = "Изображения";

pub(super) struct ImageJob {
    action_id: String,
    worker: Worker,
    started: Instant,
    download: PathBuf,
    output: PathBuf,
}

/// Имя файла без знаков, которых не бывает в именах Windows.
fn file_name(name: &str) -> String {
    let plain: String = name
        .trim()
        .trim_end_matches(".png")
        .chars()
        .map(|sign| {
            if sign.is_alphanumeric() || " -_".contains(sign) {
                sign
            } else {
                ' '
            }
        })
        .take(60)
        .collect();
    let words = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        "Изображение".to_owned()
    } else {
        words
    }
}

/// Готовые файлы не перезаписываются.
fn free_path(folder: &Path, name: &str) -> PathBuf {
    let numbered = (2..).map(|number| folder.join(format!("{name} {number}.png")));
    std::iter::once(folder.join(format!("{name}.png")))
        .chain(numbered)
        .find(|path| !path.exists())
        .unwrap_or_default()
}

/// Файл считается результатом, только если это настоящее изображение.
fn save_image(download: &Path, output: &Path) -> Result<(u32, u32), String> {
    let image = image::ImageReader::open(download)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|error| error.to_string())
        .and_then(|reader| reader.decode().map_err(|error| error.to_string()))
        .map_err(|error| format!("Модель вернула не изображение: {error}"))?;
    let temporary = output.with_extension("png.tmp");
    image
        .save_with_format(&temporary, image::ImageFormat::Png)
        .map_err(|error| format!("Изображение не сохранено: {error}"))?;
    std::fs::rename(&temporary, output)
        .map_err(|error| format!("Изображение не сохранено: {error}"))?;
    Ok((image.width(), image.height()))
}

impl PolygramApp {
    /// Отвечает сразу; готовый файл агент получает через `get_action_result`.
    pub(crate) fn create_image(&mut self, params: &JsonValue) -> Result<JsonValue, String> {
        let text = |name: &str| {
            params
                .get(name)
                .and_then(JsonValue::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
        };
        let prompt = text("prompt").ok_or("Опишите изображение в prompt.")?;
        let node = text("object_id").unwrap_or_default();
        let link = self.sidebar.node_config(node).claude;
        if link.enabled && link.access == ClaudeAccess::Read {
            return Err("Этому агенту можно только читать. Чтобы он сохранял изображения, человек даёт ему доступ к файлам в настройках чата.".to_owned());
        }
        let config = self.voice.image_config();
        let missing = config.missing_requirements();
        if !missing.is_empty() {
            return Err(format!(
                "Для изображений нужно настроить: {}.",
                missing.join(", ")
            ));
        }
        let root = PathBuf::from(self.folder_here(node)?);
        let input = text("input_path")
            .map(|path| inside(&root, path))
            .transpose()?;
        let folder = root.join(FOLDER);
        std::fs::create_dir_all(&folder)
            .map_err(|error| format!("Папка изображений не создана: {error}"))?;
        let output = free_path(&folder, &file_name(text("name").unwrap_or_default()));
        let id = unique_id("image");
        let download = output.with_extension(format!("{id}.download"));
        let worker = image_worker::spawn(&config, &id, prompt, input.as_deref(), &download)?;
        let action_id = self.actions.begin("image");
        self.runs.images.push(ImageJob {
            action_id: action_id.clone(),
            worker,
            started: Instant::now(),
            download,
            output,
        });
        Ok(json!({
            "action_id": action_id,
            "status": "pending",
            "wait": true,
            "message": "Изображение создаётся. Файл будет готов, когда get_action_result вернёт status=completed.",
        }))
    }

    pub(super) fn poll_images(&mut self) {
        let mut waiting = Vec::new();
        for mut job in std::mem::take(&mut self.runs.images) {
            let outcome = match job.worker.outcome() {
                None if job.started.elapsed() < TIMEOUT => {
                    waiting.push(job);
                    continue;
                }
                None => Err(
                    "Изображение не готово за пять минут. Сам Polygram не повторяет.".to_owned(),
                ),
                Some(outcome) => outcome.and_then(|()| save_image(&job.download, &job.output)),
            };
            let _ = std::fs::remove_file(&job.download);
            let result = match outcome {
                Ok((width, height)) => json!({
                    "status": "completed", "path": job.output.to_string_lossy(), "width": width, "height": height,
                }),
                Err(error) => json!({ "status": "failed", "error": error }),
            };
            self.actions.complete(job.action_id.clone(), result);
        }
        self.runs.images = waiting;
    }
}

/// Исходный файл уходит в сервис изображений, поэтому берётся только из папки агента.
fn inside(root: &Path, path: &str) -> Result<PathBuf, String> {
    let full = root
        .join(path)
        .canonicalize()
        .map_err(|_| format!("Файла «{path}» нет."))?;
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    if full.starts_with(&root) && full.is_file() {
        Ok(full)
    } else {
        Err("Изменить можно только изображение из папки этого агента.".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_image_from_the_own_folder_counts() {
        let root = std::env::temp_dir().join(unique_id("polygram_image"));
        let own = root.join("own");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(root.join("secret.txt"), "x").unwrap();
        std::fs::write(own.join("answer.download"), "не картинка").unwrap();
        assert!(inside(&own, "../secret.txt").is_err());
        assert!(inside(&own, "answer.download").is_ok());

        let output = free_path(&own, &file_name("Обложка: выпуск/7.png"));
        assert_eq!(output, own.join("Обложка выпуск 7.png"));
        assert!(save_image(&own.join("answer.download"), &output).is_err());
        assert!(!output.exists());
        let picture = image::RgbaImage::from_pixel(4, 3, image::Rgba([1, 2, 3, 255]));
        picture
            .save_with_format(own.join("answer.download"), image::ImageFormat::Jpeg)
            .unwrap_or_else(|_| {
                image::DynamicImage::from(picture.clone())
                    .to_rgb8()
                    .save_with_format(own.join("answer.download"), image::ImageFormat::Jpeg)
                    .unwrap();
            });
        assert_eq!(
            save_image(&own.join("answer.download"), &output),
            Ok((4, 3))
        );
        assert_eq!(
            free_path(&own, "Обложка выпуск 7"),
            own.join("Обложка выпуск 7 2.png")
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
