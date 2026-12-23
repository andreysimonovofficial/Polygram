[[Точка входа MCP приложения.md]]

Исходный файл: `.app/crates/polygram/src/app/mcp/mod.rs`.

Модуль принимает локальные MCP-запросы и исполняет их только в UI-потоке живого приложения.

Подмодуль `commands` виден всему приложению (`pub(crate)`), чтобы запись задачи использовалась не только через MCP.

`ControlRequest` содержит method, params #JSON и `response: Sender<Result<JsonValue,String>>` для одного ответа.

`McpState` хранит Receiver, connection_path и token. `start(ctx)` создаёт mpsc-канал, запускает [[Локальный HTTP-канал MCP.md]], выбирает `POLYGRAM_MCP_CONNECTION` или `logs/mcp-connection.json`, создаёт родителя и записывает pretty #JSON `{schema_version:1,host:127.0.0.1,port,token}`.

`Drop` читает файл обратно и удаляет его только если сохранённый token совпадает с token этого экземпляра; более новый файл другого окна не удаляется.

`PolygramApp::enable_mcp` идемпотентно создаёт состояние только при mcp=None. `tick_mcp` временно извлекает McpState, через try_recv исполняет все накопленные запросы [[Команды MCP приложения.md]], отправляет результаты и возвращает state. Вызов происходит до публикации кадра в [[Кадр приложения.md]].

Теги: #JSON #MCP #Код #Модуль #Приложение

[[Локальный HTTP-канал MCP.md]]
[[Команды MCP приложения.md]]
[[Проверка MCP приложения.md]]
[[Кадр приложения.md]]
