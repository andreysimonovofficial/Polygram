//! Отдельная программа, которая обращается к сервису изображений. Ключ она получает только в окружении.

use std::{
    path::{Path, PathBuf},
    process::{Child, Stdio},
};

use serde::Deserialize;
use serde_json::json;

use crate::app::{
    paths,
    voice::{MediaConfig, ModelProvider},
};

pub(super) struct Worker {
    child: Child,
    folder: PathBuf,
}

#[derive(Deserialize)]
struct Answer {
    success: bool,
    #[serde(default)]
    error: String,
}

pub(super) fn spawn(
    config: &MediaConfig,
    id: &str,
    prompt: &str,
    input: Option<&Path>,
    output: &Path,
) -> Result<Worker, String> {
    let (python, script) = (paths::python(), paths::voice_script("image_worker.py"));
    if !python.exists() || !script.exists() {
        return Err(paths::voice_missing());
    }
    let folder = std::env::temp_dir().join("polygram-images").join(id);
    std::fs::create_dir_all(&folder).map_err(|error| format!("Изображение не начато: {error}"))?;
    let request = json!({
        "provider": match config.provider { ModelProvider::Gemini => "gemini", ModelProvider::LiteLlm => "litellm" },
        "model": config.model,
        "base_url": config.base_url,
        "prompt": prompt,
        "input_path": input.map(|path| path.to_string_lossy()),
        "output_path": output.to_string_lossy(),
    });
    std::fs::write(folder.join("request.json"), request.to_string())
        .map_err(|error| format!("Изображение не начато: {error}"))?;
    let key = |provider| {
        if config.provider == provider {
            config.api_key.as_str()
        } else {
            ""
        }
    };
    let child = paths::hidden_command(&python.to_string_lossy())
        .arg(script)
        .arg("--request")
        .arg(folder.join("request.json"))
        .arg("--result")
        .arg(folder.join("result.json"))
        .env("PYTHONIOENCODING", "utf-8")
        .env("GEMINI_API_KEY", key(ModelProvider::Gemini))
        .env("LITELLM_API_KEY", key(ModelProvider::LiteLlm))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Изображение не начато: {error}"))?;
    Ok(Worker { child, folder })
}

impl Worker {
    /// `None` — ещё работает.
    pub(super) fn outcome(&mut self) -> Option<Result<(), String>> {
        let status = match self.child.try_wait() {
            Ok(status) => status?,
            Err(error) => return Some(Err(error.to_string())),
        };
        let answer = std::fs::read(self.folder.join("result.json"))
            .ok()
            .and_then(|text| serde_json::from_slice::<Answer>(&text).ok());
        Some(match answer {
            Some(answer) if answer.success => Ok(()),
            Some(answer) => Err(answer.error),
            None => Err(format!("Создание изображения прервалось: {status}")),
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // На Windows у Python из venv есть дочерний процесс: останавливается всё дерево.
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = paths::hidden_command("taskkill")
                .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = self.child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}
