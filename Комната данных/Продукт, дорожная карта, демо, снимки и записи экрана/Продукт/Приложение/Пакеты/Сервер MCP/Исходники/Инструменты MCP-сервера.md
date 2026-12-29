[[Инструменты MCP-сервера.md]]

Исходный файл: `.app/crates/mcp/src/server.rs`.

`PolygramMcp` — Clone/Default unit-структура. `new()` создаёт её; `bridge()` каждый раз вызывает [[Мост к живому приложению.md]] `discover`, поэтому перезапуск Polygram не требует перезапуска MCP-процесса. `call` и `wait_for_source` делегируются новому bridge.

# Аргументы JsonSchema

Все структуры поддерживают Debug/Deserialize/Serialize/JsonSchema:

- `CreateObjectArgs`: name, kind, id?, parent_id?, at?, entity? (исполнитель), обязательные icon (имя Lucide) и description;
- `AddMetricArgs`: object_id, name, direction, kind?, unit?, id?, обязательное description;
- `FixTaskArgs`: title, text?, append?, object_id?, done?, goal?, result?, constraints?;
- `MarkResultArgs`: object_id, source_id? (кто отмечает), values? — список entry_id и value;
- `RequestSecretArgs`: title;
- `ConnectMetricsArgs`: from_object/from_entry/to_object/to_entry;
- `ApplyTemplateArgs`: template_id;
- `ControlExecutionArgs`: object_id/action;
- `GetExecutionStatusArgs`: object_id?;
- `EnterpriseFolderArgs`: enterprise_id/path;
- `ConfigureModelArgs`: capability/provider/model/base_url?;
- `SourceIdArgs`: source_id; `RefreshSourceArgs`: +discover?;
- `AddSourceArgs`: name,url,method?,body?,auth_mode?,auth_header?,auth_query?,auth_secret_ref?,refresh_mode?,refresh_interval_secs?,icon?;
- `UpdateSourceArgs`: те же редактируемые поля с source_id и refresh?;
- `BindMetricArgs`: source_id/external_metric_id/object_id/entry_id;
- `FocusObjectArgs`: object_id/direction?/entry_id?;
- `RenameObjectArgs`: object_id/name; `MoveObjectArgs`: object_id/parent_id?/at?;
- `SetIconArgs`: object_id/icon;
- `SetDescriptionArgs`: object_id, entry_id?, direction?, description;
- `DeleteObjectsArgs`: object_ids;
- `ObjectEntryArgs`: object_id/entry_id;
- `UpdateMetricArgs`: object_id/entry_id и name?/unit?/value?/required?/fact?/max?/clear?;
- `ActionIdArgs`: action_id.

# Инструменты

`#[tool_router]` объявляет 33 вызова:
- чтение get_workspace (обзор, либо подробно по `object_id` или `query`), get_execution_status, list_sources, get_source, get_action_result;
- задачи fix_task — запись в To-Do пользователя, Поли, Отдела или Процесса, со сроком и состоянием;
- заметки find_notes, read_note, write_note, delete_note и удаление задачи delete_task;
- результат mark_result — отметить ответ Процесса результатом со значениями показателей;
- request_secret — просьба к человеку ввести ключ в защищённое поле Polygram; агент получает только ссылку;
- работа control_execution, get_execution_status, create_image, configure_model;
- объекты create_object, rename_object, move_object, set_object_icon, set_description, focus_object, delete_objects;
- метрики add_metric, update_metric, delete_metric, connect_metrics, disconnect_metrics;
- подключения API (в описаниях для агента слово «источник» заменено на «подключение API», имена инструментов прежние) add_source, update_source, refresh_source, bind_source_metric, delete_source.

Все сериализуют args в #JSON и вызывают одноимённую UI-команду [[Команды MCP приложения.md]]. add_source и refresh_source дополнительно ждут исход через `source_refresh_result`; update_source ждёт только при refresh=true по умолчанию.

`get_action_result` ждёт решения человека до 25 секунд, поэтому агент не опрашивает его паузами.

`fix_task` всегда возвращает результат записи одной командой и ничего не ждёт. Вызовы configure_node, send_message, authorize_source и get_google_oauth_status доступны Поли через [[Инструменты Gemini.md]], но этим сервером не объявлены.

Ключ API в аргументах не передаётся: `auth_secret_ref` принимает ссылку от `request_secret`. Правила описаны в [[Команды MCP приложения.md]].

`source_refresh_result` извлекает source_id из успешного результата и вызывает wait_for_source; без ID возвращает исходный ответ, ошибку пробрасывает как tool error.

`tool_result` всегда формирует CallToolResult: success с pretty #JSON либо error с текстом. `pretty` использует serde_json pretty с fallback to_string.

`ServerHandler::get_info` объявляет name=polygram, crate version, tools capability и инструкции: читать живую карту, не назначать ID без необходимости, дожидаться подключений API, проверять результат, не сообщать удаление до get_action_result, задавать один точный вопрос при неоднозначности и обращаться за credentials/платным разрешением.

`run()` создаёт PolygramMcp на `rmcp::transport::stdio`, ждёт завершения service и не пишет служебные сообщения в stdout.

Теги: #API #JSON #MCP #Безопасность #Код #Команда #Модуль #Объект #Показатель #Привязка

[[Мост к живому приложению.md]]
[[Команды MCP приложения.md]]
[[Команды объектов MCP.md]]
[[Команды показателей MCP.md]]
[[Удалённый MCP-шлюз.md]]
[[Настройки сервера MCP.md]]
[[Инструменты Gemini.md]]
