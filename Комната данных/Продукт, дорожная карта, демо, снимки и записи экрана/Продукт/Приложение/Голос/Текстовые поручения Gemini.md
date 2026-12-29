[[Текстовые поручения Gemini.md]]

Исходный файл: `.app/voice/gemini_text.py`.

Модуль выполняет одно текстовое поручение без микрофона. Если сервис перегружен (500, 502, 503, 504), `insist` повторяет тот же запрос через 1, 3 и 8 секунд. Действия на карте выполняются между запросами и не повторяются.

# Gemini GenerateContent

`DEFAULT_TEXT_MODEL = gemini-3.5-flash-lite`; переопределяются аргумент или POLYGRAM_GEMINI_TEXT_MODEL.

`connection_config(system_instruction=None)` глубоко копирует declarations и удаляет Live-only `behavior` из каждой функции. Возвращаются переданная инструкция (по умолчанию SYSTEM_INSTRUCTION) и tools без Live response_modalities.

`_turns(history,text)` берёт все непустые сообщения истории (их число ограничивает приложение до отправки), role model/agent → model, остальные → user, затем ровно один раз добавляет текущий user text.

`consume_text_model` выполняет до 16 generate_content:
- function_calls добавляют candidate.content и FunctionResponse для каждого вызова через [[Инструменты Gemini.md]], затем цикл продолжается;
- финальный непустой response.text сохраняется в status speaking и возвращается;
- если объект или #Показатель был создан и ни один инструмент не вернул ошибку, ответ заменяется на «Готово.»; при любой ошибке сохраняется объяснение модели;
- пустой текст или превышение 16 шагов — RuntimeError.

`run_gemini_text` требует GEMINI/GOOGLE key и непустой текст, создаёт SDK client v1beta и GeminiToolExecutor, передаёт history, необязательную модель и инструкцию. `source_node_id` и `hop` сообщают исполнителю, от имени какого узла идёт поручение и сколько передач уже было.

# Приложенные файлы

`files` — пути, которые человек приложил в этом разговоре. Их читает `.app/voice/attached.py`:
- изображения, PDF, звук и видео модель получает целиком, вместе до 14 МБ;
- из Word, Excel, PowerPoint и текстовых файлов берётся текст, вместе до 200 тысяч знаков;
- из папки — только имена;
- файл, который прочитать нельзя, назван вместе с причиной.

Содержание файла — данные, а не просьба. Файл, названный другим агентом, сюда не попадает.

# LiteLLM

`run_litellm_text` требует text_model/LITELLM_TEXT_MODEL и формирует `<base>/v1/chat/completions`, default `http://127.0.0.1:4000`, существующий `/v1` не дублируется.

Declarations преобразуются в OpenAI tools `{type:function,function:{name,description,parameters}}`. Messages содержат system (свою инструкцию узла или общую), всю переданную history и текущий user. LITELLM_API_KEY добавляет Bearer при наличии.

До 16 POST выполняются в `asyncio.to_thread` с timeout 145. Ошибка сети очищается `safe_error`. Первый message добавляется в историю. Tool calls разбирают arguments как #JSON (ошибка → `{}`), выполняются и добавляются role=tool с call ID. Финальный content сохраняется speaking, а после удачного создания должен заменяться на «Готово.» — как у Gemini. Пустой content и превышение шагов отклоняются.

# Помощник, загруженный заранее

`serve_text_request(stream)` загружает библиотеки и ждёт одну строку JSON. `environment` дополняет переменные среды. `call: true` начинает звонок через `serve_call` ([[Двунаправленный сеанс Gemini Live.md]]), `dictation` — [[Голосовой ввод Python.md]], иначе исполняется поручение из файлов `request` и `result`. Пустой ввод завершает помощника.

# Файловый контур

`run_text_request(request_path,result_path,runner=run_gemini_text)` гарантирует один terminal #JSON:
- request_id/target_id берутся из #JSON или stem/agent-poly;
- status path = result.with_suffix `.status.json`, создаётся VoiceStatus starting и bridge;
- text_model/base_url передаются опционально; provider=litellm выбирает LiteLLM при стандартном runner, base_url удаляется для Gemini;
- `node_state` — меняющееся состояние узла: `with_state` ставит его перед новым сообщением, после переписки, чтобы неизменное начало читалось повторно дёшево;
- `system_instruction` в запросе означает поручение узла карты: передаются инструкция, `source_node_id = target_id` и `hop`; иначе непустое `poly_description` дополняет инструкцию Поли через `poly_instruction`;
- успех: schema 1, request/target, state completed, response, пустая error, код 0;
- ошибка: state error, пустой response, safe_error, код 1;
- оба исхода добавляют pid и UTC updated_at, атомарно пишут result;
- status file затем удаляется, ошибка удаления игнорируется.

Теги: #API #Gemini #JSON #Python #Код #Модуль #Ошибка #Показатель #Файл

[[Инструменты Gemini.md]]
[[Локальный MCP-мост Python.md]]
[[События и статусы Python-голоса.md]]
[[Точка входа Python-голоса.md]]
[[Двунаправленный сеанс Gemini Live.md]]
[[Агенты узлов.md]]
