[[Локальный HTTP-канал MCP.md]]

Исходный файл: `.app/crates/polygram/src/app/mcp/server.rs`.

`MAX_BODY_BYTES = 2 MiB`.

`spawn(sender,ctx)` слушает только `127.0.0.1:0`, получает случайный порт и токен из 128 бит в 32 hex. Accept-loop и каждое соединение работают в отдельных threads.

`handle_connection` задаёт read/write timeout 5 секунд, читает запрос, отправляет ControlRequest в UI, вызывает ctx.request_repaint и ждёт ответ 35 секунд. Успех/ошибка команды возвращаются HTTP 200 с result/error; закрытый UI → 503, timeout → 504.

Приватный `HttpRequest` содержит method/params. `read_request` принимает только строку `POST /rpc HTTP/1.1`, требует точный Bearer token, Content-Length ≤2 MiB и отсутствие непустого Origin. Неверный route 404, Origin 403, token 401, malformed headers/body/JSON/method 400, большой body 413. Params по умолчанию `{}`.

`write_response` формирует HTTP/1.1 с Content-Type application/json, Content-Length, Connection close, X-Content-Type-Options nosniff и соответствующим reason для 200/400/401/403/404/413/503/504.

Встроенный #Тест `token_is_required` отправляет реальный loopback HTTP без Authorization и требует 401.

Теги: #HTTP #JSON #MCP #Безопасность #Код #Модуль #Сеть #Тест

[[Точка входа MCP приложения.md]]
[[Команды MCP приложения.md]]
[[Мост к живому приложению.md]]
