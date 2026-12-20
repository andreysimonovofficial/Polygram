"""Небольшой офлайн-исполнитель первых голосовых поручений Поли."""

import re
from dataclasses import dataclass

from tour import build_tour, describe_step, focus_params

WAKE_WORDS = ("поли", "пали", "поля", "поле")
_OBJECT_CONTEXTS = (
    (("добыч", "шахт", "кристалл"), "pickaxe", "Извлекает сырьё или создаёт кристаллы."),
    (("упаков", "короб", "пакет"), "package", "Упаковывает и подготавливает продукцию."),
    (("склад", "хранен", "логист"), "warehouse", "Отвечает за хранение и движение запасов."),
    (("маркетинг", "реклам", "продвиж", "кампан"), "megaphone", "Отвечает за продвижение и привлечение аудитории."),
    (("продаж", "сделк", "воронк", "коммерц"), "shopping-cart", "Отвечает за продажи, сделки и коммерческий результат."),
    (("финанс", "выручк", "бюджет", "расход"), "dollar-sign", "Отвечает за финансовые результаты и расходы."),
    (("аналит", "отчёт", "отчет", "данн", "показател"), "bar-chart-2", "Анализирует данные и формирует отчётность."),
    (("юрид", "договор", "прав"), "scale", "Решает юридические вопросы и работает с договорами."),
    (("персонал", "сотрудник", "найм", "hr"), "users", "Отвечает за персонал и кадровые процессы."),
    (("разработ", "программ", "код", "инженер"), "code", "Разрабатывает и поддерживает программные решения."),
    (("поддерж", "helpdesk"), "headset", "Помогает пользователям и обрабатывает обращения."),
    (("стратег", "цель", "планирован"), "target", "Поддерживает стратегическое планирование и достижение целей."),
    (("сервер", "инфраструкт", "сеть", "инфраструктур"), "server", "Поддерживает ИТ-инфраструктуру и сервисы."),
    (("производ", "фабрик", "завод"), "factory", "Организует производство и выпуск продукции."),
)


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
    tour: list[dict] | None = None


