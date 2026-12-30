//! Локальный защищённый канал MCP с исполнением команд только в UI-потоке.

pub(crate) mod agent;
mod arrange;
mod brief;
pub(crate) mod commands;
mod descriptions;
mod metrics;
mod notes;
mod objects;
pub(crate) mod relay_bridge;
mod room;
mod server;
mod state;

pub(crate) use notes::tidy as tidy_note;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

use serde_json::Value as JsonValue;

use super::PolygramApp;

/// Запрос от MCP-процесса и канал одного ответа.
pub struct ControlRequest {
    pub method: String,
    pub params: JsonValue,
    pub response: Sender<Result<JsonValue, String>>,
}

/// Активный локальный приёмник команд и файл подключения текущего экземпляра.
pub struct McpState {
    receiver: Receiver<ControlRequest>,
    connection_path: PathBuf,
    token: String,
}

impl McpState {
    fn start(ctx: &egui::Context) -> Result<Self, String> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let (port, token) = server::spawn(sender, ctx.clone())?;
        let connection_path = std::env::var_os("POLYGRAM_MCP_CONNECTION")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("logs/mcp-connection.json"));
        if let Some(parent) = connection_path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let connection = serde_json::json!({
            "schema_version": 1,
            "host": "127.0.0.1",
            "port": port,
            "token": token,
        });
        std::fs::write(
            &connection_path,
            serde_json::to_vec_pretty(&connection).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        Ok(Self {
            receiver,
            connection_path,
            token,
        })
    }
}

impl Drop for McpState {
    fn drop(&mut self) {
        let Ok(text) = std::fs::read_to_string(&self.connection_path) else {
            return;
        };
        let Ok(value) = serde_json::from_str::<JsonValue>(&text) else {
            return;
        };
        if value.get("token").and_then(JsonValue::as_str) == Some(self.token.as_str()) {
            let _ = std::fs::remove_file(&self.connection_path);
        }
    }
}

impl PolygramApp {
    /// Включает управление живым приложением через локальный MCP-прокси.
    pub fn enable_mcp(&mut self, ctx: &egui::Context) -> Result<(), String> {
        if self.mcp.is_none() {
            self.mcp = Some(McpState::start(ctx)?);
            self.agent_access = agent::AgentAccess::load(ctx);
            self.claude.load_link(ctx);
            self.start_in_background();
        }
        Ok(())
    }

    /// Исполняет накопленные запросы до чтения опубликованного состояния кадра.
    pub(crate) fn tick_mcp(&mut self) {
        let Some(state) = self.mcp.take() else {
            return;
        };
        while let Ok(request) = state.receiver.try_recv() {
            self.updates.note_activity();
            let result = commands::execute(self, &request.method, request.params);
            let _ = request.response.send(result);
        }
        self.mcp = Some(state);
    }
}
