[[Каталог моделей Gemini Python.md]]

Исходный файл: `.app/voice/gemini_models.py`.

Модуль получает актуальный каталог моделей Gemini и сохраняет только публичные поля без API key.

`API_URL = https://generativelanguage.googleapis.com/v1beta/models`.

`fetch_models(api_key,urlopen=urllib.request.urlopen)` читает страницы `?pageSize=100`, добавляя `pageToken` при наличии. Ключ передаётся только в заголовке `x-goog-api-key`, timeout 30 секунд.

Для каждого item:
- `name` очищается от префикса `models/`; пустой ID пропускается;
- сохраняются `id`, `display_name = displayName или id`, `methods = supportedGenerationMethods или []`.

`nextPageToken` вызывает следующую итерацию; его отсутствие возвращает полный список. Аргумент urlopen позволяет тестировать без сети.

`main` требует ровно `--output <catalog.json>`. Ключ берётся из GEMINI_API_KEY или GOOGLE_API_KEY; отсутствие — ошибка. Успех сохраняет `{schema_version:1,models,error:""}` и код 0. Исключение заменяет значение ключа на `[redacted]`, обрезает сообщение до 500 символов, сохраняет пустой models и код 1. В обоих исходах добавляется UTC updated_at и вызывается [[События и статусы Python-голоса.md]] `write_json_atomic`.

Теги: #API #Gemini #JSON #Python #Безопасность #Код #Модуль #Сеть

[[События и статусы Python-голоса.md]]
[[Текстовые поручения Gemini.md]]
[[Двунаправленный сеанс Gemini Live.md]]
