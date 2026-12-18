[[Проверка статусов Python-голоса.md]]

Исходный файл: `.app/voice/test_status.py`.

Два unittest-теста проверяют [[События и статусы Python-голоса.md]] во временных файлах #JSON:

1. `test_writes_heard_text_response_and_microphone_level`: VoiceStatus(mode=gemini) получает executing/heard/response и level 0.42. В файле проверяются все эти поля и положительный pid.
2. `test_preserves_diagnosis_when_state_changes`: update(heard=«Поли»), затем отдельный update(state=listening) сохраняет прежний heard и меняет только состояние.

Сетевые вызовы, микрофон и секреты не используются. Проверки описаны, но не выполнялись в документационной итерации.

Теги: #JSON #Python #Голос #Код #Тест #Файл

[[События и статусы Python-голоса.md]]
[[Точка входа Python-голоса.md]]
