[[Проверка Claude Code в чатах.md]]

Исходный файл: `.app/crates/polygram/src/app/claude/tests.rs`.

- `stream_gives_activity_answer_and_branch_point` — из потока читаются занятие, ответ и точка ветки, ошибка объясняется;
- `command_never_bypasses_permissions_and_reading_gets_no_map_tools` — проверки не отключаются, при чтении инструментов карты нет;
- `answer_returns_to_its_chat_session_with_files_and_branch_point` — ответ и файлы приходят в свою сессию;
- `only_the_users_own_message_gets_the_chosen_access` — чужое сообщение получает только чтение;
- `conversation_continues_and_a_task_branches_from_the_last_marked_result` — разговор человека продолжается, а задача другого узла отдельная, начинается от отмеченного результата, а сообщение во время работы остаётся в своём запуске;
- `branch_forks_the_chosen_answer_and_quotes_answers_of_other_models` — ветка идёт от выбранного ответа.

Теги: #Агент #Код #Сессия #Тест

[[Claude Code в чатах.md]]
[[Запуск Claude Code.md]]
