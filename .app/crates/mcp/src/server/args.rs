//! Аргументы инструментов MCP.

use super::*;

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
    /// Исполнитель. Не назван — отвечает агент (Claude, если он подключён), а Процесс внутри такого Отдела выполняет сам Отдел. claude — агент Claude, agent — быстрый агент для разговора, me — пользователь, human — другой человек, department — отдел parent_id сам выполняет этот Процесс. me и human — только когда человек явно взял работу на себя или назвал сотрудника.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ConfigureNodeArgs {
    /// Отдел или Процесс, которому назначают исполнителя.
    pub object_id: String,
    /// claude — агент Claude, agent — быстрый агент для разговора, department — процесс выполняет его Отдел,
    /// me — пользователь, human — другой человек.
    pub entity: Option<String>,
    /// Что можно агенту Claude: read — читать, edit — ещё и править файлы, auto — ещё и выполнять команды. Не больше, чем у тебя.
    pub access: Option<String>,
    /// Плагины агента Claude из тех, что есть у тебя: «Gmail» целиком или «Gmail__search_threads».
    pub plugins: Option<Vec<String>>,
    /// Своя модель узла; пустая строка — общая.
    pub model: Option<String>,
    pub accepts_calls: Option<bool>,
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
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct WorkspaceArgs {
    /// Отдел или Процесс.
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
pub struct RememberArgs {
    /// Новые факты: одна строка — один факт.
    pub add: Option<Vec<String>>,
    /// Устаревшие строки памяти, дословно.
    pub forget: Option<Vec<String>>,
    /// Прямой ребёнок, чью работу делаешь сам; пусто — свой узел.
    pub object_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SaveSkillArgs {
    pub name: String,
    /// Одно-два предложения: что даёт навык и в какой задаче он нужен.
    pub description: String,
    /// Инструкция в Markdown: шаги, как проверить готовое, частые ошибки.
    pub instructions: String,
    /// Прямой ребёнок, чью работу делаешь сам; пусто — свой узел.
    pub object_id: Option<String>,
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
    /// Отдел назначения. Без него и с at узел остаётся в своём Отделе.
    pub parent_id: Option<String>,
    /// true — вынести на корневой уровень карты.
    pub to_root: Option<bool>,
    /// Новое место [x, y] в клетках.
    pub at: Option<[i32; 2]>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ArrangeObjectsArgs {
    /// Отдел, содержимое которого расставить. Пусто — верхний уровень карты.
    pub parent_id: Option<String>,
    /// row — в ряд, column — в колонку, grid — сеткой.
    pub layout: Option<String>,
    /// Порядок: ID узлов слева направо и сверху вниз. Остальные идут следом.
    pub order: Option<Vec<String>>,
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
    /// Новый тип: number, percentage, text, binary, date, duration, deadline или repeat. Записанное переходит в него, если в нём что-то значит.
    pub kind: Option<String>,
    pub value: Option<JsonValue>,
    /// Дата — RFC3339; повтор — словами: «каждый день в 09:00», «пн, ср в 10:30», «каждые 3 ч».
    pub required: Option<JsonValue>,
    pub fact: Option<JsonValue>,
    pub max: Option<JsonValue>,
    /// Значение по формуле из показателей любого Процесса, и у Результата, и у Запроса: «Комментарии / Просмотры * 100», «Баланс карты (Финансы) / Курс доллара (Курсы)». У чужого показателя в скобках стоит название его Процесса. Пустая строка убирает формулу.
    pub formula: Option<String>,
    /// Какие значения очистить: value, required, fact или max. Непереданные поля не меняются.
    pub clear: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ActionIdArgs {
    pub action_id: String,
}
