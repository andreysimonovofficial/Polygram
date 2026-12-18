[[Инструменты Gemini.md]]

Исходный файл: `.app/voice/gemini_tools.py`.

Модуль объявляет инструменты живой карты и последовательно выполняет их через локальный bridge. Технические ID модель не назначает; разрушительные действия ждут модального подтверждения.

# Схемы

`_tool` создаёт name/description, `behavior=BLOCKING`, parameters OBJECT с properties/required. Общие `_OBJECT_ID`, `_ENTRY_ID`, `_SOURCE_ID` требуют реальные ID из карты/источников. `_SOURCE_FIELDS` описывает name, полный url, get/post, body, none/bearer/header, auth_header/token, manual/interval, refresh_interval_secs, icon. Секрет помечен как непроизносимый.

`declarations()` возвращает независимую глубокую копию `_DECLARATIONS` в одной группе function_declarations.

# 26 инструментов

- `apply_template(template_id=crystal_production)` — создать шаблон без автозапуска.
- `control_execution(object_id,action)` — start/pause_toggle/single_cycle/retry/select_folder.
- `set_enterprise_folder(enterprise_id,path)` — явно переданная папка.
- `configure_model(capability,provider,model,base_url?)` — text/image/video/voice, gemini/litellm только по указанию.
- `get_workspace` — живая карта, значения и связи.
- `get_execution_status(object_id?)` — состояния, ошибки, файлы и подтверждение.
- `get_tour(object_id?,direction?,entry_id?)` — маршрут только по явной экскурсии.
- `create_object(name,kind,parent_id?,at?)` — #Отдел/#Процесс с ID приложения.
- `rename_object(object_id,name)`.
- `move_object(object_id,parent_id?,at?)` — null означает корень.
- `set_object_icon(object_id,icon)`.
- `set_description(object_id,description,entry_id?,direction?)` — для записи обязательны адрес и направление.
- `focus_object(object_id,direction?,entry_id?)` — объект, #Контейнер или #Показатель.
- `delete_objects(object_ids)` — с подтверждением и потомками.
- `add_metric(object_id,name,direction?,kind?,unit?)` — человекочитаемое имя и все MetricKind.
- `update_metric(object_id,entry_id,name?,unit?,value?,required?,fact?,max?)` — ID сохраняется.
- `delete_metric(object_id,entry_id)` — с подтверждением.
- `connect_metrics(from_object/from_entry,to_object/to_entry)` — одинаковый ID, полная передача.
- `disconnect_metrics(...)` — только #Связь.
- `list_sources` — источники, внешние поля и привязки без секретов.
- `get_source(source_id)`.
- `add_source(_SOURCE_FIELDS)` — обязательные name,url.
- `update_source(source_id,fields...,refresh?)`.
- `refresh_source(source_id,discover?)`.
- `bind_source_metric(source_id,external_metric_id,object_id,entry_id)`.
- `delete_source(source_id)` — мягкое отключение после подтверждения.

# GeminiToolExecutor

`__init__` сохраняет bridge/status и allowed set всех declarations.

`execute(name,args)` отклоняет неизвестное имя. Затем state executing, имя печатается. get_tour выполняется локально через `_build_tour`, остальные — `asyncio.to_thread(bridge.call,name,params)`.

Обычный результат оборачивается `{result:...}`. Если dict содержит confirmation_required, вызывается `_wait_for_confirmation`. Любое исключение возвращается `{error:...}` без выброса в Live.

`_build_tour` один раз читает get_workspace и вызывает [[Маршруты экскурсии Python.md]] `build_tour` с object/direction/entry, возвращая steps.

`_wait_for_confirmation` сообщает, что действие ещё не выполнено, затем до 120 секунд каждые 0.25 с асинхронно вызывает get_action_result. Любой status отличный от pending возвращается как результат. По timeout возвращается status pending и запрет сообщать удаление выполненным; фонового применения модуль не инициирует.

Теги: #API #Gemini #MCP #Python #Безопасность #Код #Команда #Модуль #Показатель #Связь #Экскурсия #Контейнер #Отдел #Процесс

[[Локальный MCP-мост Python.md]]
[[Маршруты экскурсии Python.md]]
[[Двунаправленный сеанс Gemini Live.md]]
[[Текстовые поручения Gemini.md]]
[[Подтверждение рискованных действий.md]]
