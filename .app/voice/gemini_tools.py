"""Инструменты живой карты для Gemini Live.

Gemini не назначает технические ID. Разрушительные операции возвращают запрос
подтверждения; посредник ждёт решения пользователя и возвращает фактический исход.
"""

import asyncio
import copy
import time

from tour import DEPTHS, build_tour, describe_step, focus_params


def _tool(name, description, properties=None, required=None):
    return {
        "name": name,
        "description": description,
        "behavior": "BLOCKING",
        "parameters": {
            "type": "OBJECT",
            "properties": properties or {},
            "required": required or [],
        },
    }


_OBJECT_ID = {"object_id": {"type": "STRING", "description": "ID из get_workspace; не придумывать."}}
_ENTRY_ID = {"entry_id": {"type": "STRING", "description": "Стабильный ID записи из get_workspace."}}
_SOURCE_ID = {"source_id": {"type": "STRING", "description": "ID подключения API из list_sources."}}
_SOURCE_FIELDS = {
    "name": {"type": "STRING"},
    "url": {"type": "STRING", "description": "HTTP/JSON URL без секретов и ключей в query-параметрах."},
    "method": {"type": "STRING", "enum": ["get", "post"]},
    "body": {"type": "STRING", "description": "JSON-тело POST строкой."},
    "auth_mode": {
        "type": "STRING",
        "enum": ["none", "bearer", "header", "query", "oauth2_refresh"],
        "description": "API key используй с query/header. Для Google OAuth используй oauth2_refresh, OAuth client ID и отдельное согласие через authorize_source; refresh token Поли сохранит сама.",
    },
    "auth_header": {"type": "STRING"},
    "auth_query": {"type": "STRING", "description": "Имя query-параметра для режима query, например key."},
    "oauth_client_id": {"type": "STRING", "description": "OAuth client ID; не секрет."},
    "oauth_scope": {"type": "STRING", "description": "OAuth scope, например https://www.googleapis.com/auth/analytics.readonly."},
    "auth_secret_ref": {"type": "STRING", "description": "Ссылка, возвращённая инструментом request_secret; не секрет."},
    "refresh_mode": {"type": "STRING", "enum": ["manual", "interval"]},
    "refresh_interval_secs": {"type": "INTEGER"},
    "icon": {"type": "STRING"},
}

_PLACES = ["start", "create_process", "backups", "autopilot", "access", "key", "devices"]
_SETTINGS = [
    "map_background", "old_lines", "call_key", "node_voice", "accepts_calls", "user_name", "autostart",
    "auto_update", "model", "voice_mode", "executor", "workplace", "internet_backups",
]

