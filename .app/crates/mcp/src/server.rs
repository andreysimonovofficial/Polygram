//! Инструменты MCP для автономного наполнения живой карты Polygram.

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::handler::server::ServerHandler;
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::transport::stdio;
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServiceExt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

use crate::bridge::BridgeClient;

/// MCP-сервер перечитывает подключение, чтобы переживать перезапуск Polygram.
#[derive(Clone)]
pub struct PolygramMcp;

/// Программой, моделями и чужими записями распоряжается Поли. Агент узла этих инструментов не видит:
/// увидев, он обещает человеку то, что ему не разрешено, и отвечает не по своей роли.
const ONLY_POLY: [&str; 6] = ["show_place", "change_setting", "configure_model", "delete_note", "delete_task", "list_devices"];

impl PolygramMcp {
    pub fn new() -> Self {
        Self
    }

    fn tools(node: Option<&str>) -> ToolRouter<Self> {
        let mut tools = Self::tool_router();
        if node.is_some_and(|node| node != "agent-poly") {
            ONLY_POLY.iter().for_each(|name| tools.remove_route(name));
        }
        tools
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
    /// Подходящее имя иконки Lucide по названию, запросу пользователя и родительскому контексту.
    pub icon: String,
    /// Краткое описание объекта на основе его назначения в запросе пользователя.
    pub description: String,
    /// Исполнитель: me — пользователь (по умолчанию), agent, human — другой человек
    /// или department — отдел parent_id сам выполняет этот Процесс. Передавать, только если пользователь явно назвал исполнителя.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct AddMetricArgs {
    /// Идентификатор Процесса, которому принадлежит показатель.
    pub object_id: String,
    /// Название показателя.
    pub name: String,
    /// Контейнер: request или result.
    pub direction: String,
    /// number, percentage, text, binary, date, deadline, duration или repeat; по умолчанию number.
    /// repeat — регулярный запуск, только в Запросе; само правило задаёт update_metric в required.
    pub kind: Option<String>,
    /// Единица измерения, например «просмотров».
    pub unit: Option<String>,
    /// Необязательный стабильный идентификатор записи.
    pub id: Option<String>,
    /// Краткое описание смысла показателя в Запросе или Результате.
    pub description: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ResultValueArgs {
    /// ID показателя Результата.
    pub entry_id: String,
    /// Сколько сделано этим ответом. Число прибавляется к факту, «-1» вычитает, «=5» заменяет факт.
    /// Процент, текст, дата и «да/нет» заменяют прежнее значение.
    pub value: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct MarkResultArgs {
    /// Процесс, чей ответ стал результатом.
    pub object_id: String,
    /// Кто отмечает: сам Процесс, Отдел над ним или agent-poly; без него — пользователь.
    pub source_id: Option<String>,
    /// Значения показателей Результата. У Процесса без показателей результата не бывает.
    pub values: Option<Vec<ResultValueArgs>>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SendMessageArgs {
    /// Получатель из списка recipients инструмента get_workspace.
    pub target_id: String,
    pub text: String,
    /// Задача из заметки, которую этот получатель будет выполнять.
    pub todo_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct FixTaskArgs {
    /// Краткое название задачи.
    pub title: String,
    /// Точная формулировка пользователя; необязательные поля цели, результата и ограничений сохраняются только если переданы.
    pub text: Option<String>,
    pub append: Option<bool>,
    /// Отдел или Процесс, чей это To-Do; без него задача попадает в To-Do пользователя.
    pub object_id: Option<String>,
    /// true — задача выполнена, false — снова открыта.
    pub done: Option<bool>,
    /// Срок: «2026-12-28», «2026-12-28T15:00» или словами «завтра в 9». Пустая строка убирает срок.
    pub due: Option<String>,
    /// open — открыта, waiting — дальше может только человек, frozen — заморожена.
    pub state: Option<String>,
    pub goal: Option<String>,
    pub result: Option<String>,
    pub constraints: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct WorkspaceArgs {
    /// Отдел или Процесс; user-me — дела пользователя, agent-poly — дела Поли.
    pub object_id: Option<String>,
    /// Слова из названия, описания или показателя, либо номер.
    pub query: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct FindNotesArgs {
    pub query: Option<String>,
    /// Отдел или Процесс; user-me — заметки пользователя.
    pub object_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ReadNoteArgs {
    pub note_id: Option<String>,
    /// Название, если note_id неизвестен.
    pub title: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct WriteNoteArgs {
    /// Пусто — новая заметка с названием title.
    pub note_id: Option<String>,
    pub title: Option<String>,
    /// Полный текст заметки или дополнение при append=true.
    pub text: String,
    /// Чья новая заметка: Отдел или Процесс; пусто — пользователя, у агента — его узла.
    pub object_id: Option<String>,
    pub append: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ConnectMetricsArgs {
    pub from_object: String,
    pub from_entry: String,
    pub to_object: String,
    pub to_entry: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ControlExecutionArgs {
    pub object_id: String,
    /// start — начать сейчас, pause — не начинать самому, resume — продолжить.
    pub action: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GetExecutionStatusArgs {
    /// ID Отдела или Процесса; пусто — все Процессы.
    pub object_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateImageArgs {
    /// Что должно быть на изображении или что в нём изменить.
    pub prompt: String,
    /// Готовое изображение из твоей папки, если его нужно изменить.
    pub input_path: Option<String>,
    /// Короткое имя файла.
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ShowPlaceArgs {
    /// start, create_process, backups, autopilot, access, key, devices или имя настройки из change_setting.
    pub place: String,
    /// Отдел, Процесс или agent-poly: для autopilot, access и настроек узла.
    pub object_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ChangeSettingArgs {
    /// map_background (lighter, darker, #1a1a1a или default), old_lines (on/off), call_key (ctrl, alt, shift, win, off), node_voice (имя голоса), accepts_calls (on/off), user_name, autostart, auto_update, internet_backups (on/off), model (gemini:название или litellm:название), voice_mode (gemini/local), executor (me, human, agent, claude), workplace (here/server).
    pub setting: String,
    pub value: String,
    /// Узел с карты; для model ещё departments, processes, text, image, video, voice.
    pub object_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ConfigureModelArgs {
    /// text, image, video или voice.
    pub capability: String,
    /// gemini или litellm.
    pub provider: String,
    pub model: String,
    pub base_url: Option<String>,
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
    /// Авторизация: none, bearer, header или query; по умолчанию none.
    pub auth_mode: Option<String>,
    /// Название заголовка для auth_mode=header.
    pub auth_header: Option<String>,
    /// Название параметра адреса для auth_mode=query.
    pub auth_query: Option<String>,
    /// Ссылка secret_ref из request_secret. Сам ключ сюда не передаётся.
    pub auth_secret_ref: Option<String>,
    /// Режим: manual или interval; по умолчанию manual.
    pub refresh_mode: Option<String>,
    pub refresh_interval_secs: Option<u64>,
    pub icon: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct RequestSecretArgs {
    /// Что ввести, например «Ключ YouTube Data API».
    pub title: String,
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
    pub auth_query: Option<String>,
    /// Ссылка secret_ref из request_secret. Сам ключ сюда не передаётся.
    pub auth_secret_ref: Option<String>,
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

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct FocusObjectArgs {
    pub object_id: String,
    /// Контейнер Процесса: request или result; без него выделяется весь объект.
    pub direction: Option<String>,
    /// Стабильный ID Показателя; требует direction.
    pub entry_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct RenameObjectArgs {
    pub object_id: String,
    pub name: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct MoveObjectArgs {
    pub object_id: String,
    /// Отдел назначения или null для корневого уровня.
    pub parent_id: Option<String>,
    pub at: Option<[i32; 2]>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SetIconArgs {
    pub object_id: String,
    /// Имя иконки или пустая строка для сброса.
    pub icon: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SetDescriptionArgs {
    pub object_id: String,
    /// Для Показателя обязателен стабильный ID записи; для Отдела/Процесса отсутствует.
    pub entry_id: Option<String>,
    /// Обязателен вместе с entry_id: request или result.
    pub direction: Option<String>,
    /// Пустая строка очищает описание.
    pub description: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeleteTaskArgs {
    /// ID задачи из get_workspace.
    pub todo_id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct DeleteObjectsArgs {
    pub object_ids: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ObjectEntryArgs {
    pub object_id: String,
    pub entry_id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UpdateMetricArgs {
    pub object_id: String,
    pub entry_id: String,
    pub name: Option<String>,
    pub unit: Option<String>,
    pub value: Option<JsonValue>,
    /// Дата — RFC3339; повтор — словами: «каждый день в 09:00», «пн, ср в 10:30», «каждые 3 ч».
    pub required: Option<JsonValue>,
    pub fact: Option<JsonValue>,
    pub max: Option<JsonValue>,
    /// Результат по формуле из показателей этого же Процесса: «Комментарии / Просмотры * 100». Пустая строка убирает формулу.
    pub formula: Option<String>,
    /// Какие значения очистить: value, required, fact или max. Непереданные поля не меняются.
    pub clear: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ActionIdArgs {
    pub action_id: String,
}

#[tool_router]
impl PolygramMcp {
    #[tool(
        description = "Прочитать живую карту. Без параметров — обзор: иерархия, статусы, открытые задачи; большая карта показана кратко. С object_id — узел подробно вместе со всем внутри: показатели, значения, связи, работа. С query — поиск по номеру, названию, описанию и показателям. Подробности читай только у нужных узлов. Пустые поля не приводятся, секретов подключений API здесь нет."
    )]
    fn get_workspace(&self, Parameters(args): Parameters<WorkspaceArgs>) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("get_workspace", json!({ "brief": true, "object_id": args.object_id, "query": args.query })))
    }

    #[tool(
        description = "Зафиксировать задачу в To-Do: по умолчанию пользователя «Я», с object_id — Отдела или Процесса, agent-poly — Поли. done=true отмечает её выполненной."
    )]
    fn fix_task(
        &self,
        Parameters(args): Parameters<FixTaskArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("fix_task", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Поставить задачу или передать сообщение другому узлу от своего имени: Отдел — своим детям, Процесс — потребителю своего Результата или своему Отделу. Получатель сразу начинает работу. Только для агентов внутри Polygram."
    )]
    fn send_message(
        &self,
        Parameters(args): Parameters<SendMessageArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        if std::env::var_os("POLYGRAM_AGENT_NODE").is_none() {
            return tool_result(Err("Сообщения узлам отправляют агенты внутри Polygram.".to_owned()));
        }
        tool_result(self.call("send_message", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Найти заметки по названию и тексту. Без query — недавно изменённые, с object_id — только этого узла. Возвращает note_id, название, папку и отрывок."
    )]
    fn find_notes(&self, Parameters(args): Parameters<FindNotesArgs>) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("find_notes", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(description = "Прочитать заметку целиком и узнать, какие заметки на неё ссылаются.")]
    fn read_note(&self, Parameters(args): Parameters<ReadNoteArgs>) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("read_note", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Создать заметку или изменить её по note_id. Текст в Markdown: сразу суть, без повтора названия, абзацы и разделы (## Раздел) через одну пустую строку, списки через «- » без пустых строк между пунктами. Ссылка на другую заметку — [[Название]]. append=true дописывает в конец."
    )]
    fn write_note(&self, Parameters(args): Parameters<WriteNoteArgs>) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("write_note", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Отметить последний ответ Процесса результатом и записать значения его показателей. В ответе должна быть ссылка или готовый файл, либо показатель присылает сервис: без доказательства результат не засчитывается. Без автопилота результат ждёт, пока человек его примет. Отмечает сам Процесс, Отдел над ним, Поли или пользователь. Ответ, отмеченный человеком, становится образцом следующих работ."
    )]
    fn mark_result(
        &self,
        Parameters(args): Parameters<MarkResultArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("mark_result", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Проверить работу Процессов: что идёт, чего ждёт Запрос, чем закончился последний запуск. Запуск не является результатом: работа закончена, только если у last_run status=done."
    )]
    fn get_execution_status(
        &self,
        Parameters(args): Parameters<GetExecutionStatusArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "get_execution_status",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Начать работу Процесса сейчас, поставить на паузу или продолжить. Без этого Процесс начинает сам, как только все показатели его Запроса удовлетворены; для работы по времени добавь в Запрос показатель kind=repeat."
    )]
    fn control_execution(
        &self,
        Parameters(args): Parameters<ControlExecutionArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "control_execution",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Только для Поли: подсветить человеку нужную кнопку в Polygram, когда он спрашивает, где что находится или как что-то сделать. Нажимает он сам."
    )]
    fn show_place(
        &self,
        Parameters(args): Parameters<ShowPlaceArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("show_place", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Только для Поли: поменять настройку Polygram по прямой просьбе человека. Простое меняется сразу, важное ждёт его «Да» в чате: пока waits_for_person=true, не говори, что сделано. Автопилот, доступы, ключи и вход меняет только человек: для них show_place."
    )]
    fn change_setting(
        &self,
        Parameters(args): Parameters<ChangeSettingArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "change_setting",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Явно выбрать провайдера и модель для text, image, video или voice; не подбирать модель автоматически."
    )]
    fn configure_model(
        &self,
        Parameters(args): Parameters<ConfigureModelArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "configure_model",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Создать изображение по описанию или изменить готовое из твоей папки. Отвечает сразу с action_id; когда get_action_result вернёт status=completed, файл лежит по path. Путь к файлу назови в ответе в обратных кавычках: чат покажет изображение."
    )]
    fn create_image(
        &self,
        Parameters(args): Parameters<CreateImageArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("create_image", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Создать Отдел или Процесс с подходящей по названию и запросу Lucide-иконкой и кратким описанием."
    )]
    fn create_object(
        &self,
        Parameters(args): Parameters<CreateObjectArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "create_object",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Добавить показатель с кратким описанием его смысла в Запросе или Результате существующего Процесса."
    )]
    fn add_metric(
        &self,
        Parameters(args): Parameters<AddMetricArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("add_metric", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Связать Результат и Запрос только с одинаковым ID (именем) Показателя; передача всегда полная."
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
        description = "Перечислить подключения API, их внешние показатели, привязки и состояние без раскрытия секретов."
    )]
    fn list_sources(&self) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("list_sources", json!({})))
    }

    #[tool(description = "Получить одно подключение API и актуальное состояние его фонового обновления.")]
    fn get_source(
        &self,
        Parameters(args): Parameters<SourceIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("get_source", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Добавить универсальное HTTP/JSON-подключение API, сразу получить его поля и дождаться результата."
    )]
    fn add_source(
        &self,
        Parameters(args): Parameters<AddSourceArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let result = self.call("add_source", serde_json::to_value(args).unwrap_or_default());
        source_refresh_result(self, result)
    }

    #[tool(
        description = "Попросить человека ввести ключ API в защищённое поле Polygram. Возвращает secret_ref для auth_secret_ref и action_id: дождись ввода через get_action_result. Ключ агенту не показывается."
    )]
    fn request_secret(
        &self,
        Parameters(args): Parameters<RequestSecretArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "request_secret",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Исправить настройки подключения API и при необходимости сразу повторить подключение."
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
        description = "Обновить всё подключение API и дождаться новых значений или понятной ошибки подключения."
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

    #[tool(description = "Переименовать существующий Отдел или Процесс.")]
    fn rename_object(
        &self,
        Parameters(args): Parameters<RenameObjectArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "rename_object",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Переместить объект в Отдел или на корневой уровень с сохранением его потомков."
    )]
    fn move_object(
        &self,
        Parameters(args): Parameters<MoveObjectArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "move_object",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(description = "Установить или сбросить иконку обложки объекта.")]
    fn set_object_icon(
        &self,
        Parameters(args): Parameters<SetIconArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "set_object_icon",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Прочитать/изменить описание Отдела, Процесса или конкретного Показателя по ID и направлению."
    )]
    fn set_description(
        &self,
        Parameters(args): Parameters<SetDescriptionArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "set_description",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(description = "Выделить и центрировать объект, Контейнер или Показатель.")]
    fn focus_object(
        &self,
        Parameters(args): Parameters<FocusObjectArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "focus_object",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Удалить одну заметку, только по прямой просьбе человека. Если подходит несколько, сначала уточни. Человек вернёт её из списка удалённых заметок."
    )]
    fn delete_note(&self, Parameters(args): Parameters<ReadNoteArgs>) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("delete_note", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(
        description = "Удалить одну задачу, только по прямой просьбе человека. Выполненную не удаляй: отметь done в fix_task. Ответ содержит задачу целиком: если человек передумал, запиши её снова через fix_task."
    )]
    fn delete_task(&self, Parameters(args): Parameters<DeleteTaskArgs>) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("delete_task", serde_json::to_value(args).unwrap_or_default()))
    }

    #[tool(description = "Запросить модальное подтверждение удаления объектов и их потомков.")]
    fn delete_objects(
        &self,
        Parameters(args): Parameters<DeleteObjectsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "delete_objects",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Изменить название, единицу или значения конкретной записи без изменения её ID. Передавай только изменяемые поля: остальные сохраняются. Очистка значения — только через clear."
    )]
    fn update_metric(
        &self,
        Parameters(args): Parameters<UpdateMetricArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "update_metric",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(description = "Запросить модальное подтверждение удаления показателя и его связей.")]
    fn delete_metric(
        &self,
        Parameters(args): Parameters<ObjectEntryArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "delete_metric",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(description = "Удалить вычислительную связь, сохранив оба показателя.")]
    fn disconnect_metrics(
        &self,
        Parameters(args): Parameters<ConnectMetricsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "disconnect_metrics",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(description = "Запросить модальное подтверждение мягкого удаления подключения API.")]
    fn delete_source(
        &self,
        Parameters(args): Parameters<SourceIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call(
            "delete_source",
            serde_json::to_value(args).unwrap_or_default(),
        ))
    }

    #[tool(
        description = "Перечислить устройства аккаунта владельца: имя, сервер или личное, на связи ли, и на каком из них работают агенты этого Polygram. Устройства связываются сами."
    )]
    fn list_devices(&self) -> Result<CallToolResult, ErrorData> {
        tool_result(self.call("list_devices", serde_json::json!({})))
    }

    #[tool(
        description = "Дождаться решения человека по action_id: completed, cancelled или error. Ждёт сам до 25 секунд; если вернулось pending, вызови ещё раз, другие паузы не нужны. После трёх pending подряд скажи человеку, какое решение ждёшь, и закончи ответ."
    )]
    fn get_action_result(
        &self,
        Parameters(args): Parameters<ActionIdArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        let params = serde_json::to_value(args).unwrap_or_default();
        tool_result(self.bridge().and_then(|bridge| bridge.wait_for_action(params)))
    }
}

#[tool_handler(router = Self::tools(std::env::var("POLYGRAM_AGENT_NODE").ok().as_deref()))]
impl ServerHandler for PolygramMcp {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::default();
        let mut implementation = Implementation::default();
        implementation.name = "polygram".to_owned();
        implementation.version = env!("CARGO_PKG_VERSION").to_owned();
        info.server_info = implementation;
        info.capabilities = ServerCapabilities::builder().enable_tools().build();
        info.instructions = Some(
            "Исполняй поручения человека до готового результата. Если цель или объект неоднозначны, задай один точный вопрос и не выбирай наугад. Сначала посмотри обзор карты и подключения API, подробно читай только нужные узлы; используй существующие объекты и создавай только недостающие. Не назначай ID новых объектов без необходимости: приложение выдаёт системные ID. Для внешнего значения найди подключение API по URL, дождись полей, выбери подходящее по смыслу поле, привяжи его и проверь результат. Переименование, перемещение, изменение показателей, навигация, подключения API и связи сохраняются сразу. Удаление объектов, показателей и подключений API требует модального подтверждения: после delete_* дождись решения через get_action_result и сообщай только фактический исход. Обращайся к человеку за недоступными учётными данными, разрешением на платное действие или при критической неоднозначности."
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
        Ok(value) => CallToolResult::success(vec![ContentBlock::text(value.to_string())]),
        Err(error) => CallToolResult::error(vec![ContentBlock::text(error)]),
    })
}

/// Запускает стандартный MCP-транспорт без вывода служебных сообщений в stdout.
pub async fn run() -> anyhow::Result<()> {
    let service = PolygramMcp::new().serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_of_a_node_does_not_see_the_tools_of_poly() {
        let names = |node| -> Vec<String> { PolygramMcp::tools(node).list_all().iter().map(|tool| tool.name.to_string()).collect() };
        let (person, poly, node) = (names(None), names(Some("agent-poly")), names(Some("978")));
        assert_eq!(person, poly);
        assert_eq!(node.len() + ONLY_POLY.len(), poly.len());
        assert!(ONLY_POLY.iter().all(|name| !node.iter().any(|own| own == name)));
    }
}
