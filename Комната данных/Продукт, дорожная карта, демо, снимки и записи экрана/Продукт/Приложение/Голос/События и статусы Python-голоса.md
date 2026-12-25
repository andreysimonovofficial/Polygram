[[События и статусы Python-голоса.md]]

Исходный файл: `.app/voice/status.py`.

Модуль атомарно передаёт диагностическое состояние и завершённые реплики в Rust-окно без аудио и секретов.

# write_json_atomic

Создаёт родителя и до трёх раз пишет payload в уникальный `<name>.<uuid>.tmp`, затем `replace` в целевой #JSON. Используется UTF-8 и `ensure_ascii=False`. При OSError временный файл удаляется, выполняется пауза 20 мс; после третьей ошибки исключение пробрасывается.

# write_voice_event

Путь по умолчанию `logs/poly-events`, переопределяется `POLYGRAM_VOICE_EVENTS`. Имя файла получается из event_id заменой всех символов кроме буквенно-цифровых и `-_.` на `_`.

Сохраняются `schema_version=1`, исходный `event_id`, `target_id` из `POLYGRAM_CALL_TARGET` (кому звонят, по умолчанию Поли), `last_heard`, `response`, `interrupted`, UTC `completed_at`. Файл называется `<safe_name>.json` и записывается атомарно для дедуплицированного чата.

# VoiceStatus

Поля: `path`, `mode`, `state=stopped`, `last_heard`, `response`, `error`, `level=0`, `last_level_write=0`. Путь по умолчанию `logs/voice-status.json`, можно задать аргументом или `POLYGRAM_VOICE_STATUS`.

`update` меняет только переданные поля; level приводится к float и ограничивается 0..1. В #JSON записываются mode/state/heard/response/error, level с тремя знаками, pid и UTC updated_at.

Для статуса используется фиксированный `<path>.tmp` и до трёх попыток replace с паузой 20 мс. В отличие от общей функции, третья ошибка молча завершает update без исключения, чтобы диагностика не роняла голосовой сеанс.

`set_level` пропускает обновление, если прошло менее 0.2 секунды и изменение меньше 0.15. Иначе сохраняет время и вызывает update. `fail(error)` устанавливает state error и строковую ошибку.

Использование в Gemini Live описано в [[Двунаправленный сеанс Gemini Live.md]].

Теги: #JSON #Python #Голос #Код #Модуль #Ошибка #Событие #Файл

[[Двунаправленный сеанс Gemini Live.md]]
[[Аудио в реальном времени.md]]
[[Точка входа Python-голоса.md]]
