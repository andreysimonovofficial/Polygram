Исходный файл: `.app/voice/image_worker.py`.

Отдельная программа создаёт одно изображение или меняет готовое. Задание она читает из `--request`, исход пишет в `--result`: `{success, error}`. Ключ приходит только в окружении и вырезается из любых ошибок.

В задании: `provider`, `model`, `base_url`, `prompt`, `output_path` и, если нужно изменить готовое, `input_path`.

- Gemini: `generate_content` с ответом `IMAGE`; исходник передаётся рядом с описанием.
- LiteLLM: `/images/generations`, с исходником `/images/edits`.
- NIM FLUX: свой адрес NVIDIA; умеет только создавать.

Запускает её `runs/image_worker.rs`, а настоящее ли это изображение, проверяет `runs/image.rs`. Правила описаны в ADR-019.

[[Проверка создания изображений Python.md]]
