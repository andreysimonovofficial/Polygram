"""Проверки голосовых поручений без микрофона и внешних сервисов."""

import unittest
from unittest.mock import patch

from agent import VoiceAgent, command_after_wake_word
from polygram_voice import speak_agent_reply
from test_tour import sample_objects


class FakeBridge:
    def __init__(self):
        self.objects = []
        self.calls = []

    def call(self, method, params=None):
        self.calls.append((method, params))
        params = params or {}
        if method == "get_workspace":
            return {"objects": self.objects}
        if method == "create_object":
            result = {
                "id": f"{params['kind']}-{len(self.objects) + 1}",
                "name": params["name"],
                "kind": params["kind"],
                "parent_id": params.get("parent_id"),
            }
            self.objects.append(result)
            return result
        if method == "add_metric":
            return {"object_id": params["object_id"], "name": params["name"], **params}
        if method == "focus_object":
            return {"focused": True, **params}
        if method == "apply_template":
            enterprise = {"id": "900", "name": "Производство кристаллов", "kind": "department", "parent_id": None}
            processes = [
                {"id": "901", "name": "Добыча кристаллов", "kind": "process", "parent_id": "900"},
                {"id": "902", "name": "Упаковка кристаллов", "kind": "process", "parent_id": "900"},
                {"id": "903", "name": "Складирование кристаллов", "kind": "process", "parent_id": "900"},
            ]
            self.objects.extend([enterprise, *processes])
            return {"enterprise_id": "900", "processes": {"mining": "901", "packaging": "902", "storage": "903"}, "paused": True}
        if method == "get_execution_status":
            return {
                "processes": [{"process_id": params.get("object_id"), "state": "error", "last_error": "429 RESOURCE_EXHAUSTED"}],
                "stored_results": [], "has_confirmed_result": False,
            }
        if method == "control_execution":
            return {"message": f"{params['action']}:{params['object_id']}", **params}
        if method == "fix_task":
            return {"saved": True, **params}
        raise AssertionError(method)


class FakeStatus:
    def update(self, **kwargs):
        pass


