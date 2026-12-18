[[Проверка каталога моделей Gemini Python.md]]

Исходный файл: `.app/voice/test_gemini_models.py`.

Два unittest-теста проверяют [[Каталог моделей Gemini Python.md]] без реального Gemini API.

`FakeResponse` реализует context manager и возвращает заранее заданный #JSON.

1. `test_fetch_reads_pages_and_keeps_key_out_of_url`: первая страница содержит next token и flash-lite, вторая — gemini-4-live без displayName. Проверяются два ID, два request, `pageSize=100`, отсутствие maxPageSize и секрета в URL; ключ находится только в `X-goog-api-key`.
2. `test_main_writes_public_catalog_and_redacts_errors`: patched fetch_models даёт успешный код 0 и #JSON без secret-key с нужным ID. Затем RuntimeError `bad secret-key` даёт код 1, пустой/ошибочный каталог с `[redacted]` и также без секрета.

Временный output изолирует файловую запись. Проверки описаны, но не запускались.

Теги: #API #Gemini #JSON #Python #Безопасность #Код #Тест

[[Каталог моделей Gemini Python.md]]
[[События и статусы Python-голоса.md]]
