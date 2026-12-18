[[Маршруты экскурсии Python.md]]

Исходный файл: `.app/voice/tour.py`.

Модуль без сети, #Камера и синтеза речи строит детерминированные шаги по живой карте. Каждый шаг содержит текст и параметры MCP focus_object.

# focus_params и build_tour

`focus_params(step)` возвращает только `object_id`, `direction`, `entry_id`.

`build_tour(objects,object_id=None,direction=None,entry_id=None)` создаёт index по ID и children по parent_id:
- entry_id требует object_id+direction и Process; найденный #Показатель превращается в один metric step, отсутствие — ValueError;
- direction без entry требует Process, валидирует направление и добавляет #Контейнер с его записями;
- object_id выбирает рекурсивный #Отдел, один #Процесс либо ошибку для другого вида;
- без ID обходит корни, чей parent_id отсутствует в index; учитываются только Department/Process.

# Построение шагов

`_append_department` защищается visited от циклов, добавляет object step `Отдел <name>. Процессов: <число прямых>`, затем рекурсивно дочерние Отделы и Процессы в исходном порядке.

`_append_process` добавляет `Процесс <name>. Показателей: <request+result>`, затем непустые Request и Result.

`_append_container` проверяет direction, пропускает пустой список, добавляет container step с числом и metric step для каждой записи.

`_metric_step` содержит kind=metric, object/direction/entry и текст `<name>: <formatted value>`. `_metrics` выбирает requests/results; `_find_metric` ищет стабильный ID; `_require_object` требует именно process; `_validate_direction` принимает только request/result; `_direction_label` возвращает Запрос/Результат.

# Значения

`_metric_value` для Запроса берёт required, для Результата value. `_unwrap_value` понимает None/строку Null, dict kind/value, одноэлементный dict, type/value и скалярный Text.

Пустое → «значение не заполнено»; Binary → да/нет; Duration миллисекунды → `часы:минуты`; float → формат `g`. Добавляется metric.unit, а для Percentage без неё `%`.

# describe_step

Для удалённого объекта/записи возвращает явное сообщение. Для #Показатель добавляет имя, Процесс, значение, status_text и наличие связей. Для #Контейнер перечисляет имена записей. Для #Отдел перечисляет только прямые Процессы. Для #Процесс сообщает числа Запросов и Результатов.

Теги: #MCP #Python #Камера #Код #Контейнер #Модуль #Объект #Отдел #Показатель #Процесс #Экскурсия

[[Экскурсия по производству.md]]
[[Двунаправленный сеанс Gemini Live.md]]
[[Точка входа навигации.md]]
