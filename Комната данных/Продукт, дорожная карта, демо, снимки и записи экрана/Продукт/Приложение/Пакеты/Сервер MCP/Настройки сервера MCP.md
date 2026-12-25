[[Настройки сервера MCP.md]]

Исходный файл: `.app/crates/mcp/Cargo.toml`.

Манифест бинарного crate `polygram-mcp`, предназначенного для MCP-доступа агентов к живому рабочему пространству.

- `name`, `description` описывают пакет; version/edition/license наследуются из [[Настройки рабочего пространства.md]].
- Единственная секция **bin** называется `polygram-mcp` и использует [[Точка входа MCP-сервера.md]].

Зависимости:
- `anyhow = 1` — ошибки main/remote;
- `rmcp = 3.12.1` без default features, с server/macros/schemars, stdio и Streamable HTTP server/session;
- `schemars = 1` — #JSON Schema аргументов;
- `serde = 1` с derive и `serde_json = 1` — модели/значения;
- `subtle = 2.6` — сравнение токена за постоянное время;
- `tokio = 1` с macros/rt-multi-thread/net/signal, вводом-выводом, sync и time — async server;
- `tokio-tungstenite = 0.30` с native-tls и `futures-util = 0.3` — связь [[Мост агента через интернет.md]];
- `axum = 0.8` — удалённый HTTP router;
- `ureq = 2.12` с json — синхронный [[Мост к живому приложению.md]].

Теги: #API #JSON #MCP #Библиотека #Код #Модуль #Настройка

[[Настройки рабочего пространства.md]]
[[Точка входа MCP-сервера.md]]
[[Мост к живому приложению.md]]
[[Удалённый MCP-шлюз.md]]
[[Инструменты MCP-сервера.md]]
[[Мост агента через интернет.md]]
