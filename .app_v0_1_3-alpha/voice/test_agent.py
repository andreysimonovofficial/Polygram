"""Проверки голосовых поручений без микрофона и внешних сервисов."""

import unittest

from agent import VoiceAgent, command_after_wake_word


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
        raise AssertionError(method)


class VoiceAgentTests(unittest.TestCase):
    def setUp(self):
        self.bridge = FakeBridge()
        self.agent = VoiceAgent(self.bridge)

    def test_creates_missing_parent_and_process(self):
        reply = self.agent.execute("Поли, создай процесс Публикации в отделе Медиа")
        self.assertTrue(reply.changed)
        self.assertEqual(self.bridge.objects[0]["kind"], "department")
        self.assertEqual(self.bridge.objects[1]["parent_id"], self.bridge.objects[0]["id"])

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
        self.assertEqual(self.bridge.calls[-1][0], "add_metric")
        self.assertEqual(self.bridge.calls[-1][1]["direction"], "result")

    def test_reads_process_count(self):
        self.agent.execute("создай процесс YouTube")
        self.assertEqual(self.agent.execute("сколько процессов на карте").text, "На карте 1 процессов.")

    def test_exact_recognized_phrase_with_pole_creates_process(self):
        recognized = "поле создай процесс проверка голоса"
        self.assertEqual(command_after_wake_word(recognized), "создай процесс проверка голоса")
        reply = self.agent.execute(recognized)
        self.assertTrue(reply.changed)
        self.assertEqual(self.bridge.objects[0]["kind"], "process")
        self.assertEqual(self.bridge.objects[0]["name"], "проверка голоса")


if __name__ == "__main__":
    unittest.main()
