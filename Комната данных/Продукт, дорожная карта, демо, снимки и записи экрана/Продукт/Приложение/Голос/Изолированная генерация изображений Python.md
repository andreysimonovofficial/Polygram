[[Изолированная генерация изображений Python.md]]

Исходный файл: `.app/voice/crystal_worker.py`.

Отдельный worker читает `request.json`, создаёт изображение и атомарно публикует terminal `result.json`. Секреты берутся только из environment и вырезаются из ошибок.

# Запись и очистка

- `MINE_PROMPT` задаёт базовый английский запрос огранённого камня на тёмно-сером фоне.
- `atomic_json(path,payload)` пишет UTF-8 #JSON без ASCII-экранирования в `<name>.tmp` и делает `os.replace`.
- `redact(text)` заменяет значения GEMINI_API_KEY, GOOGLE_API_KEY, LITELLM_API_KEY, NVIDIA_API_KEY на `<redacted>`.
- `write_image` требует непустой `bytes`, создаёт родителя, пишет binary `.tmp` и атомарно заменяет output.

# Gemini

`gemini_image(task,input_path)` создаёт `genai.Client` с GEMINI_API_KEY, API v1beta и timeout 240000 мс. Без входа contents — prompt; со входом добавляется требование сохранить тот же кристалл и Content с PNG bytes. `generate_content` вызывается для task.model с `response_modalities=["IMAGE"]`.

Части берутся из `response.parts`, а при их отсутствии собираются из всех candidates. Первая непустая `inline_data.data` возвращается; строка Base64 декодируется. Иначе возникает ошибка «Gemini завершилась без изображения».

# OpenAI-совместимый LiteLLM

`endpoint` использует default `http://127.0.0.1:4000`, убирает конечный `/` и существующий `/v1`, затем добавляет `/v1<suffix>`. `headers` добавляет Bearer только при наличии LITELLM_API_KEY. `decode_openai_response` читает `data[0].b64_json`, требует его наличие и декодирует Base64.

`litellm_image` сначала перенаправляет FLUX-модели и NVIDIA URL в `nim_flux_image`.

Без входа POST `/images/generations` содержит model/prompt, `response_format=b64_json`, `size=1024x1024`. Со входом вручную формируется multipart с UUID boundary, model/prompt+сохранение кристалла, response_format/size и PNG-поле `image`; вызывается `/images/edits`. Ответ имеет timeout 240 с; HTTPError превращается в сообщение с кодом и первыми 1000 символами тела.

# Hosted NIM FLUX

`nim_flux_image` отклоняет входной PNG: free preview не редактирует произвольные изображения. Поддержаны только `black-forest-labs/flux.2-klein-4b` и `black-forest-labs/flux-3-image-klein`.

Hosted base принудительно `https://ai.api.nvidia.com`, если configured URL не содержит этот host. Требуется NVIDIA_API_KEY или LITELLM_API_KEY. POST `/v1/genai/<model>` отправляет prompt, 1024×1024, samples 1; для flux.2 — steps 4/cfg 1, для flux-3 — 50/3.5. Проверяются HTTP, непустой `artifacts[0]`, `finishReason=SUCCESS` и непустой Base64.

# run и main

`run` требует schema_version 1, operation mine/package и непустую model. Package требует существующий input PNG. Provider gemini/litellm выбирает адаптер; неизвестный отклоняется. Полученные bytes передаются write_image.

`main` требует `--request` и `--result`. Успех записывает `{success:true,error:""}` и возвращает 0. Любое исключение очищается redact, записывается `{success:false,error:message}`, печатается и возвращает 1. Rust-наблюдатель описан в [[Изолированный процесс генерации.md]].

Теги: #API #JSON #PNG #Python #Безопасность #Код #Модуль #Процесс #Файл

[[Изолированный процесс генерации.md]]
[[Запуск производственного шага.md]]
[[Зависимости Python.md]]
[[Локальная упаковка изображения.md]]
