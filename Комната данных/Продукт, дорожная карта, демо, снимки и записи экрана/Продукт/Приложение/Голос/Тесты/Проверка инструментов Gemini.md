[[Проверка инструментов Gemini.md]]

Исходный файл: `.app/voice/test_gemini_tools.py`.

Шесть тестов проверяют ограниченный набор [[Инструменты Gemini.md]] без сети.

FakeBridge возвращает ID и params, add_metric бросает process not found. WorkspaceBridge добавляет sample objects, ConfirmationBridge сначала pending, затем completed.

1. `test_declared_tool_is_executed_through_local_bridge`: create_object передаётся ровно один раз с исходными name/kind и возвращает process-1.
2. `test_set_description_is_forwarded_with_direction`: object/entry/direction/description передаются без потерь.
3. `test_unknown_tool_and_bridge_error_are_returned_to_model`: delete_everything отклоняется как неразрешённый, add_metric возвращает process not found; bridge вызван только для разрешённого.
4. `test_confirmation_returns_only_actual_user_outcome`: delete_objects делает два poll и возвращает только фактический completed/deleted=true.
5. `test_tour_route_and_detailed_focus_share_the_live_workspace`: get_tour читает workspace и строит три шага Process; focus_object затем получает 002/result/views.
6. `test_declarations_are_blocking_and_cannot_mutate_global_schema`: все behavior BLOCKING; create/add не имеют технического id; присутствуют move/focus/get_tour/bind/set_description/template/control; connect не имеет throughput; required и enum set_description точны; изменение возвращённой копии не меняет глобальную схему.

Теги: #API #Gemini #MCP #Python #Безопасность #Код #Тест #Экскурсия

[[Инструменты Gemini.md]]
[[Подтверждение рискованных действий.md]]
[[Проверка маршрутов экскурсии Python.md]]
