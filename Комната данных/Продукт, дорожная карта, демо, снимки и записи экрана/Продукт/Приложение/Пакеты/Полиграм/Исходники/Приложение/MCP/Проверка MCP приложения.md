[[Проверка MCP приложения.md]]

Исходный файл: `.app/crates/polygram/src/app/mcp/tests.rs`.

Четыре сквозных #Тест проверяют [[Команды MCP приложения.md]] без второй модели карты. Здесь описаны сценарии, не результат запуска.

1. **`agent_builds_structure_binds_source_and_saves_workspace`.** Создаются Медиа, два Процесса, общий Показатель и связь. Loopback server дважды требует X-Token и возвращает views=42. add/get/bind/list источников передают 42 на карту, но list не содержит секрет. Сохранённый workspace имеет не менее шести команд и binding=youtube.
2. **`agent_uses_system_ids_moves_focuses_edits_and_confirms_deletion`.** Созданный ID состоит из трёх цифр. Проверяются выделение/перемещение/фокус, человекочитаемый ID записи «Просмотры» после rename, значение 42, container/metric focus и ошибка missing. DeleteMetric сначала отменяется без изменения, затем подтверждается. Множественное DeleteObjects с parent/child удаляет все объекты одним подтверждением.
3. **`descriptions_are_readable_writable_and_direction_safe_through_mcp`.** Описания Отдела и одноимённых shared Запроса/Результата независимы и читаются в workspace. Отсутствие direction при entry и лишний direction без entry отклоняются; #JSON содержит оба типа команд.
4. **`model_provider_and_capability_are_configured_explicitly`.** Проверяются Gemini image, LiteLlm video+base_url, принудительный NIM для FLUX и отсутствие автоматического provider. send_message сохраняет одно сообщение, повтор event_id отклоняется.

Helpers: `call` разворачивает Result; `wait_for_source` опрашивает tick_sources до 5 секунд, требует in_flight=false и last_error=null. Временные workspace удаляются после drop(app).

Теги: #JSON #MCP #Код #Объект #Показатель #Привязка #Тест

[[Команды MCP приложения.md]]
[[Санитизированное состояние MCP.md]]
[[Команды объектов MCP.md]]
[[Команды показателей MCP.md]]
[[Описания объектов MCP.md]]
[[Подтверждение рискованных действий.md]]
