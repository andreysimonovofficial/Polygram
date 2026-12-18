[[Проверка маршрутов экскурсии Python.md]]

Исходный файл: `.app/voice/test_tour.py`.

Четыре unittest-теста проверяют [[Маршруты экскурсии Python.md]] без сети и аудио.

`sample_objects()` создаёт #Отдел 001 «Маркетинг» и дочерний #Процесс 002 «Таргетированная реклама». Его Результат views содержит Number 1200, unit «просмотров», status «Поступает», connected=true; Запрос пуст.

1. `test_full_route_uses_real_hierarchy_values_and_focus_ids`: kinds шагов `object,object,container,metric`; тексты содержат один прямой Процесс, название, «Результат. Показателей: 1.», «Просмотры: 1200 просмотров.». focus metric = 002/result/views.
2. `test_specific_metric_is_a_single_step_and_supports_detail`: build_tour для 002/result/views даёт один шаг; describe_step содержит статус и «есть связи».
3. `test_empty_containers_are_not_narrated`: маршрут Процесса имеет три шага и не содержит отдельный текст «Запрос.» для пустого #Контейнер
4. `test_missing_target_returns_honest_error`: отсутствующий object_id вызывает ValueError с «не найден».

`sample_objects` также используется тестами агента и Gemini tools, обеспечивая общий эталон иерархии. Проверки описаны, не запускались.

Теги: #Python #Код #Контейнер #Объект #Отдел #Показатель #Процесс #Тест #Экскурсия

[[Маршруты экскурсии Python.md]]
[[Проверка офлайн-команд Поли.md]]
[[Проверка инструментов Gemini.md]]
