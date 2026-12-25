[[Проверка маршрутов экскурсии Python.md]]

Исходный файл: `.app/voice/test_tour.py`.

Семь unittest-тестов проверяют [[Маршруты экскурсии Python.md]] без сети и аудио.

`sample_objects()` создаёт #Отдел 001 «Маркетинг» и дочерний #Процесс 002 «Таргетированная реклама». Его Результат views содержит Number 1200, unit «просмотров», status «Поступает», connected=true; Запрос пуст.

1. `test_full_route_uses_real_hierarchy_values_and_focus_ids`: kinds шагов `object,object,container,metric`; тексты содержат имя вложенного Процесса, название, «Результат. Показателей: 1.», «Просмотры: 1200 просмотров.». focus metric = 002/result/views.
2. `test_specific_metric_is_a_single_step_and_supports_detail`: build_tour для 002/result/views даёт один шаг; describe_step содержит статус и «есть связи».
3. `test_empty_containers_are_not_narrated`: маршрут Процесса имеет три шага и не содержит отдельный текст «Запрос.» для пустого #Контейнер
4. `test_missing_target_returns_honest_error`: отсутствующий object_id вызывает ValueError с «не найден».
5. `test_overview_covers_every_nested_department_with_its_content`: обзор проходит все вложенные Отделы, называет их содержимое, а Отдел без вложенных Отделов показывает Процессы.
6. `test_processes_depth_names_results_and_skips_metric_steps`: на этой глубине шаги только по объектам, значения Результата звучат внутри них.
7. `test_details_name_links_with_other_objects`: подробный рассказ называет связи с другими объектами.

`sample_objects` также используется тестами агента и Gemini tools, обеспечивая общий эталон иерархии. Проверки описаны, не запускались.

Теги: #Python #Код #Контейнер #Объект #Отдел #Показатель #Процесс #Тест #Экскурсия

[[Маршруты экскурсии Python.md]]
[[Проверка офлайн-команд Поли.md]]
[[Проверка инструментов Gemini.md]]
