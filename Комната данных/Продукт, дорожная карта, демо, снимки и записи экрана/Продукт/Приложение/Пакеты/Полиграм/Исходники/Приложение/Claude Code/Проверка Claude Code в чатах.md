[[Проверка Claude Code в чатах.md]]

Исходный файл: `.app/crates/polygram/src/app/claude/tests.rs`.

- `stream_gives_activity_answer_and_branch_point` — из потока читаются занятие, ответ и точка ветки, ошибка объясняется;
- `command_never_bypasses_permissions_and_keeps_the_agent_in_its_room` — проверки не отключаются, агент видит только свой узел и детей;
- `answer_returns_to_its_chat_session_with_files_and_branch_point` — ответ и файлы приходят в свою сессию;
- `work_started_by_an_outside_helper_only_reads` — работа внешнего помощника только читает;
- `conversation_continues_and_a_task_gets_the_marked_work_as_text` — разговор продолжается, поручение идёт отдельно и получает образец текстом;
- `answers_return_to_the_session_that_gave_the_task` — ответ исполнителя возвращается поручившему;
- `a_lost_session_starts_again_with_the_whole_conversation` — потерянная сессия получает всю переписку;
- `a_marked_step_of_an_old_map_becomes_the_sample` — отметка из старой карты служит образцом;
- `a_person_does_not_wait_for_work_the_agents_started_themselves` — место для человека свободно;
- `a_task_waits_for_the_sleeping_server_or_runs_here_by_choice` — работа ждёт сервер или идёт здесь по выбору;
- `interrupted_work_continues_once_in_its_own_session` — прерванная работа продолжается один раз;
- `an_important_step_waits_for_the_person_and_continues_from_the_same_place` — «Разрешить» и продолжение;
- `autopilot_never_asks_and_belongs_to_one_node` — автопилот;
- `a_chat_without_a_folder_works_in_the_usual_one` — обычная папка;
- `branch_forks_the_chosen_answer_and_quotes_answers_of_other_models` — ветка идёт от выбранного ответа.

Теги: #Агент #Код #Сессия #Тест

[[Claude Code в чатах.md]]
[[Запуск Claude Code.md]]
