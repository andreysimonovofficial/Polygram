[[Команды MCP приложения.md]]

Исходный файл: `.app/crates/polygram/src/app/mcp/commands.rs`.

`execute(app,method,params)` — диспетчер UI-потока, не возвращающий секреты.

# Диспетчер

- `get_workspace` → [[Санитизированное состояние MCP.md]]; `get_execution_status` → [[Работа по Запросу.md]].
- `fix_task` записывает задачу в To-Do пользователя, Поли, Отдела или Процесса.
- `find_notes`, `read_note` и `write_note` ищут, читают и пишут [[Заметки.md]]. `delete_note` и `delete_task` удаляют одну заметку или задачу по просьбе человека; агентам узлов они недоступны.
- `mark_result` отмечает последний ответ Процесса результатом и записывает значения показателей; правила — в [[Отметить как результат.md]].
- `send_message` требует text. С `source_id` сообщение проходит маршрут [[Агенты узлов.md]] `route_node_message` с `hop` и `widgets`; ответ содержит фактические `reply_queued` и `reply_error`. Без `source_id` работает прежний вариант: сообщение в чат Поли или существующего объекта с дедупликацией event_id.
- `configure_node` и `configure_node_models` настраивают сущность и модели узлов.
- `request_secret`, `authorize_source`, `get_google_oauth_status` обслуживают защищённые подключения.
- `control_execution`, `create_image`, `configure_model` делегируются профильным контурам.
- list/get_source используют sanitized source_json.
- create/rename/move/set_icon/focus/delete объектов → [[Команды объектов MCP.md]]; set_description → [[Описания объектов MCP.md]].
- add/update/delete/connect/disconnect метрик → [[Команды показателей MCP.md]].
- add/update/refresh/bind/delete подключений API обрабатываются здесь; delete_source требует [[Подтверждение рискованных действий.md]].
- `get_action_result`, `save_workspace`; прочее имя — ошибка.

`configure_model` принимает capability text/image/video/voice и provider gemini/litellm, выбирает model и необязательный base_url, сохраняет без автоматического выбора.

`configure_node` меняет у Отдела или Процесса исполнителя (`me` — пользователь, `agent` — агент, `human` — другой человек, `department` — Отдел сам выполняет свой Процесс), собственную модель и признак `accepts_calls` (принимает ли узел звонки) и возвращает действующую модель, провайдера и её источник: `node`, `node_type` или `application`. `configure_node_models` задаёт модели по умолчанию для Отделов и Процессов.

`control_execution` принимает start/pause/resume (прежние retry, single_cycle и pause_toggle тоже понимает) и возвращает сообщение и состояние Процессов.

# Фиксация задачи

`fix_task` требует непустой title и записывает задачу прямо в Polygram, в [[Задачи To-Do.md]]. Без `object_id` она попадает в To-Do пользователя «Я», с `object_id` — в To-Do Поли (`agent-poly`), существующего Отдела или Процесса; неизвестный объект даёт ошибку. Подробности складываются из text, цели, требуемого результата и ограничений, если они переданы. `due` принимает дату, дату со временем или слова «завтра в 9», пустая строка убирает срок; `state` — open, waiting или frozen.

- Без `append` подробности открытой задачи с тем же названием заменяются, новая задача добавляется в конец.
- С `append=true` новые подробности дописываются к найденной задаче; если её нет, она создаётся.
- `done=true` отмечает задачу выполненной, `done=false` снова открывает её.

Рабочее пространство сохраняется сразу, голосовой модуль получает отметку `mark_notes_changed`. Ответ возвращает владельца `object_id` и признак `done`; файла и пути больше нет. Тот же обработчик доступен другим частям приложения.

# Защищённый ввод и Google

`request_secret` проверяет чат-получатель и название, создаёт ссылку `source_secret…`, ожидающее действие и сообщение с полем секрета в чате. Возвращается `secret_ref`, но не значение. Если форму не удалось показать или сохранить, запрос отменяется.

`authorize_source` запускает вход через [[Авторизация Google OAuth.md]]. `get_google_oauth_status` возвращает `not_started`, `pending`, `properties_pending`, `authorized` или `failed`, тексты ошибок и найденные ресурсы GA4.

# Подключения API

`add_source` применяет configure_source(creating=true), добавляет, запускает Discover и сохраняет только при успешном старте. Для входа через Google без сохранённого секрета Discover не запускается: возвращаются `started=false` и `authorization_required=true`.

`update_source` запрещает deleted/disabled, изменяет клон, по refresh=true по умолчанию запускает Discover и возвращает фактический started.

`refresh_source` проверяет активность, учитывает already_in_flight, не дублирует запрос и сохраняет состояние.

`bind_source_metric` проверяет source/external metric и Engine entry, добавляет binding, вызывает tick_sources и refresh(false), сохраняет. Возвращает binding, текущее value и refresh_started.

`configure_source` валидирует непустое имя, http/https URL, get/post, JSON body, none/bearer/header/query/oauth2_refresh, обязательные auth_header, auth_query или oauth_client_id для своих режимов, manual/interval, положительный refresh_interval_secs, icon. При создании name/url обязательны, при обновлении меняются только переданные поля, значение null равно отсутствию поля. Ключи в адресе и аргумент `auth_token` отклоняются без повторения значения в ошибке; для bearer/header/query нужна ссылка `auth_secret_ref` на уже сохранённый секрет.

Helpers `required_str`, `optional_str`, `optional_u64`, `optional_bool` различают отсутствие/null и неверный тип аргумента.

Теги: #API #JSON #MCP #Безопасность #Задача #Код #Команда #Модуль #Обновление #Привязка

[[Санитизированное состояние MCP.md]]
[[Команды объектов MCP.md]]
[[Команды показателей MCP.md]]
[[Описания объектов MCP.md]]
[[Подтверждение рискованных действий.md]]
[[Проверка MCP приложения.md]]
[[Агенты узлов.md]]
[[Авторизация Google OAuth.md]]
[[Хранение ключей Поли.md]]
[[Задачи To-Do.md]]
[[Отметить как результат.md]]
