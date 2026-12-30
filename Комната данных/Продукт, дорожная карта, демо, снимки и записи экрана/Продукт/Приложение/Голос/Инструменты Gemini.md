[[Инструменты Gemini.md]]

Исходный файл: `.app/voice/gemini_tools.py`.

Модуль объявляет инструменты живой карты и последовательно выполняет их через локальный bridge. Технические ID модель не назначает; разрушительные действия ждут модального подтверждения.

# Схемы

`_tool` создаёт name/description, `behavior=BLOCKING`, parameters OBJECT с properties/required. Общие `_OBJECT_ID`, `_ENTRY_ID`, `_SOURCE_ID` требуют реальные ID из карты/источников. `_SOURCE_FIELDS` описывает name, полный url, get/post, body, none/bearer/header, auth_header/token, manual/interval, refresh_interval_secs, icon. Режимы авторизации: none, bearer, header, query, oauth2_refresh; для них есть `auth_query`, `oauth_client_id`, `oauth_scope`. Сам секрет не передаётся: вместо него используется `auth_secret_ref` — ссылка от `request_secret`.

`declarations()` возвращает независимую глубокую копию `_DECLARATIONS` в одной группе function_declarations.

# Инструменты

- `save_skill(name,description,instructions)` — навык библиотеки; `remember(add?,forget?)` — память узла, у Поли её нет: [[Навыки и память агентов.md]].
- `connect_service(name,object_id?,entry_id?)` — только Поли, открывает окно и ищет способ: [[Подключение сервиса по названию.md]].
- `list_tools(object_id)`, `offer_tools(object_id,plugins?,skills_on?,skills_off?)` — только Поли, набор выдаёт человек: [[Инструменты агентов.md]].
- `find_notes(query?,object_id?)`, `read_note(note_id?,title?)`, `write_note(text,note_id?,title?,object_id?,append?)`, `delete_note(note_id?,title?)` — [[Заметки.md]] пользователя и узлов.
- `create_image(prompt,input_path,name)` — создать или изменить изображение; инструмент ждёт готовый файл.
- `control_execution(object_id,action)` — start/pause/resume.
- `configure_model(capability,provider,model,base_url?)` — text/image/video/voice, gemini/litellm только по указанию.
- `configure_node(object_id,entity?,model?,accepts_calls?)` — назначить исполнителя (claude — агент Claude, agent — быстрый агент для разговора, me — пользователь, human — другой человек, department — Отдел сам выполняет свой Процесс), собственную модель и приём звонков; пустая модель возвращает наследование.
- `configure_node_models(department_model?,process_model?)` — модели по умолчанию для Отделов и Процессов.
- `mark_result(object_id,values?)` — отметить последний проверенный ответ Процесса результатом со значениями показателей.
- `ask_agent(task)` — отдать сложное дело: [[Помощник Поли.md]]. Есть только у Поли.
- `call_node(object_id,question)` — после согласия человека соединить его голосом с Отделом или Процессом. Есть только у Поли.
- `send_message(target_id,text,event_id?)` — поручить дело Отделу или Процессу. Поли пишет любому узлу, агент узла — разрешённым соседям; ответ возвращается сам.
- `get_workspace` — обзор живой карты, а с `object_id` или `query` — подробно нужное ([[Санитизированное состояние MCP.md]]).
- `get_execution_status(object_id?)` — состояния, ошибки, файлы и подтверждение.
- `get_tour(object_id?,direction?,entry_id?,depth?)` — начать экскурсию по явной просьбе: подсвечивает первый объект и возвращает его текст.
- `next_tour_step` — следующий объект экскурсии: ждёт конца речи, переносит подсветку, возвращает текст.
- `get_tour_details` — подробности о текущем объекте без сдвига маршрута.
- `create_object(name,kind,icon,description,parent_id?,at?,entity?)` — #Отдел/#Процесс с ID приложения; #Иконка и описание обязательны. Исполнитель не назван — работает агент, а Процесс внутри его Отдела выполняет Отдел.
- `rename_object(object_id,name)`.
- `move_object(object_id,parent_id?,at?)` — null означает корень.
- `arrange_objects` — расставить несколько объектов одним действием, без наложений.
- `set_object_icon(object_id,icon)`.
- `set_description(object_id,description,entry_id?,direction?)` — для записи обязательны адрес и направление.
- `focus_object(object_id,direction?,entry_id?)` — объект, #Контейнер или #Показатель.
- `delete_objects(object_ids)` — с подтверждением и потомками.
- `add_metric(object_id,name,description,direction?,kind?,unit?)` — человекочитаемое имя, обязательное описание и все MetricKind.
- `update_metric(object_id,entry_id,name?,unit?,kind?,value?,required?,fact?,max?,formula?,clear?)` — ID и непереданные поля сохраняются, `kind` меняет тип, `formula` работает и в Запросе, очистка только через `clear`.
- `delete_metric(object_id,entry_id)` — с подтверждением.
- `connect_metrics(from_object/from_entry,to_object/to_entry)` — названия могут отличаться, тип и единица совпадают; дальше это одно число.
- `disconnect_metrics(...)` — только #Связь.
- `list_sources` — подключения API, внешние поля и привязки без секретов.
- `get_source(source_id)`.
- `authorize_source(source_id)` — открыть браузер для входа через Google.
- `get_google_oauth_status(source_id)` — результат входа и список ресурсов GA4.
- `request_secret(title)` — показать защищённую форму ввода; возвращается только ссылка на сохранённый секрет.
- `add_source(_SOURCE_FIELDS)` — обязательные name,url; только адреса, которые отдают JSON для чтения.
- `update_source(source_id,fields...,refresh?)`.
- `refresh_source(source_id,discover?)`.
- `bind_source_metric(source_id,external_metric_id,object_id,entry_id)`.
- `delete_source(source_id)` — мягкое отключение после подтверждения.

