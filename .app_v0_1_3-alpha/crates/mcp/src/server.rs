//! Инструменты MCP для автономного наполнения живой карты Polygram.

use rmcp::handler::server::ServerHandler;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::transport::stdio;
use rmcp::{ErrorData, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

use crate::bridge::BridgeClient;

/// MCP-сервер перечитывает подключение, чтобы переживать перезапуск Polygram.
#[derive(Clone)]
pub struct PolygramMcp;

impl PolygramMcp {
    pub fn new() -> Self {
        Self
    }

    fn bridge(&self) -> Result<BridgeClient, String> {
        BridgeClient::discover()
    }

    fn call(&self, method: &str, params: JsonValue) -> Result<JsonValue, String> {
        self.bridge()?.call(method, params)
    }

    fn wait_for_source(&self, source_id: &str) -> Result<JsonValue, String> {
        self.bridge()?.wait_for_source(source_id)
    }
}

impl Default for PolygramMcp {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateObjectArgs {
    /// Человекочитаемое название нового объекта.
    pub name: String,
    /// Вид объекта: department или process.
    pub kind: String,
    /// Необязательный стабильный идентификатор; приложение создаст его при пропуске.
    pub id: Option<String>,
    /// Родительский отдел, если объект должен быть вложенным.
    pub parent_id: Option<String>,
    /// Необязательное положение в клетках холста.
    pub at: Option<[i32; 2]>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AddMetricArgs {
    /// Идентификатор Процесса, которому принадлежит показатель.
    pub object_id: String,
    /// Название показателя.
    pub name: String,
    /// Контейнер: request или result.
    pub direction: String,
    /// Тип значения; по умолчанию number.
    pub kind: Option<String>,
    /// Единица измерения, например «просмотров».
    pub unit: Option<String>,
    /// Необязательный стабильный идентификатор записи.
    pub id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ConnectMetricsArgs {
    pub from_object: String,
    pub from_entry: String,
    pub to_object: String,
    pub to_entry: String,
    /// Процент передачи результата; по умолчанию 100.
    pub throughput: Option<f64>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SourceIdArgs {
    pub source_id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct RefreshSourceArgs {
    pub source_id: String,
    /// Заново получить список полей, включая появившиеся значения.
    pub discover: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AddSourceArgs {
    pub name: String,
    pub url: String,
    /// HTTP-метод: get или post; по умолчанию get.
    pub method: Option<String>,
    /// JSON-тело POST-запроса строкой.
    pub body: Option<String>,
    /// Авторизация: none, bearer или header; по умолчанию none.
    pub auth_mode: Option<String>,
    /// Название заголовка для auth_mode=header.
    pub auth_header: Option<String>,
    /// Секрет передаётся только в локальное приложение и не возвращается инструментами чтения.
    pub auth_token: Option<String>,
    /// Режим: manual или interval; по умолчанию manual.
    pub refresh_mode: Option<String>,
    pub refresh_interval_secs: Option<u64>,
    pub icon: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UpdateSourceArgs {
    pub source_id: String,
    pub name: Option<String>,
    pub url: Option<String>,
    pub method: Option<String>,
    pub body: Option<String>,
    pub auth_mode: Option<String>,
    pub auth_header: Option<String>,
    pub auth_token: Option<String>,
    pub refresh_mode: Option<String>,
    pub refresh_interval_secs: Option<u64>,
    pub icon: Option<String>,
    /// Сразу проверить изменённое подключение; по умолчанию true.
    pub refresh: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct BindMetricArgs {
    pub source_id: String,
    pub external_metric_id: String,
    pub object_id: String,
    /// Стабильный идентификатор записи, возвращённый add_metric или get_workspace.
    pub entry_id: String,
}

#[tool_router]
impl PolygramMcp {
    #[tool(
        description = "Прочитать живую карту: иерархию, показатели, значения, статусы и связи. Секреты источников не возвращаются."
    )]
    fn get_workspace(&self) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("get_workspace", json!({})))
    }

    #[tool(description = "Создать Отдел или Процесс через существующий журнал команд Polygram.")]
    fn create_object(
        &self,
        Parameters(args): Parameters<CreateObjectArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "create_object",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(description = "Добавить показатель в Запрос или Результат существующего Процесса.")]
    fn add_metric(
        &self,
        Parameters(args): Parameters<AddMetricArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("add_metric", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Связать Результат одного Процесса с Запросом другого через существующее вычислительное ядро."
    )]
    fn connect_metrics(
        &self,
        Parameters(args): Parameters<ConnectMetricsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "connect_metrics",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Перечислить источники, их внешние показатели, привязки и состояние без раскрытия секретов."
    )]
    fn list_sources(&self) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("list_sources", json!({})))
    }

    #[tool(description = "Получить один источник и актуальное состояние его фонового обновления.")]
    fn get_source(
        &self,
        Parameters(args): Parameters<SourceIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("get_source", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Добавить универсальный HTTP/JSON-источник, сразу получить его поля и дождаться результата."
    )]
    fn add_source(
        &self,
        Parameters(args): Parameters<AddSourceArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = self.call("add_source", serde_json::to_value(args).unwrap_or_default());
        source_refresh_result(self, result)
    }

    #[tool(
        description = "Исправить настройки источника и при необходимости сразу повторить подключение."
    )]
    fn update_source(
        &self,
        Parameters(args): Parameters<UpdateSourceArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let refresh = args.refresh.unwrap_or(true);
        let result = self.call(
            "update_source",
            serde_json::to_value(args).unwrap_or_default(),
        );
        if refresh {
            source_refresh_result(self, result)
        } else {
            tool_result(result)
        }
    }

    #[tool(
        description = "Обновить весь источник и дождаться новых значений или понятной ошибки подключения."
    )]
    fn refresh_source(
        &self,
        Parameters(args): Parameters<RefreshSourceArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = self.call(
            "refresh_source",
            serde_json::to_value(args).unwrap_or_default(),
        );
        source_refresh_result(self, result)
    }

    #[tool(
        description = "Привязать внешнее значение к показателю Процесса и немедленно передать последнее значение на карту."
    )]
    fn bind_source_metric(
        &self,
        Parameters(args): Parameters<BindMetricArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "bind_source_metric",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }
}

