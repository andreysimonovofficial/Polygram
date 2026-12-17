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
    consume_text_model,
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


class FakeModels:
    def __init__(self, responses):
        self.responses = list(responses)
        self.calls = []

    async def generate_content(self, model, contents, config):
        self.calls.append({"model": model, "contents": contents, "config": config})
        return self.responses.pop(0)


class GeminiTextTests(unittest.IsolatedAsyncioTestCase):
    async def test_history_roles_and_single_current_request(self):
        models = FakeModels([
            SimpleNamespace(function_calls=None, text="Готово", candidates=[])
        ])
        result = await consume_text_model(
            models,
            FakeTools(),
            FakeStatus(),
            "Создай процесс Публикации",
            [{"role": "agent", "text": "Ранее отвечено"}],
        )
        self.assertEqual(result, "Готово")
        contents = models.calls[0]["contents"]
        self.assertEqual(contents[0].role, "model")
        self.assertEqual(contents[-1].role, "user")
        self.assertEqual(contents[-1].parts[0].text, "Создай процесс Публикации")
        self.assertEqual(len(contents), 2)
        self.assertEqual(models.calls[0]["model"], "gemini-3.5-flash-lite")
        self.assertNotIn("response_modalities", models.calls[0]["config"])
        for tool in models.calls[0]["config"]["tools"]:
            for declaration in tool.get("function_declarations", []):
                self.assertNotIn("behavior", declaration)

    async def test_tool_round_trip_returns_function_response(self):
        call = SimpleNamespace(id="call-1", name="create_object", args={"name": "Публикации"})
        model_content = SimpleNamespace(role="model", parts=[])
        models = FakeModels([
            SimpleNamespace(
                function_calls=[call],
                text=None,
                candidates=[SimpleNamespace(content=model_content)],
            ),
            SimpleNamespace(function_calls=None, text="Создано", candidates=[]),
        ])
        tools = FakeTools()
        result = await consume_text_model(models, tools, FakeStatus(), "Создай")
        self.assertEqual(result, "Создано")
        self.assertEqual(tools.calls[0][0], "create_object")
        self.assertIs(models.calls[1]["contents"][-2], model_content)
        function_response = models.calls[1]["contents"][-1].parts[0].function_response
        self.assertEqual(function_response.id, "call-1")
        self.assertTrue(function_response.response["result"]["saved"])

    def test_terminal_request_and_sanitized_error(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            request = root / "request-1.request.json"
            result = root / "request-1.result.json"
            request.write_text(
                json.dumps({"request_id": "request-1", "target_id": "process-1", "text": "Создай", "history": [], "text_model": "custom-text"}),
                encoding="utf-8",
            )

            async def runner(bridge, status, text, history, text_model=None):
                self.assertEqual(text, "Создай")
                self.assertEqual(text_model, "custom-text")
                return "Выполнено"

            with patch("gemini_text.PolygramBridge", return_value=object()):
                code = run_text_request(request, result, runner=runner)
            self.assertEqual(code, 0)
            payload = json.loads(result.read_text(encoding="utf-8"))
            self.assertEqual(payload["state"], "completed")
            self.assertEqual(payload["request_id"], "request-1")
            self.assertEqual(payload["target_id"], "process-1")
            self.assertEqual(payload["response"], "Выполнено")

            async def failing_runner(bridge, status, text, history, text_model=None):
                raise RuntimeError("bad secret-key")

            with patch.dict(os.environ, {"GEMINI_API_KEY": "secret-key"}, clear=False):
                with patch("gemini_text.PolygramBridge", return_value=object()):
                    code = run_text_request(request, result, runner=failing_runner)
            self.assertEqual(code, 1)
            payload = json.loads(result.read_text(encoding="utf-8"))
            self.assertEqual(payload["state"], "error")
            self.assertNotIn("secret-key", payload["error"])

    def test_litellm_request_preserves_provider_and_target(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            request = root / "request-2.request.json"
            result = root / "request-2.result.json"
            request.write_text(json.dumps({
                "request_id": "request-2", "target_id": "process-2", "text": "Запусти",
                "history": [], "text_model": "local/model", "provider": "litellm",
                "base_url": "http://127.0.0.1:4000",
            }), encoding="utf-8")

            async def runner(bridge, status, text, history, text_model=None, base_url=None):
                self.assertEqual(text_model, "local/model")
                self.assertEqual(base_url, "http://127.0.0.1:4000")
                return "Готово"

            with patch("gemini_text.PolygramBridge", return_value=object()):
                code = run_text_request(request, result, runner=runner)
            self.assertEqual(code, 0)
            payload = json.loads(result.read_text(encoding="utf-8"))
            self.assertEqual(payload["target_id"], "process-2")
            self.assertEqual(payload["response"], "Готово")


if __name__ == "__main__":
    unittest.main()
