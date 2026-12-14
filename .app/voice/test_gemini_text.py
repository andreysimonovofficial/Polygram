"""Текстовые поручения Gemini проверяются без сети и микрофона."""

import json
import os
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from gemini_text import (
    connection_config,
    consume_text_session,
    run_text_request,
)


class FakeStatus:
    def __init__(self):
        self.response = ""
        self.state = ""

    def update(self, state=None, response=None, **kwargs):
        if state is not None:
            self.state = state
        if response is not None:
            self.response = response


class FakeTools:
    def __init__(self):
        self.calls = []

    async def execute(self, name, args):
        self.calls.append((name, args))
        return {"result": {"saved": True}}


class FakeSession:
    def __init__(self, responses):
        self.responses = responses
        self.turns = None
        self.tool_responses = []

    async def send_client_content(self, turns, turn_complete):
        self.turns = turns
        self.completed = turn_complete

    def receive(self):
        async def iterator():
            for response in self.responses:
                yield response

        return iterator()

    async def send_tool_response(self, function_responses):
        self.tool_responses.extend(function_responses)


class GeminiTextTests(unittest.IsolatedAsyncioTestCase):
    async def test_history_roles_fragments_and_single_current_request(self):
        session = FakeSession([
            SimpleNamespace(
                server_content=SimpleNamespace(
                    model_turn=SimpleNamespace(parts=[SimpleNamespace(text="Готово", thought=False)]),
                    turn_complete=True,
                ),
                tool_call=None,
            )
        ])
        result = await consume_text_session(
            session,
            FakeTools(),
            FakeStatus(),
            "Создай процесс Публикации",
            [{"role": "agent", "text": "Ранее отвечено"}],
        )
        self.assertEqual(result, "Готово")
        self.assertEqual(session.turns[0].role, "model")
        self.assertEqual(session.turns[-1].role, "user")
        self.assertEqual(session.turns[-1].parts[0].text, "Создай процесс Публикации")
        self.assertEqual(len(session.turns), 2)
        self.assertEqual(connection_config()["response_modalities"], ["TEXT"])

    async def test_tool_round_trip_returns_function_response(self):
        session = FakeSession([
            SimpleNamespace(
                server_content=None,
                tool_call=SimpleNamespace(
                    function_calls=[
                        SimpleNamespace(
                            id="call-1",
                            name="create_object",
                            args={"name": "Публикации", "kind": "process"},
                        )
                    ]
                ),
            ),
            SimpleNamespace(
                server_content=SimpleNamespace(
                    model_turn=SimpleNamespace(parts=[SimpleNamespace(text="Создано", thought=False)]),
                    turn_complete=True,
                ),
                tool_call=None,
            ),
        ])
        tools = FakeTools()
        result = await consume_text_session(session, tools, FakeStatus(), "Создай")
        self.assertEqual(result, "Создано")
        self.assertEqual(tools.calls[0][0], "create_object")
        self.assertEqual(session.tool_responses[0].id, "call-1")
        self.assertTrue(session.tool_responses[0].response["result"]["saved"])

    def test_terminal_request_and_sanitized_error(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            request = root / "request-1.request.json"
            result = root / "request-1.result.json"
            request.write_text(
                json.dumps({"request_id": "request-1", "text": "Создай", "history": []}),
                encoding="utf-8",
            )

            async def runner(bridge, status, text, history):
                self.assertEqual(text, "Создай")
                return "Выполнено"

            with patch("gemini_text.PolygramBridge", return_value=object()):
                code = run_text_request(request, result, runner=runner)
            self.assertEqual(code, 0)
            payload = json.loads(result.read_text(encoding="utf-8"))
            self.assertEqual(payload["state"], "completed")
            self.assertEqual(payload["request_id"], "request-1")
            self.assertEqual(payload["response"], "Выполнено")

            async def failing_runner(bridge, status, text, history):
                raise RuntimeError("bad secret-key")

            with patch.dict(os.environ, {"GEMINI_API_KEY": "secret-key"}, clear=False):
                with patch("gemini_text.PolygramBridge", return_value=object()):
                    code = run_text_request(request, result, runner=failing_runner)
            self.assertEqual(code, 1)
            payload = json.loads(result.read_text(encoding="utf-8"))
            self.assertEqual(payload["state"], "error")
            self.assertNotIn("secret-key", payload["error"])


if __name__ == "__main__":
    unittest.main()