class VoiceAgentTests(unittest.TestCase):
    def setUp(self):
        self.bridge = FakeBridge()
        self.agent = VoiceAgent(self.bridge)

    def test_creates_missing_parent_and_process(self):
        reply = self.agent.execute("Поли, создай процесс Публикации в отделе Медиа")
        self.assertTrue(reply.changed)
        self.assertEqual(reply.text, "Готово.")
        self.assertEqual(self.bridge.objects[0]["kind"], "department")
        self.assertEqual(self.bridge.objects[1]["parent_id"], self.bridge.objects[0]["id"])

    def test_fix_task_asks_for_missing_result_and_constraints(self):
        final = self.agent.execute("Фиксируй задачу Подготовить демо")
        self.assertEqual(final.text, "Зафиксировала.")
        fix_calls = [
            params for method, params in self.bridge.calls if method == "fix_task"
        ]
        self.assertEqual(len(fix_calls), 1)
        self.assertEqual(fix_calls[0]["title"], "Подготовить демо")
        self.assertEqual(fix_calls[0]["text"], "Подготовить демо")

    def test_fix_task_supplement_appends_to_named_task(self):
        first = self.agent.execute("Фиксируй задачу Подготовить демо")
        self.assertEqual(first.text, "Зафиксировала.")
        reply = self.agent.execute("Дополни задачу Подготовить демо: нужен только локальный тест")
        self.assertEqual(reply.text, "Зафиксировала.")
        fix_calls = [
            params for method, params in self.bridge.calls if method == "fix_task"
        ]
        self.assertEqual(fix_calls[-1]["title"], "Подготовить демо")
        self.assertEqual(fix_calls[-1]["text"], "нужен только локальный тест")
        self.assertTrue(fix_calls[-1]["append"])

    def test_does_not_duplicate_existing_object(self):
        first = self.agent.execute("создай отдел Медиа")
        second = self.agent.execute("создай отдел Медиа")
        self.assertTrue(first.changed)
        self.assertFalse(second.changed)
        self.assertEqual(len(self.bridge.objects), 1)

    def test_adds_metric_to_named_process(self):
        self.agent.execute("создай процесс YouTube")
        reply = self.agent.execute("добавь показатель Просмотры в результат процесса YouTube")
        self.assertTrue(reply.changed)
        self.assertEqual(reply.text, "Готово.")
        self.assertEqual(self.bridge.calls[-1][0], "add_metric")
        self.assertEqual(self.bridge.calls[-1][1]["direction"], "result")
        self.assertIn("Показатель «Просмотры»", self.bridge.calls[-1][1]["description"])

    def test_creation_metadata_uses_object_name_and_full_request_context(self):
        reply = self.agent.execute(
            "Поли, создай процесс Кампания в отделе Маркетинг для продвижения продукта"
        )
        self.assertTrue(reply.changed)
        creates = [
            params for method, params in self.bridge.calls if method == "create_object"
        ]
        self.assertEqual(creates[0]["icon"], "megaphone")
        self.assertIn("продвижение", creates[0]["description"])
        self.assertEqual(creates[1]["icon"], "megaphone")
        self.assertIn("parent_id", creates[1])

    def test_template_creation_reply_is_short(self):
        reply = self.agent.execute("Поли, создай производство кристаллов")
        self.assertTrue(reply.changed)
        self.assertEqual(reply.text, "Готово.")

    def test_status_question_on_empty_map_is_answered(self):
        bridge = FakeBridge()
        reply = VoiceAgent(bridge).execute("Поли, какой статус")
        self.assertTrue(reply.text)
        self.assertIn(("get_execution_status", {}), bridge.calls)

    def test_reads_process_count(self):
        self.agent.execute("создай процесс YouTube")
        self.assertEqual(self.agent.execute("сколько процессов на карте").text, "На карте 1 процессов.")

    def test_tour_is_opt_in_and_each_presented_step_has_exact_focus(self):
        self.bridge.objects = sample_objects()
        ordinary = self.agent.execute("что на карте")
        self.assertIsNone(ordinary.tour)
        self.assertFalse(any(method == "focus_object" for method, _ in self.bridge.calls))

        reply = self.agent.execute("проведи экскурсию по отделу Маркетинг")
        self.assertEqual(len(reply.tour), 4)
        for step in reply.tour:
            self.agent.present_tour_step(step)
        focus_calls = [params for method, params in self.bridge.calls if method == "focus_object"]
        self.assertEqual(len(focus_calls), 4)
        self.assertEqual(
            focus_calls[-1],
            {"object_id": "002", "direction": "result", "entry_id": "views"},
        )
        detail = self.agent.execute("подробнее")
        self.assertIn("Поступает", detail.text)

    def test_tts_is_called_once_for_every_focused_tour_step(self):
        self.bridge.objects = sample_objects()
        reply = self.agent.execute("проведи экскурсию")
        status = FakeStatus()
        with patch("polygram_voice.speak") as speech:
            speak_agent_reply(self.agent, reply, status, True)
        self.assertEqual(speech.call_count, len(reply.tour))
        self.assertEqual(
            [call.args[0] for call in speech.call_args_list],
            [step["text"] for step in reply.tour],
        )
        focus_calls = [method for method, _ in self.bridge.calls if method == "focus_object"]
        self.assertEqual(len(focus_calls), len(reply.tour))

    def test_exact_recognized_phrase_with_pole_creates_process(self):
        recognized = "поле создай процесс проверка голоса"
        self.assertEqual(command_after_wake_word(recognized), "создай процесс проверка голоса")
        reply = self.agent.execute(recognized)
        self.assertTrue(reply.changed)
        self.assertEqual(self.bridge.objects[0]["kind"], "process")
        self.assertEqual(self.bridge.objects[0]["name"], "проверка голоса")

    def test_crystal_template_and_voice_execution_controls(self):
        reply = self.agent.execute("Поли, создай производство кристаллов")
        self.assertTrue(reply.changed)
        self.assertFalse(any(method == "control_execution" and params.get("action") == "start" for method, params in self.bridge.calls))
        started = self.agent.execute("запусти производство")
        self.assertIn("start:900", started.text)
        paused = self.agent.execute("поставь Упаковку на паузу")
        self.assertIn("pause_toggle:902", paused.text)
        single = self.agent.execute("выполни один цикл Упаковки")
        self.assertIn("single_cycle:902", single.text)
        retried = self.agent.execute("повтори шаг Упаковки")
        self.assertIn("retry:902", retried.text)
        status = self.agent.execute("как дела с Упаковкой")
        self.assertIn("429 RESOURCE_EXHAUSTED", status.text)
        self.assertIn("не подтверждён", status.text)


if __name__ == "__main__":
    unittest.main()
