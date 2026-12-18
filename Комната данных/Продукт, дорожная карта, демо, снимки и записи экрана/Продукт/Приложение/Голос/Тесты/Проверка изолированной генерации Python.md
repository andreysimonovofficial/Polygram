[[Проверка изолированной генерации Python.md]]

Исходный файл: `.app/voice/test_crystal_worker.py`.

Шесть unittest-тестов проверяют [[Изолированная генерация изображений Python.md]] без сети и реальных секретов.

1. `test_packaging_passes_exact_input_image_to_gemini`: fake Gemini получает исходные bytes `exact-source-image` во второй Part, IMAGE modality; Base64 `aVBORw==` превращается в output `iPNG`.
2. `test_litellm_generation_uses_configured_endpoint`: base URL с `/v1` не дублируется; fake urlopen подтверждает `/v1/images/generations`, а b64_json записывается как `image-bytes`.
3. `test_nim_flux_uses_live_schema_and_success`: даже локальный base при FLUX приводит к hosted NIM URL. Проверяются steps=4, cfg_scale=1, отсутствие поля mode и запись `nim-image`.
4. `test_nim_content_filtered_is_not_success`: `finishReason=CONTENT_FILTERED` вызывает RuntimeError с этим текстом и не создаёт output.
5. `test_atomic_result_and_secret_redaction`: atomic_json создаёт читаемый success=true; redact удаляет значения GEMINI и NVIDIA ключей из сообщений.
6. `test_packaging_without_input_fails_before_provider`: package без input_path отклоняется с «Исходный PNG» до обращения к провайдеру.

Временные папки и patch гарантируют изоляцию файлов, SDK и urlopen. Тесты описаны, но не запускались в документационной итерации.

Теги: #API #JSON #PNG #Python #Безопасность #Код #Тест #Файл

[[Изолированная генерация изображений Python.md]]
[[Изолированный процесс генерации.md]]