class VoiceAgent:
    """Превращает русские команды в вызовы существующего MCP-контура."""

    def __init__(self, bridge):
        self.bridge = bridge
        self.last_tour_step = None
        self.pending_task = None
        self.pending_task_step = 0

    def execute(self, utterance):
        """Выполняет одно поручение, не требуя облачной модели или платного API."""
        text = self._without_wake_word(utterance)
        if not text:
            return AgentReply("Слушаю вашу команду.")
        if self.pending_task is not None:
            task = self.pending_task
            answer = text.strip()
            if self.pending_task_step == 0:
                task["title"] = answer
                self.pending_task_step = 1
                return AgentReply("Какова цель этой задачи?")
            if self.pending_task_step == 1:
                task["goal"] = answer
                self.pending_task_step = 2
                return AgentReply("Какой требуемый результат или критерий готовности?")
            if self.pending_task_step == 2:
                task["result"] = answer
                self.pending_task_step = 3
                return AgentReply("Какие известные ограничения?")
            task["constraints"] = answer
            self.pending_task = None
            self.pending_task_step = 0
            try:
                self.bridge.call("fix_task", task)
                return AgentReply("Зафиксировала.", True)
            except RuntimeError as exc:
                return AgentReply(f"Не удалось зафиксировать задачу. {exc}")
        try:
            return self._execute_command(text)
        except RuntimeError as exc:
            return AgentReply(f"Не удалось выполнить команду. {exc}")

    def _execute_command(self, text):
        folded = text.casefold()
        if "зафиксируй задачу" in folded or "фиксируй задачу" in folded:
            title = re.sub(
                r"(?i)^(?:поли\s*)?(?:зафиксируй|фиксируй)\s+задачу(?:\s*:)?\s*",
                "",
                text,
            ).strip(" \t\r\n.,:;!?-—")
            if not title:
                self.pending_task = {"title": "", "goal": "", "result": "", "constraints": ""}
                self.pending_task_step = 0
                return AgentReply("Как кратко назвать задачу?")
            self.pending_task = {
                "title": title,
                "goal": "",
                "result": "",
                "constraints": "",
            }
            self.pending_task_step = 1
            return AgentReply("Какова цель этой задачи?")
        if "экскурс" in folded:
            return self._start_tour(text)
        if "кристалл" in folded and any(verb in folded for verb in ("создай", "создать", "добавь")):
            result = self.bridge.call("apply_template", {"template_id": "crystal_production"})
            self.last_enterprise_id = result["enterprise_id"]
            return AgentReply(
                "Предприятие «Производство кристаллов» создано. Можно провести экскурсию, выбрать папку или после подтверждения запустить производство.",
                True,
                result,
            )
        if any(marker in folded for marker in ("статус", "как дела", "что с производством", "проверь выполнение", "проверь результат")):
            target_id = self._execution_target(folded)
            params = {"object_id": target_id} if target_id else {}
            result = self.bridge.call("get_execution_status", params)
            return AgentReply(self._execution_status_text(result), False, result)
        execution_action = None
        if "выбери папку" in folded or "выберите папку" in folded:
            execution_action = "select_folder"
        elif "один цикл" in folded or "один шаг" in folded:
            execution_action = "single_cycle"
        elif "повтор" in folded and any(word in folded for word in ("шаг", "упаков", "добыч", "склад")):
            execution_action = "retry"
        elif "запуст" in folded:
            execution_action = "start"
        elif "пауз" in folded or "продолж" in folded or "останов" in folded:
            execution_action = "pause_toggle"
        if execution_action is not None:
            target_id = self._execution_target(folded)
            if target_id is None:
                return AgentReply("Назовите Предприятие или Процесс, которым нужно управлять.")
            result = self.bridge.call("control_execution", {"object_id": target_id, "action": execution_action})
            return AgentReply(result.get("message", "Действие выполнено."), True, result)
        if folded in ("подробнее", "расскажи подробнее", "уточни", "уточни подробнее"):
            if self.last_tour_step is not None:
                return AgentReply(describe_step(self._objects(), self.last_tour_step))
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
                    "description": (
                        f"Показатель «{self._name(name)}» описывает "
                        f"{direction.casefold()} процесса «{process['name']}»."
                    ),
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
                            {
                                "name": self._name(parent_name),
                                "kind": "department",
                                **self._object_metadata(
                                    "department", self._name(parent_name), text
                                ),
                            },
                        )
                        created_parent = True
            name = self._name(name)
            existing = self._find_object(name, kind)
            if existing:
                return AgentReply(f"{self._kind_label(kind)} {existing['name']} уже существует.")
            params = {"name": name, "kind": kind}
            params.update(self._object_metadata(kind, name, text))
            if parent:
                params["parent_id"] = parent["id"]
            result = self.bridge.call("create_object", params)
            prefix = f"Отдел {parent['name']} создан. " if created_parent else ""
            return AgentReply(f"{prefix}{self._kind_label(kind)} {name} создан.", True, result)
        return AgentReply("Пока умею создавать отделы, процессы и показатели, читать карту и проводить экскурсии. Повторите команду в этой форме.")

    def _start_tour(self, text):
        """Создаёт маршрут только по явному запросу экскурсии."""
        objects = self._objects()
        object_id = None
        direction = None
        entry_id = None
        target = re.search(
            r"\bпо\s+(отделу|отдела|процессу|процесса|показателю|показателя)\s+(.+)$",
            text,
            flags=re.IGNORECASE,
        )
        if target:
            kind_text, raw_name = target.groups()
            name = self._name(raw_name)
            folded_kind = kind_text.casefold()
            if folded_kind.startswith("показател"):
                for process in objects:
                    if process.get("kind") != "process":
                        continue
                    for candidate_direction, key in (("request", "requests"), ("result", "results")):
                        metric = next(
                            (
                                item
                                for item in process.get(key, [])
                                if item.get("name", "").strip().casefold() == name.casefold()
                            ),
                            None,
                        )
                        if metric is not None:
                            object_id = process["id"]
                            direction = candidate_direction
                            entry_id = metric["id"]
                            break
                    if entry_id is not None:
                        break
                if entry_id is None:
                    return AgentReply(f"Показатель {name} не найден.")
            else:
                kind = "department" if folded_kind.startswith("отдел") else "process"
                obj = self._find_object(name, kind)
                if obj is None:
                    return AgentReply(f"{self._kind_label(kind)} {name} не найден.")
                object_id = obj["id"]
        try:
            steps = build_tour(objects, object_id, direction, entry_id)
        except ValueError as exc:
            raise RuntimeError(str(exc)) from exc
        if not steps:
            return AgentReply("На карте пока нет объектов для экскурсии.")
        self.last_tour_step = None
        return AgentReply("", tour=steps)

    def present_tour_step(self, step):
        """Выделяет и центрирует объект непосредственно перед произнесением шага."""
        result = self.bridge.call("focus_object", focus_params(step))
        self.last_tour_step = dict(step)
        return result

    @staticmethod
    def _execution_status_text(result):
        processes = result.get("processes", [])
        errors = [process for process in processes if process.get("state") == "error"]
        if errors:
            process = errors[0]
            return f"Ошибка в Процессе {process.get('name') or process.get('process_id')}: {process.get('last_error') or 'неизвестная ошибка'}. Успешный результат не подтверждён."
        stored = result.get("stored_results", [])
        if result.get("has_confirmed_result") and stored:
            return f"Подтверждён сохранённый файл: {stored[-1].get('path')}"
        states = ", ".join(
            f"{process.get('name') or process.get('process_id')}: {process.get('state')}"
            for process in processes
        )
        return f"Подтверждённого файла пока нет. {states or 'Исполняемые Процессы не найдены.'}"


    def _execution_target(self, folded):
        objects = self._objects()
        candidates = [obj for obj in objects if obj["name"].strip().casefold() in folded]
        if not candidates:
            aliases = {
                "добыч": "Добыча кристаллов",
                "упаков": "Упаковка кристаллов",
                "склад": "Складирование кристаллов",
                "производство кристаллов": "Производство кристаллов",
            }
            for marker, name in aliases.items():
                if marker in folded:
                    candidates = [obj for obj in objects if obj["name"] == name]
                    if candidates:
                        break
        if candidates:
            candidates.sort(key=lambda obj: len(obj["name"]), reverse=True)
            return candidates[0]["id"]
        return self.last_enterprise_id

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
    def _object_metadata(kind, name, context):
        folded_name = name.casefold()
        folded_context = context.casefold()
        matches = []
        for keywords, icon, description in _OBJECT_CONTEXTS:
            name_score = sum(keyword in folded_name for keyword in keywords)
            context_score = sum(keyword in folded_context for keyword in keywords)
            score = name_score * 3 + context_score
            if score:
                matches.append((score, name_score, icon, description))
        if matches:
            _, _, icon, description = max(matches)
        elif kind == "department":
            icon, description = "building", "Организует работу отдела."
        else:
            icon, description = "play", "Выполняет описанный пользователем процесс."
        return {"icon": icon, "description": description}

    @staticmethod
    def _kind_label(kind):
        return "Отдел" if kind == "department" else "Процесс"

    @staticmethod
    def _without_wake_word(text):
        command = command_after_wake_word(text)
        return text.strip() if command is None else command
