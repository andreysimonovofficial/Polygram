[[Проверка инструментов Gemini.md]]

Исходный файл: `.app/voice/test_gemini_tools.py`.

Девять тестов проверяют ограниченный набор [[Инструменты Gemini.md]] без сети.

FakeBridge возвращает ID и params, add_metric бросает process not found. WorkspaceBridge добавляет sample objects, ConfirmationBridge сначала pending, затем completed; SecretBridge так же эмулирует защищённый ввод секрета.

1. `test_declared_tool_is_executed_through_local_bridge`: create_object передаётся ровно один раз с исходными name/kind/icon/description и возвращает process-1.
2. `test_set_description_is_forwarded_with_direction`: object/entry/direction/description передаются без потерь.
3. `test_unknown_tool_and_bridge_error_are_returned_to_model`: delete_everything отклоняется как неразрешённый, add_metric возвращает process not found; bridge вызван только для разрешённого.
4. `test_confirmation_returns_only_actual_user_outcome`: delete_objects делает два poll и возвращает только фактический completed/deleted=true.
5. `test_tour_route_and_detailed_focus_share_the_live_workspace`: get_tour читает workspace, сразу подсвечивает первый из трёх шагов; next_tour_step доводит до показателя views, get_tour_details рассказывает о нём подробно, после последнего шага приходит finished.
6. `test_declarations_are_blocking_and_cannot_mutate_global_schema`: все behavior BLOCKING; create/add не имеют технического id; присутствуют move/focus/get_tour/bind/set_description/template/control; connect не имеет throughput; required и enum set_description точны; изменение возвращённой копии не меняет глобальную схему. Обязательны icon и description у create_object и description у add_metric; `auth_token` в add_source отсутствует, есть `auth_secret_ref` и режим oauth2_refresh; первым объявлен find_notes.
7. `test_secret_request_waits_for_form_and_returns_only_reference`: request_secret получает `target_id=agent-poly`, ждёт форму и возвращает только ссылку на секрет.
8. `test_highlight_waits_for_speech_and_stays_when_interrupted`: подсветка переходит дальше только после конца речи, при перебивании остаётся на месте.
9. `test_tour_step_needs_a_started_tour`: шаг без начатой экскурсии возвращает понятную ошибку.

Теги: #API #Gemini #MCP #Python #Безопасность #Код #Тест #Экскурсия

[[Инструменты Gemini.md]]
[[Подтверждение рискованных действий.md]]
[[Проверка маршрутов экскурсии Python.md]]
