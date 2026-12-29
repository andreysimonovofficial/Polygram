[[Двунаправленный сеанс Gemini Live.md]]

Исходный файл: `.app/voice/gemini_live.py`.

Модуль реализует устойчивый двунаправленный голосовой сеанс Gemini Multimodal Live API.

# Инструкция и переподключение

`MODEL = "gemini-4-live"`, переменная `POLYGRAM_GEMINI_LIVE_MODEL` может заменить его. `SYSTEM_INSTRUCTION` требует русские краткие ответы, один точный вопрос при неоднозначности, чтение workspace/sources перед действием, отсутствие дублей и выдуманных ID, корректные focus/move/add/bind, проверку результата, подтверждение удаления и скрытие секретов.

Инструкция также требует:

- мысли, планы и просьбы запомнить писать в заметки через `write_note`; отдельных задач и напоминаний не обещать;
- после создания Отдела, Процесса или Показателя отвечать только «Готово.»;
- у каждого нового Отдела и Процесса задавать подходящую #Иконка Lucide и описание с учётом названия, всего сообщения и родителя, у каждого Показателя — описание его роли;
- секреты принимать только через защищённую форму `request_secret`, никогда не в чате и не в адресе;
- для Google Analytics 4 пройти путь: временное подключение → `authorize_source` → `get_google_oauth_status` → выбор ресурса → отчёт `runReport`;
- не добавлять как источник адрес Google Error Reporting `events:report`, который только принимает события.

`poly_instruction(description, user_name, memory)` дополняет инструкцию правилами памяти `MEMORY_RULES`, описанием Поли, именем человека и заметками из [[Память Поли.md]]. При `POLYGRAM_CALL_BEGUN` Поли после приветствия сама возвращается к начатому делу.

Отдельные правила объясняют старт по Запросу и показатель `repeat`, действия start/pause/resume, одинаковые ID Запроса и Результата и запрет называть работу законченной, пока у `last_run` нет `status=done`.

`call_instruction()` выбирает собеседника звонка: при заданной `POLYGRAM_NODE_INSTRUCTION` отвечает Отдел или Процесс со своим контекстом и общими правилами звонка `CALL_RULES`, иначе — Поли. На поручение правила просят одну-три фразы, на мысль и переживание — столько, сколько нужно: услышать, что стоит за словами, добавить своё, не соглашаться из вежливости и не сводить беседу к задачам. Звонок получает последние 20 000 знаков чата.

`run_gemini_live(bridge,status,speech_enabled)` требует GEMINI_API_KEY или GOOGLE_API_KEY и сразу, до соединения, включает [[Аудио в реальном времени.md]]: один микрофон работает весь звонок. Сказанное до соединения или во время обрыва связи ждёт отправки. `serve_call` начинает такой звонок в заранее загруженном помощнике и заново читает список звуковых устройств. `_keep_connected` создаёт SDK client и `GeminiLiveSession` и восстанавливает связь. После ошибки `safe_error` очищает секреты, `is_fatal_error` прекращает reconnect. Нефатальные ошибки меняют state на reconnecting, ждут 1,2,4,8,15 секунд с ограничением 15; после пяти подряд попыток выбрасывается ошибка. Успешный сеанс сбрасывает attempts/delay. CancelledError пробрасывается.

# GeminiLiveSession

Поля: status, audio, tools `GeminiToolExecutor` с `source_node_id` из `POLYGRAM_CALL_TARGET`, задача продолжения экскурсии `tour_task`, `resumption_handle`, `input_text`, `output_text`, `input_open`, `output_open`, случайный `session_id`, `turn_sequence`, `turn_emitted`, `creation_completed`, `tool_failed`.

`connection_config()` включает AUDIO response, системную инструкцию `call_instruction()` (описание Поли берётся из переменной `POLYGRAM_POLY_DESCRIPTION`), ru-RU speech, транскрипты ввода с Polygram/Полиграм/Поли и вывода, sliding window, session resumption handle при наличии, automatic activity detection с низкой чувствительностью к началу речи, prefix 200 мс/silence 700 мс: человек, который думает вслух, делает паузы и declarations инструментов.

`run_once(client)` выбирает model, открывает WebSocket, переводит state в listening, просит собеседника поздороваться и создаёт задачи `_send_audio` и `_receive`. `asyncio.wait(FIRST_COMPLETED)` отменяет оставшуюся задачу, собирает исключения и вызывает `result()` завершённой. `finally` отменяет незавершённые задачи, собирает обе и убирает недоигранный ответ; микрофон продолжает слушать.

`_send_audio` бесконечно читает входной chunk и отправляет Blob `audio/pcm;rate=16000`. `_receive` перебирает ответы session и делегирует `handle_response`.

# Приветствие

`greet(session, audio)` отправляет модели `GREETING`: начать разговор одной короткой фразой от своего имени и не вызывать инструменты. Слова приветствия выбирает сам собеседник — Поли, Отдел или Процесс. Полностью собеседник здоровается только в первом звонке после запуска Polygram, дальше отвечает «Алло» (`GREETING_AGAIN`, признак `POLYGRAM_CALL_GREETED`). Приветствие звучит один раз за звонок: после обрыва связи разговор продолжается без него. Если человек заговорил раньше соединения, приветствия нет: собеседник сразу отвечает ему.

# Продолжение экскурсии

Модель часто замолкает после одного шага. Когда рассказ о шаге закончен без вопроса, `_continue_tour` ждёт конца речи (`audio.wait_until_played`) и просит модель вызвать следующий шаг. Новая речь человека, перебивание и конец сеанса отменяют это ожидание (`stop_tour_continuation`).

# Транскрипты и turn

`emit_turn(interrupted=False)` срабатывает один раз на turn. Если в этом turn подтверждено создание, ошибок инструментов не было и речь не прервана, сохраняемый ответ заменяется на «Готово.». Если heard или response непусты, увеличивает sequence и через `write_voice_event` сохраняет ID `<session>:<sequence>`, оба текста и interrupted. OSError печатается без падения сеанса. Затем turn_emitted=true.

`handle_response`:
- сохраняет новый resumable session handle;
- go_away переводит state reconnecting;
- inline audio меняет state speaking и передаётся `audio.play`;
- input transcription накапливается, но candidate, распознанный [[Защита от самопрослушивания.md]] как self-echo, сбрасывается; новый input turn очищает старый текст, turn_emitted и признаки создания и ошибки;
- output transcription накапливается, передаётся `audio.set_assistant_text`, state speaking;
- interrupted сохраняет turn, очищает playback и оба open, возвращает listening;
- turn_complete сохраняет turn и также закрывает границы;
- каждый function call выполняется GeminiToolExecutor, результат возвращается `FunctionResponse(id,name,response)` через `send_tool_response`; по ответу обновляются признаки `creation_completed` и `tool_failed`.

# Диагностика

`safe_error` заменяет оба известных ключа на `***`, при пустом сообщении возвращает имя класса. `is_fatal_error` ищет casefold-маркеры неверного ключа, permission/unauthenticated, 401/403/404, not found и invalid argument.

Теги: #API #Gemini #Python #Аудио #Голос #Иконка #Код #Модуль #Ошибка #Событие

[[Аудио в реальном времени.md]]
[[Защита от самопрослушивания.md]]
[[Инструменты Gemini.md]]
[[События и статусы Python-голоса.md]]
[[Зависимости Python.md]]
[[Решение 008 — описание Поли.md]]
