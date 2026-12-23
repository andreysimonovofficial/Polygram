[[Удалённый MCP-шлюз.md]]

Исходный файл: `.app/crates/mcp/src/remote.rs`.

`run()` запускается только по явному `--remote-gateway`.

# Ограничения

- `POLYGRAM_REMOTE_TOKEN` обязателен, неblank и минимум 32 символа.
- `POLYGRAM_REMOTE_BIND` по умолчанию `127.0.0.1:47655`, парсится SocketAddr и обязан быть loopback; прямой public bind запрещён.
- `POLYGRAM_REMOTE_PUBLIC_HOST` необязателен и добавляется в allowed hosts вместе с bind и localhost:port.

StreamableHttpServerConfig отключает legacy session, включает #JSON response, max body 1 MiB и origin validation. Service создаёт новый [[Инструменты MCP-сервера.md]] `PolygramMcp` с LocalSessionManager.

Router `/mcp` защищён middleware authorize, `/health` открыт и возвращает OK. TcpListener запускается на bind, адрес выводится stderr; без public_host сообщается отсутствие туннеля. Ctrl-C вызывает graceful shutdown.

`authorize` извлекает строгий префикс `Bearer ` и вызывает приватный `token_matches`; успех пропускает request, иначе UNAUTHORIZED. `token_matches` использует `subtle::ConstantTimeEq` по байтам.

Встроенный #Тест требует точного секрета и отклоняет wrong/extended token.

Теги: #API #HTTP #JSON #MCP #Безопасность #Код #Модуль #Сеть #Тест

[[Точка входа MCP-сервера.md]]
[[Инструменты MCP-сервера.md]]
[[Запуск удалённого MCP-шлюза.md]]
[[Мост к живому приложению.md]]
[[Управление удалённым доступом.md]]
[[Решение 009 — удалённый доступ Claude.md]]
