//! Фоновое получение актуальных моделей Gemini и сортировка свежих версий первыми.

use std::{
    cmp::Reverse,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use serde::Deserialize;

use crate::app::paths;

const CATALOG_TIMEOUT: Duration = Duration::from_secs(35);

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub struct GeminiModel {
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub methods: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CatalogFile {
    #[serde(default)]
    models: Vec<GeminiModel>,
    #[serde(default)]
    error: String,
}

/// Неблокирующий процесс получения каталога; секрет передаётся только в environment.
pub struct ModelCatalog {
    child: Option<Child>,
    loading: bool,
    attempted: bool,
    error: String,
    text_models: Vec<GeminiModel>,
    live_models: Vec<GeminiModel>,
    path: PathBuf,
    started: Option<Instant>,
}

impl Default for ModelCatalog {
    fn default() -> Self {
        Self {
            child: None,
            loading: false,
            attempted: false,
            error: String::new(),
            text_models: Vec::new(),
            live_models: Vec::new(),
            path: PathBuf::from("logs/gemini-models.json"),
            started: None,
        }
    }
}

impl ModelCatalog {
    pub fn ensure(&mut self, gemini_key: &str) {
        if !self.attempted {
            self.refresh(gemini_key);
        }
    }

    pub fn refresh(&mut self, gemini_key: &str) {
        self.stop();
        self.attempted = true;
        self.loading = true;
        self.error.clear();
        let _ = std::fs::remove_file(&self.path);
        if gemini_key.trim().is_empty() {
            self.loading = false;
            self.error = "Добавьте GEMINI_API_KEY, чтобы получить список моделей.".to_owned();
            return;
        }
        let python = paths::python();
        let script = paths::voice_script("gemini_models.py");
        if !python.exists() || !script.exists() {
            self.loading = false;
            self.error = paths::voice_missing();
            return;
        }
        let log = std::fs::create_dir_all("logs").and_then(|_| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("logs/gemini-models.log")
        });
        let log = match log {
            Ok(log) => log,
            Err(error) => {
                self.loading = false;
                self.error = error.to_string();
                return;
            }
        };
        let stderr = match log.try_clone() {
            Ok(stderr) => stderr,
            Err(error) => {
                self.loading = false;
                self.error = error.to_string();
                return;
            }
        };
        let mut command = Command::new(python);
        command
            .arg(script)
            .arg("--output")
            .arg(&self.path)
            .env("PYTHONIOENCODING", "utf-8")
            .env("GEMINI_API_KEY", gemini_key)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(stderr));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        match command.spawn() {
            Ok(child) => {
                self.child = Some(child);
                self.started = Some(Instant::now());
            }
            Err(error) => {
                self.loading = false;
                self.error = format!("Не удалось запустить получение моделей: {error}");
            }
        }
    }

    pub fn tick(&mut self) {
        if !self.loading {
            return;
        }
        if self.path.exists() {
            match std::fs::read_to_string(&self.path)
                .map_err(|error| error.to_string())
                .and_then(|text| {
                    serde_json::from_str::<CatalogFile>(&text).map_err(|error| error.to_string())
                }) {
                Ok(catalog) if catalog.error.is_empty() => {
                    self.text_models = filtered_sorted(catalog.models.clone(), "generateContent");
                    self.live_models = filtered_sorted(catalog.models, "bidiGenerateContent");
                    self.error.clear();
                }
                Ok(catalog) => {
                    self.error = catalog.error;
                    self.text_models.clear();
                    self.live_models.clear();
                }
                Err(error) => self.error = format!("Не удалось прочитать список моделей: {error}"),
            }
            self.stop();
            return;
        }
        let exited = self
            .child
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten());
        if let Some(status) = exited {
            self.child = None;
            self.loading = false;
            self.error = format!("Каталог моделей завершился без результата: {status}");
            return;
        }
        if self
            .started
            .is_some_and(|started| started.elapsed() >= CATALOG_TIMEOUT)
        {
            self.stop();
            self.error = "Время получения списка моделей истекло.".to_owned();
        }
    }

    pub fn reset(&mut self) {
        self.stop();
        self.attempted = false;
        self.error.clear();
        self.text_models.clear();
        self.live_models.clear();
    }

    pub fn stop(&mut self) {
        self.loading = false;
        self.started = None;
        if let Some(mut child) = self.child.take() {
            terminate(&mut child);
        }
    }

    pub fn text_models(&self) -> &[GeminiModel] {
        &self.text_models
    }

    pub fn live_models(&self) -> &[GeminiModel] {
        &self.live_models
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    #[cfg(test)]
    pub fn checked_for_tests(&mut self) {
        self.attempted = true;
    }

    #[cfg(test)]
    pub fn set_path_for_tests(&mut self, path: PathBuf) {
        self.path = path;
    }
}

