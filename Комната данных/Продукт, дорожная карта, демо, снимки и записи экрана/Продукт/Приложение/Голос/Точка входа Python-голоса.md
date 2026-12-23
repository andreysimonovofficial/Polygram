[[Точка входа Python-голоса.md]]

Исходный файл: `.app/voice/polygram_voice.py`.

CLI объединяет локальную Поли и Gemini Live в одном процессе.

# Аргументы и режимы

`--mode local|gemini` (local по умолчанию), `--text`, `--request-file`, `--result-file`, `--no-speech`, `--devices`, `--once`.

`--devices` печатает `sounddevice.query_devices()` и завершает работу до создания моста. Иначе создаётся [[События и статусы Python-голоса.md]] `VoiceStatus`; без `--text` состояние starting.

`--request-file` разрешён только Gemini: вызывается [[Текстовые поручения Gemini.md]] `run_text_request`; result по умолчанию `<request>.result.json`, код возврата становится SystemExit.

Далее создаётся [[Локальный MCP-мост Python.md]]:
- Gemini + text → `run_gemini_text` через asyncio и печать ответа;
- Gemini без text → `run_gemini_live(speech_enabled=not no_speech)`;
- local + text → `VoiceAgent.execute`, `speak_agent_reply`, затем `write_voice_event(uuid,исходный текст,строки ответов)`;
- local без text → `listen(once,speech_enabled)`.

KeyboardInterrupt переводит state stopped. Другое исключение вызывает status.fail, печатается и завершает процесс кодом 1.

# speak_agent_reply

Если tour=None, выполняется один обычный ответ; иначе каждый шаг сначала передаётся `agent.present_tour_step`, обеспечивая #Фокус до речи. Текст печатается, status становится speaking, вызывается [[Локальный синтез речи Windows.md]] `speak`, текст добавляется в список. Возвращаются все произнесённые строки.

# listen

Через [[Загрузка модели распознавания.md]] загружает Vosk model small ru 0.22 и KaldiRecognizer 16 кГц; отсутствие модели требует setup.ps1. Используются неограниченная queue, флаги muted и armed.

Callback при не-muted обновляет [[Громкость PCM16.md]] и добавляет bytes. Вложенный `execute` печатает команду, status executing, вызывает agent, затем muted=true на время ответа. После `speak_agent_reply` сохраняет event; в finally очищает audio queue, Reset recognizer и muted=false. Armed сбрасывается, state listening; once=true завершает после команды.

RawInputStream работает 16000/4000/int16/1. Завершённые Vosk-фразы:
- пустые пропускаются;
- при armed выполняются как команда;
- иначе проверяется wake word. Обращение с командой сразу execute; одно обращение включает armed, ответ «Слушаю», Reset и listening.

При once завершении state stopped. Стартовое «Поли слушает» также проходит через локальный TTS.

Теги: #Python #Vosk #Голос #Запуск #Код #Модуль #Событие #Фокус

[[Офлайн-исполнитель команд Поли.md]]
[[Двунаправленный сеанс Gemini Live.md]]
[[Текстовые поручения Gemini.md]]
[[Локальный MCP-мост Python.md]]
[[Локальный синтез речи Windows.md]]
[[События и статусы Python-голоса.md]]
[[Загрузка модели распознавания.md]]
[[Запуск локальной Поли.md]]
