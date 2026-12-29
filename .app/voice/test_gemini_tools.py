"""Проверки ограниченного набора инструментов Gemini без сети."""

import unittest

from gemini_tools import GeminiToolExecutor, declarations
from test_tour import sample_objects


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


class WorkspaceBridge(FakeBridge):
    def call(self, method, params=None):
        if method == "get_workspace":
            self.calls.append((method, params))
            return {"objects": sample_objects()}
        return super().call(method, params)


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

class SecretBridge(FakeBridge):
    def __init__(self):
        super().__init__()
        self.polls = 0

    def call(self, method, params=None):
        self.calls.append((method, params))
        if method == "request_secret":
            return {
                "confirmation_required": True,
                "action_id": "secret-action",
                "secret_ref": "source_secret-1",
                "status": "pending",
                "message": "Введите секрет в Polygram.",
            }
        if method == "get_action_result":
            self.polls += 1
            if self.polls == 1:
                return {"status": "pending"}
            return {
                "status": "completed",
                "secret_ref": "source_secret-1",
                "saved": True,
            }
        return super().call(method, params)


class GeminiToolTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.bridge = FakeBridge()
        self.executor = GeminiToolExecutor(self.bridge, FakeStatus())

    async def test_declared_tool_is_executed_through_local_bridge(self):
        args = {
            "name": "Публикации",
            "kind": "process",
            "icon": "megaphone",
            "description": "Публикует материалы для продвижения продукта.",
        }
        result = await self.executor.execute(
            "create_object", args
        )
        self.assertEqual(result["result"]["id"], "process-1")
        self.assertEqual(
            self.bridge.calls,
            [("create_object", {**args, "agent_node": "agent-poly"})],
        )

    async def test_set_description_is_forwarded_with_direction(self):
        args = {
            "object_id": "process-1",
            "entry_id": "views",
            "direction": "result",
            "description": "Доказательство результата",
        }
        result = await self.executor.execute("set_description", args)
        self.assertEqual(result["result"]["description"], args["description"])
        self.assertEqual(self.bridge.calls, [("set_description", {**args, "agent_node": "agent-poly"})])

    async def test_only_poly_shows_places_and_changes_settings(self):
        self.assertEqual((await self.executor.execute("show_place", {"place": "backups"})).get("error"), None)
        self.assertEqual(self.bridge.calls, [("show_place", {"place": "backups", "agent_node": "agent-poly"})])
        worker = GeminiToolExecutor(self.bridge, FakeStatus(), source_node_id="205")
        own = {tool["name"] for tool in declarations("205")[0]["function_declarations"]}
        for name in ("show_place", "change_setting", "configure_model", "configure_node_models", "delete_note", "delete_task"):
            self.assertIn("не разрешён", (await worker.execute(name, {}))["error"])
            self.assertNotIn(name, own)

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

    async def test_secret_request_waits_for_form_and_returns_only_reference(self):
        bridge = SecretBridge()
        executor = GeminiToolExecutor(
            bridge,
            FakeStatus(),
            source_node_id="agent-poly",
        )
        result = await executor.execute("request_secret", {"title": "Google API"})
        self.assertEqual(result["result"]["status"], "completed")
        self.assertEqual(result["result"]["secret_ref"], "source_secret-1")
        self.assertEqual(
            bridge.calls[0],
            ("request_secret", {"title": "Google API", "target_id": "agent-poly", "agent_node": "agent-poly"}),
        )
        self.assertEqual(bridge.polls, 2)

    async def test_tour_route_and_detailed_focus_share_the_live_workspace(self):
        bridge = WorkspaceBridge()
        executor = GeminiToolExecutor(bridge, FakeStatus())
        first = await executor.execute("get_tour", {"object_id": "002", "depth": "full"})
        self.assertEqual((first["result"]["step"], first["result"]["total"]), (1, 3))
        self.assertEqual([call[0] for call in bridge.calls], ["get_workspace", "focus_object"])
        await executor.execute("next_tour_step", {})
        last = await executor.execute("next_tour_step", {})
        self.assertIn("Просмотры", last["result"]["text"])
        self.assertTrue(last["result"]["last"])
        self.assertFalse(executor.tour_speaking)
        self.assertEqual(bridge.calls[-1][1]["entry_id"], "views")
        details = await executor.execute("get_tour_details", {})
        self.assertIn("Поступает", details["result"]["text"])
        self.assertEqual(bridge.calls[-1][1]["entry_id"], "views")
        self.assertTrue((await executor.execute("next_tour_step", {}))["result"]["finished"])
        await executor.execute(
            "focus_object",
            {"object_id": "002", "direction": "result", "entry_id": "views"},
        )
        self.assertEqual(bridge.calls[-1][0], "focus_object")
        self.assertEqual(bridge.calls[-1][1]["entry_id"], "views")

    async def test_highlight_waits_for_speech_and_stays_when_interrupted(self):
        bridge = WorkspaceBridge()
        executor = GeminiToolExecutor(bridge, FakeStatus())
        await executor.execute("get_tour", {})
        spoken = []

        async def finished():
            spoken.append(len(bridge.calls))
            return len(spoken) > 1

        executor.speech_finished = finished
        before = len(bridge.calls)
        interrupted = await executor.execute("next_tour_step", {})
        self.assertTrue(interrupted["result"]["interrupted"])
        self.assertEqual(len(bridge.calls), before)
        resumed = await executor.execute("next_tour_step", {})
        self.assertEqual(resumed["result"]["step"], 2)
        self.assertEqual(spoken, [before, before])

    async def test_tour_step_needs_a_started_tour(self):
        self.assertIn("get_tour", (await self.executor.execute("next_tour_step", {}))["error"])

    def test_declarations_are_blocking_and_cannot_mutate_global_schema(self):
        first = declarations()
        names = first[0]["function_declarations"]
        self.assertTrue(all(item["behavior"] == "BLOCKING" for item in names))
        by_name = {item["name"]: item for item in names}
        self.assertNotIn("id", by_name["create_object"]["parameters"]["properties"])
        self.assertNotIn("id", by_name["add_metric"]["parameters"]["properties"])
        self.assertEqual(
            by_name["create_object"]["parameters"]["required"],
            ["name", "kind", "icon", "description"],
        )
        self.assertEqual(
            by_name["add_metric"]["parameters"]["required"],
            ["object_id", "name", "description"],
        )
        self.assertIn("move_object", by_name)
        self.assertIn("focus_object", by_name)
        self.assertIn("get_tour", by_name)
        focus_properties = by_name["focus_object"]["parameters"]["properties"]
        self.assertIn("direction", focus_properties)
        self.assertIn("entry_id", focus_properties)
        self.assertIn("bind_source_metric", by_name)
        self.assertIn("request_secret", by_name)
        self.assertIn("authorize_source", by_name)
        self.assertIn("get_google_oauth_status", by_name)
        self.assertNotIn(
            "auth_token",
            by_name["add_source"]["parameters"]["properties"],
        )
        self.assertIn(
            "auth_secret_ref",
            by_name["add_source"]["parameters"]["properties"],
        )
        auth_mode = by_name["add_source"]["parameters"]["properties"]["auth_mode"]
        self.assertIn("oauth2_refresh", auth_mode["enum"])
        self.assertIn("oauth_scope", by_name["add_source"]["parameters"]["properties"])
        self.assertIn("events:report", by_name["add_source"]["description"])
        self.assertIn("set_description", by_name)
        self.assertIn("create_image", by_name)
        self.assertIn("control_execution", by_name)
        self.assertNotIn("throughput", by_name["connect_metrics"]["parameters"]["properties"])
        self.assertEqual(
            by_name["set_description"]["parameters"]["required"],
            ["object_id", "description"],
        )
        self.assertEqual(
            by_name["set_description"]["parameters"]["properties"]["direction"]["enum"],
            ["request", "result"],
        )
        names[0]["name"] = "changed"
        self.assertEqual(declarations()[0]["function_declarations"][0]["name"], "fix_task")


if __name__ == "__main__":
    unittest.main()
