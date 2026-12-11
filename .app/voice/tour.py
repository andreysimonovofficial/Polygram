"""Детерминированная лаконичная экскурсия Поли по живой карте.

Модуль не знает о сети, камере и синтезе речи. Каждый шаг содержит текст и
точные параметры существующего MCP focus_object для стандартного выделения.
"""


def focus_params(step):
    """Возвращает только параметры фокуса без текста и служебного типа шага."""
    return {
        "object_id": step["object_id"],
        "direction": step.get("direction"),
        "entry_id": step.get("entry_id"),
    }


def build_tour(objects, object_id=None, direction=None, entry_id=None):
    """Строит маршрут по карте целиком, объекту, контейнеру или показателю."""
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
            steps = []
            _append_department(steps, obj, children, set())
            return steps
        if obj.get("kind") == "process":
            steps = []
            _append_process(steps, obj)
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
            _append_department(steps, root, children, set())
        elif root.get("kind") == "process":
            _append_process(steps, root)
    return steps


def describe_step(objects, step):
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
        return (
            f"{metric.get('name', entry_id)} в процессе {obj['name']}: "
            f"{_metric_value(metric, direction)}. Статус: {status}; {connected}."
        )
    if direction:
        metrics = _metrics(obj, direction)
        names = ", ".join(metric.get("name", metric["id"]) for metric in metrics)
        return f"{_direction_label(direction)} процесса {obj['name']}. Показатели: {names}."
    if obj.get("kind") == "department":
        direct = [
            child["name"]
            for child in objects
            if child.get("parent_id") == obj["id"] and child.get("kind") == "process"
        ]
        processes = ", ".join(direct) if direct else "прямых процессов нет"
        return f"Отдел {obj['name']}. Прямые процессы: {processes}."
    request_count = len(obj.get("requests", []))
    result_count = len(obj.get("results", []))
    return (
        f"Процесс {obj['name']}. В Запросе показателей: {request_count}, "
        f"в Результате: {result_count}."
    )


def _append_department(steps, department, children, visited):
    department_id = department["id"]
    if department_id in visited:
        return
    visited.add(department_id)
    direct_processes = sum(
        child.get("kind") == "process" for child in children.get(department_id, [])
    )
    steps.append(
        {
            "kind": "object",
            "object_id": department_id,
            "direction": None,
            "entry_id": None,
            "text": f"Отдел {department['name']}. Процессов: {direct_processes}.",
        }
    )
    for child in children.get(department_id, []):
        if child.get("kind") == "department":
            _append_department(steps, child, children, visited)
        elif child.get("kind") == "process":
            _append_process(steps, child)


def _append_process(steps, process):
    request_count = len(process.get("requests", []))
    result_count = len(process.get("results", []))
    steps.append(
        {
            "kind": "object",
            "object_id": process["id"],
            "direction": None,
            "entry_id": None,
            "text": f"Процесс {process['name']}. Показателей: {request_count + result_count}.",
        }
    )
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