#[tool_handler]
impl ServerHandler for PolygramMcp {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::default();
        let mut implementation = Implementation::default();
        implementation.name = "polygram".to_owned();
        implementation.version = env!("CARGO_PKG_VERSION").to_owned();
        info.server_info = implementation;
        info.capabilities = ServerCapabilities::builder().enable_tools().build();
        info.instructions = Some(
            "Исполняй поручения основателя до готового результата. Сначала изучи живую карту и источники; используй существующие объекты и создавай только недостающие. Для внешнего значения добавь или исправь источник, дождись получения полей, выбери подходящее поле по path, привяжи его к показателю и проверь результат через get_workspace. Создание Отделов, Процессов, показателей, источников, привязок и связей не требует отдельного подтверждения и сохраняется сразу. Обращайся к основателю только за недоступными учётными данными, разрешением на платное действие, при критической неоднозначности или риске потери данных. Разрушительных инструментов нет."
                .to_owned(),
        );
        info
    }
}

fn source_refresh_result(
    server: &PolygramMcp,
    result: Result<JsonValue, String>,
) -> Result<CallToolResult, ErrorData> {
    let source_id = match result {
        Ok(value) => match value.get("source_id").and_then(JsonValue::as_str) {
            Some(id) => id.to_owned(),
            None => return tool_result(Ok(value)),
        },
        Err(error) => return tool_result(Err(error)),
    };
    tool_result(server.wait_for_source(&source_id))
}

fn tool_result(result: Result<JsonValue, String>) -> Result<CallToolResult, ErrorData> {
    Ok(match result {
        Ok(value) => CallToolResult::success(vec![ContentBlock::text(pretty(value))]),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(error)]),
    })
}

fn pretty(value: JsonValue) -> String {
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string())
}

/// Запускает стандартный MCP-транспорт без вывода служебных сообщений в stdout.
pub async fn run() -> anyhow::Result<()> {
    let service = PolygramMcp::new().serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}