fn filtered_sorted(models: Vec<GeminiModel>, method: &str) -> Vec<GeminiModel> {
    let mut models: Vec<GeminiModel> = models
        .into_iter()
        .filter(|model| model.methods.iter().any(|candidate| candidate == method))
        .collect();
    models.sort_by_key(|model| Reverse(version_key(&model.id)));
    models
}

fn version_key(id: &str) -> (u64, u64, u64, String) {
    let mut numbers = id
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok());
    (
        numbers.next().unwrap_or(0),
        numbers.next().unwrap_or(0),
        numbers.next().unwrap_or(0),
        id.to_owned(),
    )
}

fn terminate(child: &mut Child) {
    if child.try_wait().ok().flatten().is_some() {
        return;
    }
    let pid = child.id().to_string();
    let result = paths::hidden_command("taskkill")
        .args(["/PID", &pid, "/T", "/F"])
        .status();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, methods: &[&str]) -> GeminiModel {
        GeminiModel {
            id: id.to_owned(),
            display_name: id.to_owned(),
            methods: methods.iter().map(|method| (*method).to_owned()).collect(),
        }
    }

    #[test]
    fn fresh_models_are_first_and_methods_are_separated() {
        let models = vec![
            model("gemini-2.5-flash", &["generateContent"]),
            model(
                "gemini-3.5-flash-lite",
                &["generateContent", "bidiGenerateContent"],
            ),
            model("gemini-3.1-flash", &["generateContent"]),
            model("gemini-4-live", &["bidiGenerateContent"]),
            model("gemini-embedding-001", &["embedContent"]),
        ];
        let text = filtered_sorted(models.clone(), "generateContent");
        let text: Vec<&str> = text.iter().map(|model| model.id.as_str()).collect();
        let live = filtered_sorted(models, "bidiGenerateContent");
        let live: Vec<&str> = live.iter().map(|model| model.id.as_str()).collect();
        assert_eq!(
            text,
            [
                "gemini-3.5-flash-lite",
                "gemini-3.1-flash",
                "gemini-2.5-flash"
            ]
        );
        assert_eq!(live, ["gemini-4-live", "gemini-3.5-flash-lite"]);
    }

    #[test]
    fn valid_catalog_is_read_from_isolated_json() {
        let directory =
            std::env::temp_dir().join(format!("polygram_models_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create model test directory");
        let path = directory.join("catalog.json");
        std::fs::write(
            &path,
            r#"{"models":[{"id":"gemini-3.5-flash-lite","display_name":"Gemini 3.5 Flash-Lite","methods":["generateContent"]}],"error":""}"#,
        )
        .expect("write model catalog");
        let mut catalog = ModelCatalog::default();
        catalog.set_path_for_tests(path);
        catalog.loading = true;
        catalog.tick();
        assert_eq!(catalog.text_models()[0].id, "gemini-3.5-flash-lite");
        assert!(!catalog.is_loading());
        std::fs::remove_dir_all(directory).expect("remove model test directory");
    }
}
