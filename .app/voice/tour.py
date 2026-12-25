"""Детерминированная лаконичная экскурсия Поли по живой карте.

Модуль не знает о сети, камере и синтезе речи. Каждый шаг содержит текст и
точные параметры существующего MCP focus_object для стандартного выделения.
"""

# overview — отделы, processes — отделы и процессы, full — ещё и все показатели.
DEPTHS = ("overview", "processes", "full")
# Больше имён подряд на слух не воспринимается.
SPOKEN_NAMES = 5


def focus_params(step):
    """Возвращает только параметры фокуса без текста и служебного типа шага."""
    return {
        "object_id": step["object_id"],
        "direction": step.get("direction"),
        "entry_id": step.get("entry_id"),
    }


def build_tour(objects, object_id=None, direction=None, entry_id=None, depth="full"):
    """Строит маршрут по карте целиком, объекту, контейнеру или показателю."""
    if depth not in DEPTHS:
        raise ValueError("depth должен быть overview, processes или full.")
    index = {obj["id"]: obj for obj in objects}
    children = {}
    for obj in objects:
        children.setdefault(obj.get("parent_id"), []).append(obj)

    if entry_id is not None:
        if object_id is None or direction is None:
            raise ValueError("Для показателя нужны object_id и direction.")
        process = _require_object(index, object_id, "process")
        metric = _find_metric(process, direction, entry_id)
        if metric is None:
            raise ValueError(f"Показатель {entry_id} не найден.")
        return [_metric_step(process, direction, metric)]

    if direction is not None:
        if object_id is None:
            raise ValueError("Для контейнера нужен object_id.")
        process = _require_object(index, object_id, "process")
        _validate_direction(direction)
        steps = []
        _append_container(steps, process, direction)
        return steps

    if object_id is not None:
        obj = index.get(object_id)
        if obj is None:
            raise ValueError(f"Объект {object_id} не найден.")
        if obj.get("kind") == "department":
            nested = any(
                child.get("kind") == "department" for child in children.get(object_id, [])
            )
            # Обзор отдела без вложенных отделов — это его процессы.
            if depth == "overview" and not nested:
                depth = "processes"
            steps = []
            _append_department(steps, obj, children, set(), depth)
            return steps
        if obj.get("kind") == "process":
            steps = []
            _append_process(steps, obj, depth)
            return steps
        raise ValueError("Экскурсия доступна для Отдела или Процесса.")

    steps = []
    roots = [
        obj
        for obj in objects
        if obj.get("parent_id") not in index
    ]
    for root in roots:
        if root.get("kind") == "department":
            _append_department(steps, root, children, set(), depth)
        elif root.get("kind") == "process":
            _append_process(steps, root, depth)
    return steps


def describe_step(objects, step, edges=()):
    """Возвращает более подробный комментарий к последнему шагу экскурсии."""
    index = {obj["id"]: obj for obj in objects}
    obj = index.get(step["object_id"])
    if obj is None:
        return "Этот объект уже удалён с карты."
    entry_id = step.get("entry_id")
    direction = step.get("direction")
    if entry_id:
        metric = _find_metric(obj, direction, entry_id)
        if metric is None:
            return "Этот показатель уже удалён с карты."
        status = metric.get("status_text") or "статус не указан"
        connected = "есть связи с другими показателями" if metric.get("connected") else "связей нет"
        return _sentences(
            f"{metric.get('name', entry_id)} в процессе {obj['name']}: "
            f"{_metric_value(metric, direction)}",
            metric.get("description"),
            f"Статус: {status}; {connected}",
            *_links(index, edges, {obj["id"]}, entry_id),
        )
    if direction:
        metrics = _metrics(obj, direction)
        names = ", ".join(metric.get("name", metric["id"]) for metric in metrics)
        return f"{_direction_label(direction)} процесса {obj['name']}. Показатели: {names}."
    if obj.get("kind") == "department":
        inside = _descendants(objects, obj["id"])
        content = [
            f"Внутри: {_object_text(child)}" if number == 0 else _object_text(child)
            for number, child in enumerate(
                child for child in objects if child.get("parent_id") == obj["id"]
            )
        ]
        return _sentences(
            f"Отдел {obj['name']}",
            obj.get("description"),
            *(content or ["Внутри пока пусто"]),
            *_links(index, edges, inside | {obj["id"]}),
        )
    return _sentences(
        f"Процесс {obj['name']}",
        obj.get("description"),
        f"Запрос: {_metric_list(obj, 'request')}",
        f"Результат: {_metric_list(obj, 'result')}",
        *_links(index, edges, {obj["id"]}),
    )


def _descendants(objects, object_id):
    """Все вложенные объекты; `found` защищает от петли в повреждённой карте."""
    found = set()
    queue = [object_id]
    while queue:
        parent = queue.pop()
        for obj in objects:
            if obj.get("parent_id") == parent and obj["id"] not in found:
                found.add(obj["id"])
                queue.append(obj["id"])
    return found


def _links(index, edges, own, entry_id=None):
    """Куда уходит результат и откуда приходит запрос; внутренние связи не называются."""
    gives, takes = [], []
    for edge in edges or ():
        source, target = edge["from_object"], edge["to_object"]
        if source in own and target not in own and entry_id in (None, edge["from_entry"]):
            _add_link(gives, index, source, edge["from_entry"], target)
        if target in own and source not in own and entry_id in (None, edge["to_entry"]):
            _add_link(takes, index, source, edge["from_entry"], source)
    lines = []
    if gives:
        lines.append(f"Передаёт: {_names(gives)}")
    if takes:
        lines.append(f"Получает: {_names(takes)}")
    return lines


