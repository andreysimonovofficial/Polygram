[[Локальный MCP-мост Python.md]]

Исходный файл: `.app/voice/bridge.py`.

`PolygramBridge` подключает голосовой процесс к уже запущенному Polygram и не создаёт вторую карту.

`__init__(connection_path=None)` использует переданный путь, `POLYGRAM_MCP_CONNECTION` или `logs/mcp-connection.json` рядом с приложением. Файл читается как UTF-8 #JSON; OSError превращается в инструкцию сначала запустить Polygram.

Из connection берутся `host`, `port`, `token`: формируются `url = http://<host>:<port>/rpc` и сохранённый токен.

`call(method,params=None)` отправляет POST с UTF-8 #JSON `{method,params: params или {}}`, заголовками `Authorization: Bearer <token>` и `Content-Type: application/json`, timeout 35 секунд.

- HTTPError пытается извлечь поле `error` из тела, иначе использует строку ошибки;
- URLError и TimeoutError становятся `Polygram недоступен: ...`;
- непустое `body.error` вызывает RuntimeError;
- успешный результат возвращается как `body["result"]`.

Токен не печатается и не попадает в документируемые ошибки явным кодом моста.

Теги: #API #JSON #MCP #Python #Безопасность #Код #Модуль #Сеть

[[Офлайн-исполнитель команд Поли.md]]
[[Текстовые поручения Gemini.md]]
[[Инструменты Gemini.md]]
[[Точка входа Python-голоса.md]]
