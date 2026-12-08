"""Разрешённые инструменты живой карты для Gemini Live.

Схемы не содержат операций удаления и не передают облачной модели секреты
источников. Все команды исполняются последовательно через локальный bridge.
"""

import asyncio
import copy


_DECLARATIONS = [
    {
        "name": "get_workspace",
        "description": "Прочитать живую карту Polygram: объекты, иерархию, показатели, значения и связи.",
        "behavior": "BLOCKING",
        "parameters": {"type": "OBJECT", "properties": {}},
    },
    {
        "name": "create_object",
        "description": "Создать Отдел или Процесс на живой карте и сразу сохранить изменение.",
        "behavior": "BLOCKING",
        "parameters": {
            "type": "OBJECT",
            "properties": {
                "name": {"type": "STRING", "description": "Человекочитаемое название объекта."},
                "kind": {"type": "STRING", "enum": ["department", "process"]},
                "id": {"type": "STRING", "description": "Необязательный стабильный идентификатор."},
                "parent_id": {"type": "STRING", "description": "Необязательный идентификатор родительского Отдела."},
                "at": {
                    "type": "ARRAY",
                    "items": {"type": "INTEGER"},
                    "description": "Необязательное положение [x, y] в клетках холста.",
                },
            },
            "required": ["name", "kind"],
        },
    },
    {
        "name": "add_metric",
        "description": "Добавить показатель в Запрос или Результат существующего Процесса.",
        "behavior": "BLOCKING",
        "parameters": {
            "type": "OBJECT",
            "properties": {
                "object_id": {"type": "STRING"},
                "name": {"type": "STRING"},
                "direction": {"type": "STRING", "enum": ["request", "result"]},
                "kind": {
                    "type": "STRING",
                    "enum": [
                        "number",
                        "time",
                        "date",
                        "deadline",
                        "percentage",
                        "binary",
                        "duration",
                        "money",
                        "text",
                        "formula",
                        "timestamp",
                    ],
                },
                "unit": {"type": "STRING"},
                "id": {"type": "STRING"},
            },
            "required": ["object_id", "name", "direction"],
        },
    },
    {
        "name": "connect_metrics",
        "description": "Связать показатель Результата одного Процесса с показателем Запроса другого.",
        "behavior": "BLOCKING",
        "parameters": {
            "type": "OBJECT",
            "properties": {
                "from_object": {"type": "STRING"},
                "from_entry": {"type": "STRING"},
                "to_object": {"type": "STRING"},
                "to_entry": {"type": "STRING"},
                "throughput": {"type": "NUMBER", "description": "Процент передачи результата; по умолчанию 100."},
            },
            "required": ["from_object", "from_entry", "to_object", "to_entry"],
        },
    },
]


def declarations():
    """Возвращает независимую конфигурацию инструментов для нового Live-сеанса."""
    return [{"function_declarations": copy.deepcopy(_DECLARATIONS)}]


class GeminiToolExecutor:
    """Выполняет только объявленные команды, не блокируя аудио-цикл ожиданием HTTP."""

    def __init__(self, bridge, status):
        self.bridge = bridge
        self.status = status
        self.allowed = {declaration["name"] for declaration in _DECLARATIONS}

    async def execute(self, name, args):
        """Возвращает объект FunctionResponse с результатом либо понятной ошибкой."""
        if name not in self.allowed:
            return {"error": f"Инструмент {name} не разрешён в Live-режиме."}
        self.status.update(state="executing")
        print(f"Gemini вызывает инструмент: {name}", flush=True)
        try:
            result = await asyncio.to_thread(self.bridge.call, name, args or {})
            return {"result": result}
        except Exception as exc:
            return {"error": str(exc)}