def _add_link(links, index, owner_id, entry_id, other_id):
    owner, other = index.get(owner_id), index.get(other_id)
    if owner is None or other is None:
        return
    metric = _find_metric(owner, "result", entry_id) or {}
    preposition = "от процесса" if owner_id == other_id else "в процесс"
    link = f"{metric.get('name', entry_id)} {preposition} {other['name']}"
    if link not in links:
        links.append(link)


def _names(names):
    shown = ", ".join(names[:SPOKEN_NAMES])
    rest = len(names) - SPOKEN_NAMES
    return f"{shown} и ещё {rest}" if rest > 0 else shown


def _metric_list(process, direction):
    metrics = [
        f"{metric.get('name', metric['id'])} — {_metric_value(metric, direction)}"
        for metric in _metrics(process, direction)
    ]
    return _names(metrics) if metrics else "показателей нет"


def _object_text(obj):
    label = "отдел" if obj.get("kind") == "department" else "процесс"
    description = _first_sentence(obj.get("description"))
    return f"{label} {obj['name']}" + (f" — {description}" if description else "")


def _first_sentence(text):
    return " ".join((text or "").split()).split(". ")[0].rstrip(".")


def _sentences(*parts):
    """Склеивает непустые части в речь с точкой после каждой."""
    parts = [" ".join(part.split()) for part in parts if part and part.strip()]
    return " ".join(part if part[-1] in ".!?…" else f"{part}." for part in parts)


def _append_department(steps, department, children, visited, depth):
    department_id = department["id"]
    if department_id in visited:
        return
    visited.add(department_id)
    inside = {
        kind: [
            child["name"] for child in children.get(department_id, []) if child.get("kind") == kind
        ]
        for kind in ("department", "process")
    }
    departments, processes = inside["department"], inside["process"]
    steps.append(
        {
            "kind": "object",
            "object_id": department_id,
            "direction": None,
            "entry_id": None,
            "text": _sentences(
                f"Отдел {department['name']}",
                _first_sentence(department.get("description")),
                f"Отделы внутри: {_names(departments)}" if departments else "",
                f"Процессы: {_names(processes)}" if processes else "",
                "" if departments or processes else "Внутри пока пусто",
            ),
        }
    )
    for child in children.get(department_id, []):
        if child.get("kind") == "department":
            _append_department(steps, child, children, visited, depth)
        elif child.get("kind") == "process" and depth != "overview":
            _append_process(steps, child, depth)


def _append_process(steps, process, depth):
    # В полном маршруте показатели идут следующими шагами, повторять их не нужно.
    results = "" if depth == "full" else f"Результат: {_metric_list(process, 'result')}"
    steps.append(
        {
            "kind": "object",
            "object_id": process["id"],
            "direction": None,
            "entry_id": None,
            "text": _sentences(
                f"Процесс {process['name']}", _first_sentence(process.get("description")), results
            ),
        }
    )
    if depth != "full":
        return
    for direction in ("request", "result"):
        _append_container(steps, process, direction)


def _append_container(steps, process, direction):
    _validate_direction(direction)
    metrics = _metrics(process, direction)
    if not metrics:
        return
    steps.append(
        {
            "kind": "container",
            "object_id": process["id"],
            "direction": direction,
            "entry_id": None,
            "text": f"{_direction_label(direction)}. Показателей: {len(metrics)}.",
        }
    )
    for metric in metrics:
        steps.append(_metric_step(process, direction, metric))


def _metric_step(process, direction, metric):
    return {
        "kind": "metric",
        "object_id": process["id"],
        "direction": direction,
        "entry_id": metric["id"],
        "text": f"{metric.get('name', metric['id'])}: {_metric_value(metric, direction)}.",
    }


def _metric_value(metric, direction):
    value = metric.get("required" if direction == "request" else "value")
    kind, raw = _unwrap_value(value)
    if raw is None or kind == "Null":
        return "значение не заполнено"
    if kind == "Binary":
        return "да" if raw else "нет"
    if kind == "Duration" and isinstance(raw, (int, float)):
        minutes = int(raw) // 60000
        return f"{minutes // 60}:{minutes % 60:02d}"
    if isinstance(raw, float):
        raw = f"{raw:g}"
    unit = metric.get("unit") or ("%" if kind == "Percentage" else "")
    suffix = f" {unit}" if unit else ""
    return f"{raw}{suffix}"


def _unwrap_value(value):
    if value is None or value == "Null":
        return "Null", None
    if isinstance(value, dict):
        if "kind" in value:
            return value.get("kind", "Null"), value.get("value")
        if len(value) == 1:
            return next(iter(value.items()))
        return value.get("type", "Null"), value.get("value")
    return "Text", value


def _find_metric(process, direction, entry_id):
    _validate_direction(direction)
    return next(
        (metric for metric in _metrics(process, direction) if metric["id"] == entry_id),
        None,
    )


def _metrics(process, direction):
    return process.get("requests" if direction == "request" else "results", [])


def _require_object(index, object_id, kind):
    obj = index.get(object_id)
    if obj is None or obj.get("kind") != kind:
        raise ValueError(f"Процесс {object_id} не найден.")
    return obj


def _validate_direction(direction):
    if direction not in ("request", "result"):
        raise ValueError("direction должен быть request или result.")


def _direction_label(direction):
    return "Запрос" if direction == "request" else "Результат"
