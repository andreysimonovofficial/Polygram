//! Подключение агента к этому Polygram: на этом компьютере и через интернет.
//!
//! Решение описано в `docs/DECISIONS/ADR-012-personal-agent-access.md`.

use std::path::{Path, PathBuf};

use egui::Ui;
use polygram_canvas::Theme;
use serde_json::{json, Value as JsonValue};

use super::relay_bridge::{Link, Purpose, RelayBridge};
use crate::app::{design, voice::key_store};

const ADDRESS: &str = "https://agent.polygram.id/mcp";
/// Есть файл — доступ через интернет включён. Сам ключ лежит в хранилище Windows.
const ENABLED: &str = "agent-access.on";

fn title(link: Link) -> &'static str {
    match link {
        Link::Off => "Выключено.",
        Link::Connecting => "Подключаемся…",
        Link::Connected => "На связи. Агент может управлять этой картой.",
        Link::Offline => "Соединение прервано. Подключимся сами, когда оно появится.",
        Link::Replaced => "С этим ключом работает другой Polygram. Смените ключ здесь.",
    }
}

/// Состояние раздела «Агент» и моста, который держит связь через интернет.
#[derive(Default)]
pub struct AgentAccess {
    enabled: bool,
    key: String,
    bridge: RelayBridge,
    notice: String,
}

impl AgentAccess {
    /// Восстанавливает включённый доступ при запуске приложения.
    pub fn load(ctx: &egui::Context) -> Self {
        let mut access = Self::default();
        if Path::new(ENABLED).is_file() {
            access.turn_on(ctx);
        }
        access
    }

    /// Поднимает мост снова, если он завершился.
    pub fn tick(&mut self, ctx: &egui::Context) {
        if self.enabled {
            if let Err(error) = self.bridge.tick(ctx, Purpose::Map, &self.key) {
                self.notice = error;
            }
        }
    }

    fn turn_on(&mut self, ctx: &egui::Context) {
        let saved = key_store::load_agent_key().filter(|key| !key.is_empty());
        let key = match saved.map_or_else(new_key, Ok) {
            Ok(key) => key,
            Err(error) => {
                self.notice = error;
                return;
            }
        };
        self.use_key(ctx, key);
    }

    fn use_key(&mut self, ctx: &egui::Context, key: String) {
        let stored = key_store::save_agent_key(&key)
            .and_then(|()| std::fs::write(ENABLED, "").map_err(|error| error.to_string()));
        if let Err(error) = stored {
            self.notice = error;
            return;
        }
        self.key = key;
        self.enabled = true;
        if let Err(error) = self.bridge.start(ctx, Purpose::Map, &self.key) {
            self.notice = error;
        }
    }

    fn turn_off(&mut self) {
        self.bridge.stop();
        self.enabled = false;
        self.notice = match std::fs::remove_file(ENABLED) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => error.to_string(),
            _ => String::new(),
        };
    }
}

/// Внешние агенты в разделе настроек «Агенты».
pub fn render(ui: &mut Ui, access: &mut AgentAccess, theme: &Theme) {
    design::section_title(ui, theme, "Доступ к карте для других агентов");
    design::muted(
        ui,
        theme,
        "Любой агент с поддержкой MCP сможет читать и менять эту карту.",
    );
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if crate::app::controls::plain(ui, "Подключить Claude").clicked() {
            access.notice = match connect_claude(&claude_directories(), &bridge_path()) {
                Ok(()) => "Claude на этом компьютере подключён. Закройте Claude полностью и откройте снова.".to_owned(),
                Err(error) => error,
            };
        }
        if crate::app::controls::plain(ui, "Скопировать настройки для другого агента").clicked() {
            ui.ctx().copy_text(settings_text(&bridge_path()));
            access.notice = "Настройки скопированы. Вставьте их в раздел MCP своего агента.".to_owned();
        }
    });
    if !access.notice.is_empty() {
        ui.add_space(8.0);
        design::muted(ui, theme, &access.notice);
    }
    ui.add_space(8.0);
    let mut enabled = access.enabled;
    if crate::app::controls::checkbox(
        ui,
        &mut enabled,
        "Доступ через интернет, например с телефона",
    )
    .changed()
    {
        if enabled {
            access.turn_on(&ui.ctx().clone());
        } else {
            access.turn_off();
        }
    }
    if access.enabled {
        design::muted(ui, theme, title(access.bridge.link()));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if crate::app::controls::plain(ui, "Скопировать адрес").clicked() {
                ui.ctx().copy_text(ADDRESS.to_owned());
                access.notice = "Адрес скопирован.".to_owned();
            }
            if crate::app::controls::plain(ui, "Скопировать ключ").clicked() {
                ui.ctx().copy_text(format!("Bearer {}", access.key));
                access.notice =
                    "Ключ скопирован для заголовка Authorization. Не показывайте его никому."
                        .to_owned();
            }
            if crate::app::controls::plain(ui, "Сменить ключ").clicked() {
                match new_key() {
                    Ok(key) => {
                        access.use_key(&ui.ctx().clone(), key);
                        access.notice = "Ключ новый, прежний больше не работает.".to_owned();
                    }
                    Err(error) => access.notice = error,
                }
            }
        });
        design::muted(
            ui,
            theme,
            "Кто знает ключ, может менять карту. Удаление всегда ждёт подтверждения в Polygram.",
        );
    }
    ui.add_space(12.0);
}

