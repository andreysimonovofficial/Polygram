"""Проверки ограниченного набора инструментов Gemini без сети."""

import unittest

from gemini_tools import GeminiToolExecutor, declarations


class FakeStatus:
    def __init__(self):
        self.state = ""

    def update(self, state=None, **kwargs):
        if state is not None:
            self.state = state


class FakeBridge:
    def __init__(self):
        self.calls = []

    def call(self, method, params=None):
        self.calls.append((method, params))
        if method == "add_metric":
            raise RuntimeError("process not found")
        return {"id": "process-1", **(params or {})}


class ConfirmationBridge(FakeBridge):
    def __init__(self):
        super().__init__()
        self.polls = 0

    def call(self, method, params=None):
        self.calls.append((method, params))
        if method == "delete_objects":
            return {
                "confirmation_required": True,
                "action_id": "action-1",
                "status": "pending",
            }
        if method == "get_action_result":
            self.polls += 1
            if self.polls == 1:
                return {"status": "pending"}
            return {"status": "completed", "deleted": True}
        return super().call(method, params)


class GeminiToolTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.bridge = FakeBridge()
        self.executor = GeminiToolExecutor(self.bridge, FakeStatus())

    async def test_declared_tool_is_executed_through_local_bridge(self):
        result = await self.executor.execute(
            "create_object", {"name": "Публикации", "kind": "process"}
        )
        self.assertEqual(result["result"]["id"], "process-1")
        self.assertEqual(
            self.bridge.calls,
            [("create_object", {"name": "Публикации", "kind": "process"})],
        )

    async def test_unknown_tool_and_bridge_error_are_returned_to_model(self):
        rejected = await self.executor.execute("delete_everything", {})
        failed = await self.executor.execute("add_metric", {"object_id": "missing"})
        self.assertIn("не разрешён", rejected["error"])
        self.assertEqual(failed["error"], "process not found")
        self.assertEqual(len(self.bridge.calls), 1)

    async def test_confirmation_returns_only_actual_user_outcome(self):
        bridge = ConfirmationBridge()
        executor = GeminiToolExecutor(bridge, FakeStatus())
        result = await executor.execute("delete_objects", {"object_ids": ["001"]})
        self.assertEqual(result["result"]["status"], "completed")
        self.assertTrue(result["result"]["deleted"])
        self.assertEqual(bridge.polls, 2)

    def test_declarations_are_blocking_and_cannot_mutate_global_schema(self):
        first = declarations()
        names = first[0]["function_declarations"]
        self.assertTrue(all(item["behavior"] == "BLOCKING" for item in names))
        by_name = {item["name"]: item for item in names}
        self.assertNotIn("id", by_name["create_object"]["parameters"]["properties"])
        self.assertNotIn("id", by_name["add_metric"]["parameters"]["properties"])
        self.assertIn("move_object", by_name)
        self.assertIn("focus_object", by_name)
        self.assertIn("bind_source_metric", by_name)
        names[0]["name"] = "changed"
        self.assertEqual(declarations()[0]["function_declarations"][0]["name"], "get_workspace")


if __name__ == "__main__":
    unittest.main()