_DECLARATIONS = [
    _tool(
        "find_notes",
        "Найти заметки по названию и тексту. Без query — недавно изменённые, с object_id — только этого узла, user-me — пользователя.",
        {"query": {"type": "STRING"}, "object_id": {"type": "STRING"}},
    ),
    _tool(
        "read_note",
        "Прочитать заметку целиком по note_id из find_notes или по названию.",
        {"note_id": {"type": "STRING"}, "title": {"type": "STRING"}},
    ),
    _tool(
        "write_note",
        "Создать заметку или изменить её по note_id. Пиши всегда одинаково: сразу суть, без повтора названия; абзацы и разделы (## Раздел) через одну пустую строку; списки через «- » без пустых строк между пунктами. Ссылка на другую заметку: [[Название]]. Дату ставь отметкой: [@29 декабря](polygram:date/2026-12-29), несколько дней — [@28–30 декабря](polygram:date/2026-12-28..2026-12-30). append=true дописывает в конец.",
        {
            "note_id": {"type": "STRING"},
            "title": {"type": "STRING", "description": "Название новой заметки."},
            "text": {"type": "STRING", "description": "Полный текст или дополнение при append=true."},
            "object_id": {"type": "STRING", "description": "Чья новая заметка; пусто — пользователя."},
            "append": {"type": "BOOLEAN"},
        },
        ["text"],
    ),
    _tool(
        "remember",
        "Дополнить свою память короткими фактами для следующих задач и убрать устаревшие. Человек видит её как заметку «Память».",
        {"add": {"type": "ARRAY", "items": {"type": "STRING"}, "description": "Новые факты: одна строка — один факт."}, "forget": {"type": "ARRAY", "items": {"type": "STRING"}, "description": "Устаревшие строки памяти, дословно."}},
    ),
    _tool(
        "save_skill",
        "Оформить удачный способ работы навыком общей библиотеки или исправить свой навык с тем же названием. Только когда работа удалась и такая же повторится.",
        {
            "name": {"type": "STRING"},
            "description": {"type": "STRING", "description": "Одно-два предложения: что даёт навык и в какой задаче он нужен."},
            "instructions": {"type": "STRING", "description": "Инструкция в Markdown: шаги, как проверить готовое, частые ошибки."},
        },
        ["name", "description", "instructions"],
    ),
    _tool(
        "list_tools",
        "Какие плагины (почта, соцсети, календарь) и навыки можно выдать агенту и что ему уже выдано. Вызывай перед offer_tools.",
        {"object_id": {"type": "STRING", "description": "Отдел или Процесс; agent-poly — сама Поли."}},
        ["object_id"],
    ),
    _tool(
        "offer_tools",
        "Предложить агенту набор плагинов и навыков под его работу: только нужное, по возможности read. Набор появится карточкой в чате, выдаёт его человек кнопкой «Выдать»: пока waits_for_person=true, не говори, что выдано. Неназванное остаётся как было.",
        {
            "object_id": {"type": "STRING"},
            "plugins": {"type": "ARRAY", "items": {"type": "OBJECT", "properties": {
                "name": {"type": "STRING"},
                "tools": {"type": "STRING", "enum": ["all", "read", "none"]},
                "only": {"type": "ARRAY", "items": {"type": "STRING"}, "description": "Отдельные инструменты вместо tools."},
            }, "required": ["name"]}},
            "skills_on": {"type": "ARRAY", "items": {"type": "STRING"}},
            "skills_off": {"type": "ARRAY", "items": {"type": "STRING"}},
        },
        ["object_id"],
    ),
    _tool(
        "delete_note",
        "Удалить одну заметку, только по прямой просьбе человека. Если подходит несколько, сначала уточни. Человек вернёт её из списка удалённых заметок.",
        {"note_id": {"type": "STRING"}, "title": {"type": "STRING"}},
    ),
    _tool(
        "control_execution",
        "Начать работу Процесса сейчас (start), поставить на паузу (pause) или продолжить (resume). Сам Процесс начинает, как только все показатели его Запроса удовлетворены; для работы по времени добавь в Запрос показатель kind=repeat.",
        {**_OBJECT_ID, "action": {"type": "STRING", "enum": ["start", "pause", "resume"]}},
        ["object_id", "action"],
    ),
    _tool(
        "create_image",
        "Создать изображение по описанию или изменить готовое (input_path) из папки агента. Возвращает путь к готовому файлу.",
        {"prompt": {"type": "STRING"}, "input_path": {"type": "STRING"}, "name": {"type": "STRING", "description": "Короткое имя файла."}},
        ["prompt"],
    ),
    _tool(
        "show_place",
        "Подсветить человеку нужную кнопку в самом Polygram, когда он спрашивает, где что находится или как что-то сделать. Нажимает человек сам, следующая кнопка подсветится после его нажатия. place: start — подключить Поли и исполнителей, create_process — создать Процесс, backups — резервные копии, autopilot — автопилот, access — что разрешено агенту, key — поле для ключа, devices — устройства или любая настройка из change_setting. Для autopilot, access и настроек узла нужен object_id.",
        {"place": {"type": "STRING", "enum": _PLACES + _SETTINGS}, "object_id": {"type": "STRING", "description": "ID из get_workspace; agent-poly — сама Поли."}},
        ["place"],
    ),
    _tool(
        "change_setting",
        "Поменять настройку Polygram по прямой просьбе человека. Простое меняется сразу, важное ждёт его кнопку «Да» в чате: пока waits_for_person=true, не говори, что сделано. "
        "map_background — lighter, darker, точный цвет #1a1a1a или default; old_lines — on/off; call_key — ctrl, alt, shift, win или off; node_voice — имя голоса (object_id); accepts_calls — on/off (object_id); user_name — как обращаться к человеку; "
        "autostart, auto_update, internet_backups — on/off; model — gemini:название или litellm:название, object_id — узел, departments, processes, text, image, video, voice; voice_mode — gemini или local; "
        "executor — me, human, agent или claude (object_id); workplace — here или server. Автопилот, доступы, ключи и вход меняет только человек: для них show_place.",
        {"setting": {"type": "STRING", "enum": _SETTINGS}, "value": {"type": "STRING"}, "object_id": {"type": "STRING", "description": "Чья настройка, если она не общая."}},
        ["setting", "value"],
    ),
    _tool(
        "configure_model",
        "Изменить провайдера/модель только по явному указанию пользователя для text, image, video или voice. Не выбирать и не предлагать модель самостоятельно: это будущее поведение Поли.",
        {"capability": {"type": "STRING", "enum": ["text", "image", "video", "voice"]}, "provider": {"type": "STRING", "enum": ["gemini", "litellm"]}, "model": {"type": "STRING"}, "base_url": {"type": "STRING"}},
        ["capability", "provider", "model"],
    ),
    _tool(
        "configure_node",
        "По явному указанию пользователя назначить Отделу/Процессу исполнителя (me — пользователь, agent — агент, human — другой человек, department — отдел сам выполняет свой Процесс) и собственную модель. Пустая model восстанавливает наследование; префикс gemini: или litellm: выбирает провайдера.",
        {**_OBJECT_ID, "entity": {"type": "STRING", "enum": ["me", "agent", "human", "department"]}, "model": {"type": "STRING"}, "accepts_calls": {"type": "BOOLEAN", "description": "false — узел не принимает голосовые звонки."}},
        ["object_id"],
    ),
    _tool(
        "configure_node_models",
        "Настроить наследование моделей для всех Отделов/Процессов. Пустые строки означают наследование приложения.",
        {"department_model": {"type": "STRING"}, "process_model": {"type": "STRING"}},
    ),
    _tool(
        "mark_result",
        "Отметить последний проверенный ответ Процесса результатом и записать значения его показателей Результата. В ответе должна быть ссылка или готовый файл, либо показатель присылает сервис. Без автопилота результат ждёт, пока человек нажмёт «Принять», и до этого показатели не меняются. Процесс отмечает свой ответ, Отдел — ответы Процессов внутри него, Поли — любые. Значение «5» заменяет факт, «+2» прибавляет.",
        {**_OBJECT_ID, "values": {"type": "ARRAY", "items": {"type": "OBJECT", "properties": {"entry_id": {"type": "STRING"}, "value": {"type": "STRING"}}, "required": ["entry_id", "value"]}}},
        ["object_id"],
    ),
    _tool(
        "send_message",
        "Поручить дело Отделу или Процессу: он возьмётся сразу, а ответ сам вернётся в этот разговор, ждать его не нужно. Поли пишет любому узлу карты. Агент узла пишет своему ребёнку, родителю или потребителю своего Результата. В text передай всё, что нужно для работы: цель, условия и слова человека. reply_queued=false означает, что отвечать будет человек или исполнитель не готов: причина в reply_error.",
        {"target_id": {"type": "STRING"}, "text": {"type": "STRING"}, "event_id": {"type": "STRING"}},
        ["target_id", "text"],
    ),
    _tool(
        "ask_agent",
        "Отдать сложное дело своему помощнику на Claude: обдумать, сравнить варианты, написать длинный текст или план, найти свежее в интернете, разобрать много заметок. Он только читает и думает. Разговор продолжается, ответ придёт сам. Если дело относится к работе Отдела или Процесса на карте, вместо этого вызови send_message с его id.",
        {"task": {"type": "STRING", "description": "Дело целиком: что нужно, условия и какой ответ ждёт человек."}},
        ["task"],
    ),
    _tool(
        "get_workspace",
        "Прочитать живую карту. Без параметров — обзор: иерархия, статусы; большая карта показана кратко. С object_id — узел подробно вместе со всем внутри: показатели, значения, связи. С query — поиск по номеру, названию, описанию и показателям. Подробности читай только у нужных узлов.",
        {
            "object_id": {"type": "STRING", "description": "Отдел или Процесс."},
            "query": {"type": "STRING", "description": "Слова из названия, описания или показателя, либо номер."},
        },
    ),
    _tool(
        "get_execution_status",
        "Проверить работу Процессов: что идёт, чего ждёт Запрос и чем закончился последний запуск. Перед любым утверждением об успехе вызови этот инструмент.",
        {"object_id": {"type": "STRING"}},
    ),
    _tool(
        "get_tour",
        "Только по явной просьбе об экскурсии: начать её по всей карте, объекту, контейнеру или показателю. Инструмент сам подсвечивает первый объект и возвращает его текст.",
        {
            "object_id": {"type": "STRING", "nullable": True},
            "direction": {"type": "STRING", "enum": ["request", "result"], "nullable": True},
            "entry_id": {"type": "STRING", "nullable": True},
            "depth": {
                "type": "STRING",
                "enum": list(DEPTHS),
                "description": "overview — отделы, processes — отделы и процессы, full — ещё и все показатели.",
            },
        },
    ),
    _tool(
        "next_tour_step",
        "Следующий объект экскурсии. Инструмент дожидается конца речи, переносит подсветку и возвращает текст нового объекта. Вызывать после рассказа о текущем.",
    ),
    _tool(
        "get_tour_details",
        "Подробности о текущем объекте экскурсии: описание, содержимое, показатели, статусы и связи. Подсветка остаётся на нём. Маршрут не сдвигается.",
    ),
    _tool(
        "create_object",
        "Создать Отдел или Процесс. Обязательно передавать имя подходящей Lucide-иконки и краткое описание. Выбирать по названию объекта, полному запросу и родительскому Отделу; например, маркетинг — megaphone, продажи — shopping-cart, добыча — pickaxe, упаковка — package, склад — warehouse. ID назначает приложение; не передавать технический id.",
        {
            "name": {"type": "STRING"},
            "kind": {"type": "STRING", "enum": ["department", "process"]},
            "parent_id": {"type": "STRING", "nullable": True},
            "at": {"type": "ARRAY", "items": {"type": "INTEGER"}},
            "icon": {"type": "STRING", "description": "Имя наиболее подходящей Lucide-иконки в kebab-case; не использовать folder/play, если есть иконка по смыслу."},
            "description": {"type": "STRING", "description": "Инструкция агенту Отдела или Процесса на русском: за что отвечает, как работает, что считать готовым, чего не делать."},
            "entity": {"type": "STRING", "enum": ["me", "agent", "human", "department"], "description": "Исполнитель. По умолчанию me — пользователь; department — отдел parent_id сам выполняет этот Процесс. Передавать, только если человек явно назвал исполнителя."},
        },
        ["name", "kind", "icon", "description"],
    ),
    _tool("rename_object", "Переименовать существующий Отдел или Процесс.", {**_OBJECT_ID, "name": {"type": "STRING"}}, ["object_id", "name"]),
    _tool(
        "move_object",
        "Переместить существующий объект в Отдел или на корневой уровень. Для корня parent_id=null.",
        {**_OBJECT_ID, "parent_id": {"type": "STRING", "nullable": True}, "at": {"type": "ARRAY", "items": {"type": "INTEGER"}}},
        ["object_id"],
    ),
    _tool("set_object_icon", "Установить или очистить иконку обложки объекта.", {**_OBJECT_ID, "icon": {"type": "STRING"}}, ["object_id", "icon"]),
    _tool(
        "set_description",
        "Прочитать через get_workspace и установить описание Отдела, Процесса или конкретного Показателя. "
        "Описание Отдела и Процесса — инструкция его агенту: за что отвечает, как работает, что считать готовым, чего не делать. "
        "Описание Показателя — как выглядит готово, со ссылками и путями к примерам. Для Показателя обязательны entry_id и direction.",
        {
            **_OBJECT_ID,
            "entry_id": {"type": "STRING", "nullable": True},
            "direction": {"type": "STRING", "enum": ["request", "result"], "nullable": True},
            "description": {"type": "STRING", "description": "Пустая строка очищает описание."},
        },
        ["object_id", "description"],
    ),
    _tool(
        "focus_object",
        "Выделить и плавно центрировать объект. Для контейнера добавь direction, для показателя — direction и entry_id из карты или шага экскурсии.",
        {
            **_OBJECT_ID,
            "direction": {"type": "STRING", "enum": ["request", "result"], "nullable": True},
            "entry_id": {"type": "STRING", "nullable": True},
        },
        ["object_id"],
    ),
    _tool(
        "delete_objects",
        "Удалить один или несколько объектов с потомками. Требует модального подтверждения пользователя.",
        {"object_ids": {"type": "ARRAY", "items": {"type": "STRING"}}},
        ["object_ids"],
    ),
    _tool(
        "add_metric",
        "Добавить показатель с указанным человекочитаемым названием и обязательным кратким описанием его смысла в Запрос или Результат Процесса. Описание учитывает название показателя, Процесс, направление и полный запрос пользователя.",
        {
            **_OBJECT_ID,
            "name": {"type": "STRING", "description": "Именно отображаемое название, например Просмотры."},
            "direction": {"type": "STRING", "enum": ["request", "result"], "description": "По умолчанию result."},
            "kind": {"type": "STRING", "enum": ["number", "percentage", "text", "binary", "date", "duration", "deadline", "repeat"], "description": "repeat — регулярный запуск, только в Запросе; правило задаёт update_metric в required словами: «каждый день в 09:00», «пн, ср в 10:30», «каждые 3 ч». Деньги, штуки и часы — это number с единицей в unit."},
            "unit": {"type": "STRING", "description": "Единица измерения: $, €, ₴, шт, кг, ч или своя."},
            "description": {"type": "STRING", "description": "Кратко объясняет, что измеряет показатель и какую роль играет в Запросе или Результате."},
        },
        ["object_id", "name", "description"],
    ),
    _tool(
        "update_metric",
        "Изменить название, единицу или значения конкретного показателя; ID, привязки и непереданные поля сохраняются. Очистка значения — через clear.",
        {
            **_OBJECT_ID,
            **_ENTRY_ID,
            "name": {"type": "STRING"},
            "unit": {"type": "STRING"},
            "value": {},
            "required": {},
            "fact": {},
            "max": {},
            "formula": {"type": "STRING", "description": "Результат по формуле из показателей этого же Процесса: «Комментарии / Просмотры * 100». Пустая строка убирает формулу."},
            "clear": {"type": "ARRAY", "items": {"type": "STRING", "enum": ["value", "required", "fact", "max"]}},
        },
        ["object_id", "entry_id"],
    ),
    _tool("delete_metric", "Удалить конкретный показатель и его связи после подтверждения.", {**_OBJECT_ID, **_ENTRY_ID}, ["object_id", "entry_id"]),
    _tool(
        "connect_metrics",
        "Связать Результат одного Процесса с Запросом другого только при одинаковом ID (имени) Показателя. Передача всегда полная.",
        {
            "from_object": {"type": "STRING"}, "from_entry": {"type": "STRING"},
            "to_object": {"type": "STRING"}, "to_entry": {"type": "STRING"},
        },
        ["from_object", "from_entry", "to_object", "to_entry"],
    ),
    _tool(
        "disconnect_metrics",
        "Удалить связь между показателями, не удаляя сами показатели.",
        {
            "from_object": {"type": "STRING"}, "from_entry": {"type": "STRING"},
            "to_object": {"type": "STRING"}, "to_entry": {"type": "STRING"},
        },
        ["from_object", "from_entry", "to_object", "to_entry"],
    ),
    _tool("list_sources", "Найти подключения API по URL и прочитать доступные внешние поля и привязки без секретов."),
    _tool("get_source", "Прочитать одно подключение API и его внешние показатели без секрета.", _SOURCE_ID, ["source_id"]),
    _tool(
        "authorize_source",
        "Открыть системный браузер для OAuth 2.0 PKCE. Пользователь сам подтверждает Google-доступ; refresh token Polygram сохранит в Credential Manager. Если Google явно вернул ошибку об отсутствующем client_secret, запроси его только через request_secret, передай auth_secret_ref в update_source и повтори авторизацию.",
        _SOURCE_ID,
        ["source_id"],
    ),
    _tool(
        "get_google_oauth_status",
        "Проверить завершение Google OAuth и получить список доступных GA4 ресурсов без токенов. При ошибке об отсутствующем client_secret запроси его только защищённой формой request_secret; никогда не проси вставлять секрет в чат. Если найдено несколько ресурсов, выбери подходящий по названию и запросу пользователя; при неоднозначности спроси.",
        _SOURCE_ID,
        ["source_id"],
    ),
    _tool(
        "request_secret",
        "Показать защищённую форму для API-ключа или другого секрета и сохранить его в хранилище Windows. Никогда не проси пользователя присылать ключ сообщением. Для Google oauth2_refresh не запрашивай секрет: используй authorize_source.",
        {"title": {"type": "STRING", "description": "Для какого подключения нужен секрет."}},
        ["title"],
    ),
    _tool(
        "connect_service",
        "Подключить сервис по названию, чтобы брать из него числа: YouTube, Vimeo, Stripe и любой другой. Открывает окно, где Polygram сам находит способ, а человек вставляет ключ в форму и выбирает числа. Если число нужно известному показателю, передай object_id и entry_id.",
        {"name": {"type": "STRING", "description": "Название сервиса, как его назвал человек."}, "object_id": {"type": "STRING", "nullable": True}, "entry_id": {"type": "STRING", "nullable": True}},
        ["name"],
    ),
    _tool(
        "add_source",
        "Добавить HTTP/JSON-источник для чтения данных; endpoint должен возвращать JSON. Для GA4 сначала добавь источник с auth_mode=oauth2_refresh, OAuth client ID и scope analytics.readonly, затем вызови authorize_source и проверь get_google_oauth_status. Только если Google явно требует client_secret, запроси его через request_secret, установи вернувшийся auth_secret_ref через update_source и повтори авторизацию. Никогда не проси секрет сообщением. Google Admin API вернёт доступные ресурсы; выбери нужный, затем настрой POST runReport. Не используй write-only endpoint: Google Error Reporting events:report отправляет событие, требует serviceContext и message и возвращает пустой ответ, поэтому не подходит для источника показателей.",
        _SOURCE_FIELDS,
        ["name", "url"],
    ),
    _tool(
        "update_source",
        "Изменить HTTP/JSON-источник для чтения данных; endpoint должен возвращать JSON. Для GA4 используй POST runReport и scope analytics.readonly; если Google явно требует client_secret, запроси его только через request_secret, установи возвращённый auth_secret_ref и повтори authorize_source. Не проси секрет сообщением. Не используй write-only endpoint: Google Error Reporting events:report отправляет событие, требует serviceContext и message и возвращает пустой ответ, поэтому не подходит для источника показателей.",
        {**_SOURCE_ID, **_SOURCE_FIELDS, "refresh": {"type": "BOOLEAN"}},
        ["source_id"],
    ),
    _tool("refresh_source", "Обновить подключение API и при необходимости заново получить список полей.", {**_SOURCE_ID, "discover": {"type": "BOOLEAN"}}, ["source_id"]),
    _tool(
        "bind_source_metric",
        "Привязать внешнее поле подключения API к показателю Процесса по их стабильным ID.",
        {**_SOURCE_ID, "external_metric_id": {"type": "STRING"}, **_OBJECT_ID, **_ENTRY_ID},
        ["source_id", "external_metric_id", "object_id", "entry_id"],
    ),
    _tool("delete_source", "Отключить подключение API после модального подтверждения; последние значения сохраняются.", _SOURCE_ID, ["source_id"]),
]


