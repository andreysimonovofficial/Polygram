[[Инструменты Gemini.md]]

Исходный файл: `.app/voice/gemini_tools.py`.

Модуль объявляет инструменты живой карты и последовательно выполняет их через локальный bridge. Технические ID модель не назначает; разрушительные действия ждут модального подтверждения.

# Схемы

`_tool` создаёт name/description, `behavior=BLOCKING`, parameters OBJECT с properties/required. Общие `_OBJECT_ID`, `_ENTRY_ID`, `_SOURCE_ID` требуют реальные ID из карты/источников. `_SOURCE_FIELDS` описывает name, полный url, get/post, body, none/bearer/header, auth_header/token, manual/interval, refresh_interval_secs, icon. Режимы авторизации: none, bearer, header, query, oauth2_refresh; для них есть `auth_query`, `oauth_client_id`, `oauth_scope`. Сам секрет не передаётся: вместо него используется `auth_secret_ref` — ссылка от `request_secret`.

`declarations()` возвращает независимую глубокую копию `_DECLARATIONS` в одной группе function_declarations.

# 33 инструмента

- `fix_task(title,text,append?,goal?,result?,constraints?)` — запись задачи в общий чеклист словами пользователя.
- `apply_template(template_id=crystal_production)` — создать шаблон без автозапуска.
- `control_execution(object_id,action)` — start/pause_toggle/single_cycle/retry/select_folder.
- `set_enterprise_folder(enterprise_id,path)` — явно переданная папка.
- `configure_model(capability,provider,model,base_url?)` — text/image/video/voice, gemini/litellm только по указанию.
- `configure_node(object_id,entity?,model?)` — назначить узлу Агента или Человека и собственную модель; пустая модель возвращает наследование.
- `configure_node_models(department_model?,process_model?,context_messages?)` — модели по умолчанию для Отделов и Процессов и число сообщений контекста (1–200).
- `send_message(target_id,text,event_id?)` — передать текст в разрешённый чат другого узла.
- `get_workspace` — живая карта, значения и связи.
- `get_execution_status(object_id?)` — состояния, ошибки, файлы и подтверждение.
- `get_tour(object_id?,direction?,entry_id?)` — маршрут только по явной экскурсии.
- `create_object(name,kind,icon,description,parent_id?,at?)` — #Отдел/#Процесс с ID приложения; #Иконка и описание обязательны.
- `rename_object(object_id,name)`.
- `move_object(object_id,parent_id?,at?)` — null означает корень.
- `set_object_icon(object_id,icon)`.
- `set_description(object_id,description,entry_id?,direction?)` — для записи обязательны адрес и направление.
- `focus_object(object_id,direction?,entry_id?)` — объект, #Контейнер или #Показатель.
- `delete_objects(object_ids)` — с подтверждением и потомками.
- `add_metric(object_id,name,description,direction?,kind?,unit?)` — человекочитаемое имя, обязательное описание и все MetricKind.
- `update_metric(object_id,entry_id,name?,unit?,value?,required?,fact?,max?)` — ID сохраняется.
- `delete_metric(object_id,entry_id)` — с подтверждением.
- `connect_metrics(from_object/from_entry,to_object/to_entry)` — одинаковый ID, полная передача.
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

`execute(name,args)` отклоняет неизвестное имя. Затем state executing, имя печатается. Для send_message приложение само подставляет `source_id` и `hop+1`, для request_secret — `target_id`: модель не может подменить отправителя. get_tour выполняется локально через `_build_tour`, остальные — `asyncio.to_thread(bridge.call,name,params)`.

Обычный результат оборачивается `{result:...}`. Если dict содержит confirmation_required, вызывается `_wait_for_confirmation`. Любое исключение возвращается `{error:...}` без выброса в Live.

`_build_tour` один раз читает get_workspace и вызывает [[Маршруты экскурсии Python.md]] `build_tour` с object/direction/entry, возвращая steps.

`_wait_for_confirmation` показывает сообщение запроса либо общее «Нужно ваше подтверждение…», затем до 120 секунд каждые 0.25 с асинхронно вызывает get_action_result. Любой status отличный от pending возвращается как результат. По timeout возвращается status pending и запрет сообщать удаление выполненным; фонового применения модуль не инициирует.

Теги: #API #Gemini #MCP #Python #Безопасность #Иконка #Код #Команда #Модуль #Показатель #Связь #Экскурсия #Контейнер #Отдел #Процесс

[[Локальный MCP-мост Python.md]]
[[Маршруты экскурсии Python.md]]
[[Двунаправленный сеанс Gemini Live.md]]
[[Текстовые поручения Gemini.md]]
[[Подтверждение рискованных действий.md]]
[[Агенты узлов.md]]
[[Авторизация Google OAuth.md]]
