"""Небольшой офлайн-исполнитель первых голосовых поручений Поли."""

import re
from dataclasses import dataclass

WAKE_WORDS = ("поли", "пали", "поля", "поле")


def command_after_wake_word(text):
    """Возвращает команду после любого распознанного обращения либо None."""
    stripped = text.strip()
    folded = stripped.casefold()
    for word in WAKE_WORDS:
        if folded == word:
            return ""
        if folded.startswith(f"{word} "):
            return stripped[len(word):].strip(" \t\r\n.,:;!?-—")
    return None


@dataclass
class AgentReply:
    """Человекочитаемый ответ и признак изменения карты."""

    text: str
    changed: bool = False
    result: dict | None = None


class VoiceAgent:
    """Превращает русские команды в вызовы существующего MCP-контура."""

    def __init__(self, bridge):
        self.bridge = bridge

    def execute(self, utterance):
        """Выполняет одно поручение, не требуя облачной модели или платного API."""
        text = self._without_wake_word(utterance)
        if not text:
            return AgentReply("Слушаю вашу команду.")
        try:
            return self._execute_command(text)
        except RuntimeError as exc:
            return AgentReply(f"Не удалось выполнить команду. {exc}")

    def _execute_command(self, text):
        if "сколько" in text.casefold() and "процесс" in text.casefold():
            objects = self._objects()
            count = sum(obj["kind"] == "process" for obj in objects)
            return AgentReply(f"На карте {count} процессов.")
        if "сколько" in text.casefold() and "отдел" in text.casefold():
            objects = self._objects()
            count = sum(obj["kind"] == "department" for obj in objects)
            return AgentReply(f"На карте {count} отделов.")
        if "прочитай карту" in text.casefold() or "что на карте" in text.casefold():
            objects = self._objects()
            departments = sum(obj["kind"] == "department" for obj in objects)
            processes = sum(obj["kind"] == "process" for obj in objects)
            return AgentReply(f"На карте {departments} отделов и {processes} процессов.")

        metric = re.search(
            r"(?:добавь|создай)\s+показатель\s+(.+?)\s+в\s+(запрос|результат)\s+процесса\s+(.+)",
            text,
            flags=re.IGNORECASE,
        )
        if metric:
            name, direction, process_name = metric.groups()
            process = self._find_object(process_name, "process")
            if not process:
                return AgentReply(f"Процесс {process_name.strip()} не найден.")
            result = self.bridge.call(
                "add_metric",
                {
                    "object_id": process["id"],
                    "name": self._name(name),
                    "direction": "request" if direction.casefold() == "запрос" else "result",
                },
            )
            return AgentReply(
                f"Готово. Показатель {name.strip()} добавлен в процесс {process['name']}.",
                True,
                result,
            )

        created = re.search(r"(?:создай|добавь)\s+(отдел|процесс)\s+(.+)", text, flags=re.IGNORECASE)
        if created:
            kind_text, raw_name = created.groups()
            kind = "department" if kind_text.casefold() == "отдел" else "process"
            parent = None
            created_parent = False
            name = raw_name.strip()
            if kind == "process":
                parts = re.split(r"\s+в\s+отделе\s+", raw_name, maxsplit=1, flags=re.IGNORECASE)
                if len(parts) == 2:
                    name, parent_name = parts
                    parent = self._find_object(parent_name, "department")
                    if not parent:
                        parent = self.bridge.call(
                            "create_object",
                            {"name": self._name(parent_name), "kind": "department"},
                        )
                        created_parent = True
            name = self._name(name)
            existing = self._find_object(name, kind)
            if existing:
                return AgentReply(f"{self._kind_label(kind)} {existing['name']} уже существует.")
            params = {"name": name, "kind": kind}
            if parent:
                params["parent_id"] = parent["id"]
            result = self.bridge.call("create_object", params)
            prefix = f"Отдел {parent['name']} создан. " if created_parent else ""
            return AgentReply(f"{prefix}{self._kind_label(kind)} {name} создан.", True, result)
        return AgentReply("Пока умею создавать отделы, процессы и показатели, а также читать количество объектов. Повторите команду в этой форме.")

    def _objects(self):
        return self.bridge.call("get_workspace").get("objects", [])

    def _find_object(self, name, kind):
        folded = name.strip().casefold()
        return next(
            (obj for obj in self._objects() if obj["kind"] == kind and obj["name"].strip().casefold() == folded),
            None,
        )

    @staticmethod
    def _name(value):
        name = value.strip(" \t\r\n.,:;!?\"«»")
        if not name or len(name) > 80:
            raise RuntimeError("Название должно содержать от 1 до 80 символов.")
        return name

    @staticmethod
    def _kind_label(kind):
        return "Отдел" if kind == "department" else "Процесс"

    @staticmethod
    def _without_wake_word(text):
        command = command_after_wake_word(text)
        return text.strip() if command is None else command
