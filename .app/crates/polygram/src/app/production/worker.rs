//! Изолированный процесс генерации: request/result JSON, секрет только в environment.

use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

use serde::Deserialize;
use serde_json::json;

use crate::app::voice::{MediaConfig, ModelProvider};

pub const MINE_PROMPT: &str = "A polished gemstone with clearly visible facets on a plain dark gray background, soft studio lighting, centered product photograph, no text.";

pub struct SpawnedWorker {
    pub child: Child,
    pub request_path: PathBuf,
    pub result_path: PathBuf,
}

#[derive(Debug, Deserialize)]
pub struct WorkerResult {
    #[serde(default)]
    pub success: bool,
    #[serde(default)]
    pub error: String,
}

pub fn spawn(
    config: &MediaConfig,
    run_id: &str,
    process_id: &str,
    operation: &str,
    prompt: &str,
    input_path: Option<&Path>,
    output_path: &Path,
) -> Result<SpawnedWorker, String> {
    let python = PathBuf::from("voice/.venv/Scripts/python.exe");
    let script = PathBuf::from("voice/crystal_worker.py");
    if !python.exists() || !script.exists() {
        return Err(
            "Сначала выполните voice\\setup.ps1 с установленным Python-процессом Polygram."
                .to_owned(),
        );
    }
    let directory = PathBuf::from("logs/poly-media").join(format!("{process_id}-{run_id}"));
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("Не удалось создать каталог выполнения: {error}"))?;
    let request_path = directory.join("request.json");
    let result_path = directory.join("result.json");
    let log_path = directory.join("worker.log");
    let _ = std::fs::remove_file(&result_path);
    let request = json!({
        "schema_version": 1,
        "run_id": run_id,
        "operation": operation,
        "provider": match config.provider { ModelProvider::Gemini => "gemini", ModelProvider::LiteLlm => "litellm" },
        "model": config.model,
        "base_url": config.base_url,
        "prompt": prompt,
        "input_path": input_path.map(|path| path.to_string_lossy()),
        "output_path": output_path.to_string_lossy(),
    });
    std::fs::write(
        &request_path,
        serde_json::to_vec_pretty(&request).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("Не удалось записать задание генерации: {error}"))?;
    let log = std::fs::File::create(&log_path)
        .map_err(|error| format!("Не удалось создать журнал генерации: {error}"))?;
    let stderr = log.try_clone().map_err(|error| error.to_string())?;
    let mut command = Command::new(python);
    command
        .arg(script)
        .arg("--request")
        .arg(&request_path)
        .arg("--result")
        .arg(&result_path)
        .env("PYTHONIOENCODING", "utf-8")
        .env(
            "GEMINI_API_KEY",
            if config.provider == ModelProvider::Gemini {
                &config.api_key
            } else {
                ""
            },
        )
        .env(
            "LITELLM_API_KEY",
            if config.provider == ModelProvider::LiteLlm {
                &config.api_key
            } else {
                ""
            },
        )
        .env("LITELLM_BASE_URL", &config.base_url)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let child = command
        .spawn()
        .map_err(|error| format!("Не удалось запустить генерацию: {error}"))?;
    Ok(SpawnedWorker {
        child,
        request_path,
        result_path,
    })
}

pub fn read_result(path: &Path) -> Result<Option<WorkerResult>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("Не удалось прочитать результат генерации: {error}"))?;
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|error| format!("Некорректный результат генерации: {error}"))
}

pub fn terminate(child: &mut Child) {
    if child.try_wait().ok().flatten().is_some() {
        return;
    }
    let pid = child.id().to_string();
    #[cfg(windows)]
    let _ = Command::new("taskkill")
        .args(["/PID", &pid, "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    #[cfg(not(windows))]
    let _ = child.kill();
    let _ = child.wait();
}
