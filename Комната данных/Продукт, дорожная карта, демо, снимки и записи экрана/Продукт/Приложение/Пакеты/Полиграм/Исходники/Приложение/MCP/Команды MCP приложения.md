[[Команды MCP приложения.md]]

Исходный файл: `.app/crates/polygram/src/app/mcp/commands.rs`.

`execute(app,method,params)` — диспетчер UI-потока, не возвращающий секреты.

# Диспетчер

- `get_workspace` → [[Санитизированное состояние MCP.md]]; `get_execution_status` → production.
- `send_message` проверяет agent-poly или существующий объект, требует text, дедуплицирует event_id и сохраняет.
- `apply_template`, `control_execution`, `configure_model`, `set_enterprise_folder` делегируются профильным контурам.
- list/get_source используют sanitized source_json.
- create/rename/move/set_icon/focus/delete объектов → [[Команды объектов MCP.md]]; set_description → [[Описания объектов MCP.md]].
- add/update/delete/connect/disconnect метрик → [[Команды показателей MCP.md]].
- add/update/refresh/bind/delete источников обрабатываются здесь; delete_source требует [[Подтверждение рискованных действий.md]].
- `get_action_result`, `save_workspace`; прочее имя — ошибка.

`configure_model` принимает capability text/image/video/voice и provider gemini/litellm, выбирает model и необязательный base_url, сохраняет без автоматического выбора.

`control_execution` отдельно обрабатывает select_folder; остальные start/pause_toggle/single_cycle/retry сохраняют и возвращают accepted/control_applied=true, production_completed=false и фактический status. Сообщение прямо не подтверждает генерацию.

# Источники

`add_source` применяет configure_source(creating=true), добавляет, запускает Discover и сохраняет только при успешном старте.

`update_source` запрещает deleted/disabled, изменяет клон, по refresh=true по умолчанию запускает Discover и возвращает фактический started.

`refresh_source` проверяет активность, учитывает already_in_flight, не дублирует запрос и сохраняет состояние.

`bind_source_metric` проверяет source/external metric и Engine entry, добавляет binding, вызывает tick_sources и refresh(false), сохраняет. Возвращает binding, текущее value и refresh_started.

`configure_source` валидирует непустое имя, http/https URL, get/post, JSON body, none/bearer/header, обязательные auth_header/token, manual/interval, положительный refresh_interval_secs, icon. При создании name/url обязательны, при обновлении меняются только переданные поля.

Helpers `required_str`, `optional_str`, `optional_u64`, `optional_bool` различают отсутствие/null и неверный тип аргумента.

Теги: #API #JSON #MCP #Код #Команда #Модуль #Обновление #Привязка

[[Санитизированное состояние MCP.md]]
[[Команды объектов MCP.md]]
[[Команды показателей MCP.md]]
[[Описания объектов MCP.md]]
[[Подтверждение рискованных действий.md]]
[[Проверка MCP приложения.md]]