fn new_key() -> Result<String, String> {
    use ring::rand::SecureRandom;
    let mut bytes = [0_u8; 32];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Windows не выдала случайное число для ключа".to_owned())?;
    Ok(bytes
        .iter()
        .fold("pg_".to_owned(), |key, byte| format!("{key}{byte:02x}")))
}

/// Мост лежит рядом с программой и в установке, и в сборке.
pub(in crate::app) fn bridge_path() -> PathBuf {
    let name = format!("polygram-mcp{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|path| Some(path.parent()?.join(&name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

fn server_entry(bridge: &Path) -> JsonValue {
    json!({ "command": bridge.to_string_lossy(), "args": [] })
}

/// Файл подключения именно этого окна Polygram.
pub(super) fn connection_path() -> PathBuf {
    let connection = std::env::var_os("POLYGRAM_MCP_CONNECTION")
        .map_or_else(|| PathBuf::from("logs/mcp-connection.json"), PathBuf::from);
    std::path::absolute(&connection).unwrap_or(connection)
}

/// Мост именно к этому окну Polygram: программа может работать из любой папки.
/// Узел и номер передачи держат агента в его комнате, сессия — адрес для ответов.
pub(crate) fn local_server(node: &str, hop: u8, session: &str) -> JsonValue {
    let mut server = server_entry(&bridge_path());
    server["env"] = json!({
        "POLYGRAM_MCP_CONNECTION": connection_path().to_string_lossy(),
        "POLYGRAM_AGENT_NODE": node,
        "POLYGRAM_AGENT_HOP": hop.to_string(),
        "POLYGRAM_AGENT_SESSION": session,
    });
    server
}

fn settings_text(bridge: &Path) -> String {
    let settings = json!({ "mcpServers": { "polygram": server_entry(bridge) } });
    serde_json::to_string_pretty(&settings).unwrap_or_default()
}

/// Папки настроек Claude Desktop: обычная установка и версии из Microsoft Store.
fn claude_directories() -> Vec<PathBuf> {
    let variable = |name| std::env::var_os(name).map(PathBuf::from);
    let mut found: Vec<PathBuf> = variable("APPDATA")
        .map(|root| root.join("Claude"))
        .into_iter()
        .collect();
    if let Some(local) = variable("LOCALAPPDATA") {
        let children = |path: PathBuf, prefix: &'static str| {
            std::fs::read_dir(path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .filter(move |path| {
                    path.file_name().is_some_and(|name| {
                        name.to_string_lossy().to_lowercase().starts_with(prefix)
                    })
                })
        };
        found.extend(children(local.join("Claude-Data"), "claude_"));
        found.extend(
            children(local.join("Packages"), "claude_")
                .map(|path| path.join("LocalCache/Roaming/Claude")),
        );
    }
    found.retain(|path| path.is_dir());
    found
}

/// Добавляет Polygram в настройки Claude, не меняя остального. Прежний файл сохраняется рядом.
fn connect_claude(directories: &[PathBuf], bridge: &Path) -> Result<(), String> {
    if !bridge.is_file() {
        return Err(format!("Не найден мост агента: {}", bridge.display()));
    }
    if directories.is_empty() {
        return Err("Claude на этом компьютере не найден. Скопируйте настройки и вставьте их в своего агента.".to_owned());
    }
    // Сначала проверяем все файлы: при ошибке ни один не меняется.
    let mut changes = Vec::new();
    for directory in directories {
        let path = directory.join("claude_desktop_config.json");
        let old = match std::fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("Настройки Claude не прочитаны: {error}")),
        };
        let text = old
            .as_deref()
            .unwrap_or("")
            .trim_start_matches('\u{feff}')
            .trim();
        let mut settings: JsonValue = if text.is_empty() {
            json!({})
        } else {
            serde_json::from_str(text).map_err(|_| {
                format!(
                    "Настройки Claude повреждены, файл не изменён: {}",
                    path.display()
                )
            })?
        };
        let servers = settings
            .as_object_mut()
            .map(|settings| settings.entry("mcpServers").or_insert_with(|| json!({})))
            .and_then(JsonValue::as_object_mut)
            .ok_or_else(|| {
                format!(
                    "Непонятный вид настроек Claude, файл не изменён: {}",
                    path.display()
                )
            })?;
        let entry = server_entry(bridge);
        if servers.get("polygram") == Some(&entry) {
            continue;
        }
        servers.insert("polygram".to_owned(), entry);
        let text = serde_json::to_string_pretty(&settings).map_err(|error| error.to_string())?;
        changes.push((path, old, text));
    }
    for (path, old, text) in changes {
        let write = || -> std::io::Result<()> {
            if let Some(old) = old {
                std::fs::write(path.with_extension("json.polygram-backup"), old)?;
            }
            let next = path.with_extension("json.polygram-new");
            std::fs::write(&next, text)?;
            std::fs::rename(next, &path)
        };
        write().map_err(|error| format!("Настройки Claude не записаны: {error}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory() -> PathBuf {
        let path = std::env::temp_dir().join(crate::app::id::unique_id("polygram_agent_test"));
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("bridge.exe"), "").unwrap();
        path
    }

    #[test]
    fn claude_keeps_other_servers_and_settings() {
        let root = directory();
        let config = root.join("claude_desktop_config.json");
        let old = r#"{"preferences":{"a":1},"mcpServers":{"other":{"command":"x"},"polygram":{"command":"old"}}}"#;
        std::fs::write(&config, old).unwrap();
        let bridge = root.join("bridge.exe");
        connect_claude(&[root.clone()], &bridge).unwrap();
        let new: JsonValue =
            serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
        assert_eq!(new["preferences"]["a"], 1);
        assert_eq!(new["mcpServers"]["other"]["command"], "x");
        assert_eq!(new["mcpServers"]["polygram"], server_entry(&bridge));
        let backup = root.join("claude_desktop_config.json.polygram-backup");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), old);
        // Повторное нажатие не затирает копию исходных настроек.
        connect_claude(&[root.clone()], &bridge).unwrap();
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), old);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn damaged_claude_settings_are_never_overwritten() {
        let (good, bad) = (directory(), directory());
        let config = bad.join("claude_desktop_config.json");
        std::fs::write(&config, "{ broken").unwrap();
        assert!(connect_claude(&[good.clone(), bad.clone()], &good.join("bridge.exe")).is_err());
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "{ broken");
        assert!(!good.join("claude_desktop_config.json").exists());
        std::fs::remove_dir_all(good).unwrap();
        std::fs::remove_dir_all(bad).unwrap();
    }

    #[test]
    fn copied_settings_are_valid_and_contain_no_key() {
        let text = settings_text(Path::new(r"C:\Polygram\polygram-mcp.exe"));
        let value: JsonValue = serde_json::from_str(&text).unwrap();
        assert_eq!(
            value["mcpServers"]["polygram"]["command"],
            r"C:\Polygram\polygram-mcp.exe"
        );
        assert!(!text.contains("pg_"));
    }

    #[test]
    fn keys_are_long_and_different() {
        let (first, second) = (new_key().unwrap(), new_key().unwrap());
        assert_eq!(first.len(), 67);
        assert_ne!(first, second);
    }
}
