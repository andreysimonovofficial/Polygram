[[Проверка текстовых поручений Gemini.md]]

Исходный файл: `.app/voice/test_gemini_text.py`.

Четыре теста проверяют [[Текстовые поручения Gemini.md]] без сети и микрофона.

FakeModels хранит ответы и generate_content calls, FakeTools записывает execute, FakeStatus — state/response.

1. `test_history_roles_and_single_current_request`: agent history становится model, текущий запрос добавляется один раз user; итог «Готово», модель flash-lite, config не содержит response_modalities и Live behavior.
2. `test_tool_round_trip_returns_function_response`: первый ответ вызывает create_object, второй возвращает «Создано». Во втором contents сохраняется тот же model_content, FunctionResponse имеет call-1 и saved=true.
3. `test_terminal_request_and_sanitized_error`: custom-text runner получает точный текст/модель; result completed с request/target/«Выполнено». failing_runner даёт код 1, state error и error без secret-key.
4. `test_litellm_request_preserves_provider_and_target`: provider=litellm передаёт local/model и base_url runner; terminal сохраняет target process-2 и «Готово».

Теги: #API #Gemini #JSON #Python #Безопасность #Код #Тест

[[Текстовые поручения Gemini.md]]
[[Инструменты Gemini.md]]
[[Локальный MCP-мост Python.md]]