POLY = "agent-poly"
# Программой, моделями и чужими записями распоряжается Поли. Агент узла этих инструментов не видит:
# увидев, он обещает человеку то, что ему не разрешено, и отвечает не по своей роли.
ONLY_POLY = {"ask_agent", "show_place", "change_setting", "configure_model", "configure_node_models", "delete_note", "list_tools", "offer_tools", "connect_service"}

# Память Поли ведёт программа после разговора, а у агента узла она своя.
ONLY_NODE = {"remember"}


def _tools_of(node_id):
    return [tool for tool in _DECLARATIONS if tool["name"] not in (ONLY_NODE if node_id in (None, POLY) else ONLY_POLY)]


def declarations(node_id=None):
    """Возвращает независимую конфигурацию инструментов Поли или агента узла."""
    return [{"function_declarations": copy.deepcopy(_tools_of(node_id))}]


def is_successful_creation(name, response):
    """Проверяет подтверждённое создание объекта или показателя."""
    result = response.get("result") if isinstance(response, dict) else None
    return (
        name in ("create_object", "add_metric")
        and isinstance(result, dict)
        and result.get("saved") is True
    )


def has_tool_error(response):
    """Определяет явную ошибку результата инструмента."""
    return isinstance(response, dict) and "error" in response


class SignedBridge:
    """Подписывает команды тем, кто их дал: агента приложение не выпускает из своей комнаты."""

    def __init__(self, bridge, node_id):
        self.bridge = bridge
        self.node_id = node_id

    def call(self, method, params=None):
        return self.bridge.call(method, {**(params or {}), "agent_node": self.node_id})


