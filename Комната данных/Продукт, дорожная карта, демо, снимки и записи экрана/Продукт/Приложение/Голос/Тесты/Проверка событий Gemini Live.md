[[Проверка событий Gemini Live.md]]

Исходный файл: `.app/voice/test_gemini_live.py`.

Двенадцать тестов моделируют ответы [[Двунаправленный сеанс Gemini Live.md]] без облака и микрофона.

FakeStatus хранит updates/state/heard/response; FakeAudio — played/cleared/assistant_text; FakeBridge возвращает saved=true; FakeSession собирает FunctionResponse.

1. `test_audio_transcripts_and_tool_result_are_all_processed`: один response содержит resume handle, PCM, входной/выходной transcript и create_object. Проверяются handle `resume-1`, played `pcm`, тексты, один tool response call-1 и saved=true.
2. `test_barge_in_clears_audio_and_turn_completion_restores_listening`: interrupted+turn_complete очищает audio ровно раз и возвращает listening.
3. `test_turn_completion_emits_one_deduplicated_chat_event`: повтор одного completed response вызывает write_voice_event только один раз с `<session>:1`, heard/response и interrupted=false.
4. `test_self_echo_transcript_is_not_accepted_as_user_input`: входной фрагмент собственной речи очищает input_text и не меняет status.last_heard.
5. `test_tour_is_a_separate_opt_in_live_interaction`: system instruction содержит отдельный opt-in и «строго по одному шагу», declarations содержат get_tour; также проверяются правила выбора иконки, описания показателя и запрет пересказа.
6. `test_diagnostic_error_does_not_expose_api_key`: safe_error не оставляет secret-key в тексте RuntimeError.
7. `test_successful_creation_turn_is_saved_with_short_reply`: после подтверждённого создания в чат и status сохраняется «Готово.» вместо длинной фразы.
8. `test_poly_description_extends_live_prompt_only_when_set`: пробелы вместо описания инструкцию не меняют, непустой текст добавляется в конец.
9. `test_tour_goes_on_after_a_story_and_waits_after_a_question`: после рассказа экскурсия продолжается сама, после вопроса ждёт ответа, а обычный ответ её не запускает.
10. `test_call_to_a_node_speaks_for_that_node`: звонок Процессу использует его инструкцию, правила звонка и его id как отправителя.
11. `test_microphone_listens_before_connection_and_survives_a_reconnect`: микрофон включается раньше соединения и один на весь звонок; приветствие звучит один раз, а если человек уже говорит — не звучит.
12. `test_missing_microphone_is_explained`: недоступный микрофон даёт понятную ошибку.

Теги: #API #Gemini #Python #Аудио #Голос #Код #Тест #Экскурсия

[[Двунаправленный сеанс Gemini Live.md]]
[[Инструменты Gemini.md]]
[[События и статусы Python-голоса.md]]
[[Защита от самопрослушивания.md]]
