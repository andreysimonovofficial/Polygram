[[Санитизированное состояние MCP.md]]

Исходный файл: `.app/crates/polygram/src/app/mcp/state.rs`.

`workspace(app)` возвращает rev, objects, edges, sources и execution(None).

В objects попадают только Department/Process с id/name/kind/description/parent_id/at и обоими списками записей. Каждая запись через приватный `entry_json` содержит:
- стабильный id, видимое name, description, metric_def_id, kind/unit/direction;
- value/supplied/required/max/fact;
- status, status_text и connected по фактическим входящим/исходящим связям.

Edges возвращают from_object/from_entry/to_object/to_entry. Приватный `entry_owner` поднимается от владельца записи до ближайшего Department/Process, при корневом Container возвращает его ID.

`source_json` исключает token, тело запроса и историю наблюдений. Возвращаются id/name/icon/url/method, `has_body`, auth_mode/header, `has_auth_token`, режим/интервал, enabled/deleted, in_flight, времена и ошибка. Метрики содержат id/name/icon/path/kind/unit/scale/value/updated_at/bindings, но не history и секрет.

Теги: #JSON #MCP #Безопасность #Код #Модуль #Показатель #Привязка #Статус

[[Команды MCP приложения.md]]
[[Проверка MCP приложения.md]]
[[Модель внешних источников.md]]
[[Проекция состояния движка.md]]