class GeminiToolExecutor:
    """Выполняет команды последовательно и ждёт модальные подтверждения."""

    def __init__(self, bridge, status, source_node_id=None, hop=0):
        self.source_node_id = source_node_id or POLY
        self.bridge = SignedBridge(bridge, self.source_node_id)
        self.status = status
        self.hop = int(hop or 0)
        self.tour_steps = []
        self.tour_index = 0
        # В этой реплике Поли рассказывает о шаге экскурсии и маршрут ещё не кончился.
        self.tour_speaking = False
        # Сеанс со звуком подставляет ожидание конца речи; False — человек перебил.
        self.speech_finished = None
        self.allowed = {tool["name"] for tool in _tools_of(self.source_node_id)}

    async def execute(self, name, args):
        """Возвращает объект FunctionResponse с результатом либо понятной ошибкой."""
        if name not in self.allowed:
            return {"error": f"Инструмент {name} не разрешён в Live-режиме."}
        self.status.update(state="executing")
        print(f"Gemini вызывает инструмент: {name}", flush=True)
        try:
            params = dict(args or {})
            if name == "send_message":
                params["source_id"] = self.source_node_id
                params["hop"] = self.hop + 1
            if name == "get_workspace":
                params["brief"] = True
            if name == "mark_result":
                params["source_id"] = self.source_node_id
            if name == "request_secret":
                params["target_id"] = self.source_node_id
            if name in ("get_tour", "next_tour_step", "get_tour_details", "focus_object"):
                # Иначе подсветка уйдёт вперёд, пока звучит рассказ о прежнем объекте.
                if self.speech_finished is not None and not await self.speech_finished():
                    return {"result": {"interrupted": True, "message": "Пользователь перебил. Подсветка не менялась: сначала ответь ему."}}
            if name == "get_tour":
                result = await asyncio.to_thread(self._start_tour, params)
            elif name == "next_tour_step":
                result = await asyncio.to_thread(self._show_tour_step, self.tour_index + 1)
            elif name == "get_tour_details":
                result = await asyncio.to_thread(self._tour_details)
            else:
                result = await asyncio.to_thread(self.bridge.call, name, params)
            if isinstance(result, dict) and (result.get("confirmation_required") or result.get("wait")):
                return await self._wait_for_confirmation(result)
            return {"result": result}
        except Exception as exc:
            return {"error": str(exc)}

    def _start_tour(self, params):
        """Строит маршрут по живой карте и сразу показывает первый объект."""
        objects = self.bridge.call("get_workspace").get("objects", [])
        self.tour_steps = build_tour(
            objects,
            params.get("object_id"),
            params.get("direction"),
            params.get("entry_id"),
            params.get("depth") or "processes",
        )
        if not self.tour_steps:
            return {"finished": True, "message": "Здесь пока нечего показывать."}
        return self._show_tour_step(0)

    def _show_tour_step(self, index):
        """Подсветка и текст всегда об одном объекте: их выдаёт один вызов."""
        if not self.tour_steps:
            raise ValueError("Экскурсия не начата: сначала вызови get_tour.")
        # Объект могли удалить во время экскурсии: такой шаг пропускается.
        while index < len(self.tour_steps):
            self.tour_index = index
            step = self.tour_steps[index]
            try:
                self.bridge.call("focus_object", focus_params(step))
                self.tour_speaking = index + 1 < len(self.tour_steps)
            except Exception as exc:
                print(f"Шаг экскурсии пропущен: {exc}", flush=True)
                index += 1
                continue
            return {
                "highlighted": True,
                "text": step["text"],
                "step": index + 1,
                "total": len(self.tour_steps),
                "last": index + 1 == len(self.tour_steps),
            }
        self.tour_index = len(self.tour_steps)
        self.tour_speaking = False
        return {"finished": True, "message": "Маршрут закончен."}

    def _tour_details(self):
        if not self.tour_steps:
            raise ValueError("Экскурсия не начата: сначала вызови get_tour.")
        step = self.tour_steps[min(self.tour_index, len(self.tour_steps) - 1)]
        workspace = self.bridge.call("get_workspace")
        text = describe_step(workspace.get("objects", []), step, workspace.get("edges", []))
        self.bridge.call("focus_object", focus_params(step))
        self.tour_speaking = self.tour_index + 1 < len(self.tour_steps)
        return {"highlighted": True, "text": text}

    async def _wait_for_confirmation(self, request):
        """Ждёт решения в UI, не блокируя звук и обработку новых событий."""
        action_id = request["action_id"]
        self.status.update(
            state="executing",
            response=request.get(
                "message",
                "Нужно ваше подтверждение в окне Polygram. Действие пока не выполнено.",
            ),
        )
        deadline = time.monotonic() + (300.0 if request.get("wait") else 120.0)
        while time.monotonic() < deadline:
            await asyncio.sleep(0.25)
            result = await asyncio.to_thread(
                self.bridge.call, "get_action_result", {"action_id": action_id}
            )
            if result.get("status") != "pending":
                return {"result": result}
        return {
            "result": {
                "status": "pending",
                "action_id": action_id,
                "message": "Действие ещё не закончено. Не сообщай о нём как о выполненном.",
            }
        }
