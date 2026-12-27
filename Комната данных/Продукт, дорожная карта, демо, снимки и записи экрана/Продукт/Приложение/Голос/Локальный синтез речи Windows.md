[[Локальный синтез речи Windows.md]]

Исходный файл: `.app/voice/speech.py`.

`speak(text, enabled=True)` произносит короткий ответ через установленные голоса Windows, не отправляя текст или аудио в облако.

При `enabled = false` или пустом тексте функция немедленно завершается. Иначе формируется PowerShell-код:
- загружает `System.Speech`;
- создаёт `SpeechSynthesizer`;
- задаёт `Rate = 1`;
- вызывает `Speak($args[0])`.

`subprocess.run` запускает `powershell -NoProfile -NonInteractive -Command <script> <text>`. Текст передаётся отдельным аргументом, а не интерполируется в сценарий. Используются `check = false`, timeout 25 секунд и `CREATE_NO_WINDOW`, если константа доступна. Возвращаемого значения нет; ошибка ненулевого exit code не выбрасывается из-за check=false, а timeout контролируется subprocess.

`windows_speech(text)` возвращает русскую речь Windows как PCM16 24 кГц. Это последний запасной голос [[Звонок Совещания Python.md]].

Теги: #PowerShell #Python #Windows #Голос #Код #Модуль

[[Запуск локальной Поли.md]]
[[Точка входа Python-голоса.md]]
[[Аудио в реальном времени.md]]
