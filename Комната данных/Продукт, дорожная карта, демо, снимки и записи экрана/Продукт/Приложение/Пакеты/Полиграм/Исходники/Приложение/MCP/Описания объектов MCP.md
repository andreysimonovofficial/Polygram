[[Описания объектов MCP.md]]

Исходный файл: `.app/crates/polygram/src/app/mcp/descriptions.rs`.

`set(app,params)` требует object_id и description, обрезает description по краям.

Если задан entry_id, direction обязателен и принимает request/result; создаётся SetEntryDescription. Без entry_id direction запрещён, создаётся SetObjectDescription. Это различает одноимённые Запрос/Результат и не смешивает описание объекта с записью.

#Команда применяется к Engine, #Холст синхронизируется, durable-сохранение обязательно. Возвращаются updated/saved=true, object_id, entry_id, direction и очищенное description.

Локальные `required_str` и `optional_str` проверяют строковые типы; optional принимает отсутствие или null как None, иной тип отклоняет.

Теги: #JSON #MCP #Код #Команда #Модуль #Объект #Показатель #Холст

[[Команды MCP приложения.md]]
[[Санитизированное состояние MCP.md]]
[[Проверка MCP приложения.md]]
[[Команды записей показателей.md]]