# Проверка исхода

`is_successful_creation(name,response)` истинно для create_object/add_metric с подтверждённым `saved=true`. `has_tool_error(response)` находит ключ `error`. По ним голос и текст решают, можно ли ответить коротким «Готово.».

# GeminiToolExecutor

`__init__` сохраняет bridge/status, allowed set всех declarations, `source_node_id` (по умолчанию `agent-poly`) и `hop`.

`execute(name,args)` отклоняет неизвестное имя. Затем state executing, имя печатается. Для send_message приложение само подставляет `source_id` и `hop+1`, для mark_result — `source_id`, для request_secret — `target_id`: модель не может подменить отправителя. Экскурсия выполняется локально, остальные — `asyncio.to_thread(bridge.call,name,params)`.

Обычный результат оборачивается `{result:...}`. Если dict содержит confirmation_required, вызывается `_wait_for_confirmation`. Любое исключение возвращается `{error:...}` без выброса в Live.

`_start_tour` один раз читает get_workspace, строит маршрут через [[Маршруты экскурсии Python.md]] `build_tour` (глубина по умолчанию `processes`) и сразу показывает первый шаг.

`_show_tour_step` одним вызовом подсвечивает объект и возвращает его текст, номер шага, общее число и `last`: подсветка и рассказ всегда об одном объекте. Удалённый объект пропускается, в конце приходит `finished`. `_tour_details` заново читает карту и возвращает `describe_step` о текущем объекте.

Перед инструментами экскурсии и focus_object исполнитель ждёт конца речи (`speech_finished`). Если человек перебил, подсветка не меняется, а модель получает `interrupted`.

`_wait_for_confirmation` показывает сообщение запроса либо общее «Нужно ваше подтверждение…», затем до 120 секунд каждые 0.25 с асинхронно вызывает get_action_result. Любой status отличный от pending возвращается как результат. По timeout возвращается status pending и запрет сообщать удаление выполненным; фонового применения модуль не инициирует.

Теги: #API #Gemini #MCP #Python #Безопасность #Иконка #Код #Команда #Модуль #Показатель #Связь #Экскурсия #Контейнер #Отдел #Процесс

[[Локальный MCP-мост Python.md]]
[[Маршруты экскурсии Python.md]]
[[Двунаправленный сеанс Gemini Live.md]]
[[Текстовые поручения Gemini.md]]
[[Подтверждение рискованных действий.md]]
[[Агенты узлов.md]]
[[Авторизация Google OAuth.md]]
