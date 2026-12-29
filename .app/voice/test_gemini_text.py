"""Текстовые поручения Gemini проверяются без сети и микрофона."""

import io
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from google.genai import types

from gemini_text import (
    connection_config,
    consume_text_model,
    insist,
    run_text_request,
    serve_text_request,
)
from gemini_tools import GeminiToolExecutor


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


class FakeBridge:
    def __init__(self):
        self.calls = []

    def call(self, name, params=None):
        self.calls.append((name, params))
        return {"saved": True}


class FakeModels:
    def __init__(self, responses):
        self.responses = list(responses)
        self.calls = []

    async def generate_content_stream(self, model, contents, config):
        self.calls.append({"model": model, "contents": list(contents), "config": config})
        parts = self.responses.pop(0)

        async def chunks():
            for part in parts:
                content = types.Content(role="model", parts=[part])
                yield types.GenerateContentResponse(candidates=[types.Candidate(content=content)])

        return chunks()


def say(*texts):
    return [types.Part(text=text) for text in texts]


def ask(*names):
    return [
        types.Part(function_call=types.FunctionCall(id=f"call-{name}", name=name, args={}), thought_signature=b"sign")
        for name in names
    ]


class GeminiTextTests(unittest.IsolatedAsyncioTestCase):
    async def test_history_roles_and_single_current_request(self):
        models = FakeModels([
            say("Готово")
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

    async def test_overloaded_gemini_is_asked_again_without_repeating_actions(self):
        class Busy(FakeModels):
            failures = 0

            async def generate_content_stream(self, **request):
                if len(self.calls) == 1 and self.failures < 2:
                    self.failures += 1
                    raise RuntimeError("503 UNAVAILABLE. The model is overloaded.")
                return await super().generate_content_stream(**request)

        models, tools = Busy([ask("focus_object"), say("Показала")]), FakeTools()
        with patch("gemini_text.asyncio.sleep") as pause:
            self.assertEqual(await consume_text_model(models, tools, FakeStatus(), "Покажи"), "Показала")
        self.assertEqual(([call.args[0] for call in pause.await_args_list], len(tools.calls)), ([1, 3], 1))

        async def always():
            raise RuntimeError("503 UNAVAILABLE")

        async def wrong():
            raise RuntimeError("400 INVALID_ARGUMENT")

        with patch("gemini_text.asyncio.sleep") as pause:
            with self.assertRaisesRegex(RuntimeError, "перегружен.*Напишите ещё раз"):
                await insist(always)
            pause.reset_mock()
            with self.assertRaisesRegex(RuntimeError, "400"):
                await insist(wrong)
            pause.assert_not_awaited()

    async def test_answer_is_shown_while_it_is_written(self):
        class RecordingStatus(FakeStatus):
            shown = []

            def update(self, state=None, response=None, **kwargs):
                self.shown.append(response)

        status = RecordingStatus()
        thought = types.Part(text="Думаю", thought=True)
        with patch("gemini_text.SHOW_EVERY", 0):
            result = await consume_text_model(
                FakeModels([[thought, *say("Добрый", " день")]]), FakeTools(), status, "Привет"
            )
        self.assertEqual(result, "Добрый день")
        self.assertEqual(status.shown[:2], ["Добрый", "Добрый день"])

    def test_waiting_helper_takes_one_request_and_leaves_with_polygram(self):
        order = {"request": "a.request.json", "result": "a.result.json", "environment": {"GEMINI_API_KEY": "new"}}
        with patch("gemini_text.run_text_request", return_value=0) as run, patch.dict(os.environ):
            self.assertEqual(serve_text_request(io.BytesIO(json.dumps(order).encode() + b"\n")), 0)
            run.assert_called_once_with("a.request.json", "a.result.json")
            self.assertEqual(os.environ["GEMINI_API_KEY"], "new")
            serve_text_request(io.BytesIO(b""))
            run.assert_called_once()

    async def test_tool_round_trip_returns_function_response(self):
        models = FakeModels([
            ask("create_object"),
            say("Создан процесс Публикации."),
        ])
        tools = FakeTools()
        result = await consume_text_model(models, tools, FakeStatus(), "Создай")
        self.assertEqual(result, "Готово.")
        self.assertEqual(tools.calls[0][0], "create_object")
        # Без подписи Gemini не принимает результат своей же команды.
        self.assertEqual(models.calls[1]["contents"][-2].parts[0].thought_signature, b"sign")
        function_response = models.calls[1]["contents"][-1].parts[0].function_response
        self.assertEqual(function_response.id, "call-create_object")
        self.assertTrue(function_response.response["result"]["saved"])

    async def test_tool_error_keeps_model_explanation_after_creation(self):
        class PartiallyFailingTools(FakeTools):
            async def execute(self, name, args):
                self.calls.append((name, args))
                if name == "create_object":
                    return {"result": {"saved": True}}
                return {"error": "process not found"}

        models = FakeModels([
            ask("create_object", "add_metric"),
            say("Показатель не добавлен."),
        ])
        result = await consume_text_model(
            models, PartiallyFailingTools(), FakeStatus(), "Создай процесс и показатель"
        )
        self.assertEqual(result, "Показатель не добавлен.")

    async def test_node_prompt_and_configurable_history_reach_model(self):
        models = FakeModels([
            say("Ответ узла")
        ])
        history = [{"role": "user", "text": f"Сообщение {index}"} for index in range(25)]
        result = await consume_text_model(
            models,
            FakeTools(),
            FakeStatus(),
            "Текущий вопрос",
            history,
            system_instruction="Ты — Агент Процесса Добыча",
        )
        self.assertEqual(result, "Ответ узла")
        call = models.calls[0]
        self.assertEqual(call["config"]["system_instruction"], "Ты — Агент Процесса Добыча")
        self.assertEqual(len(call["contents"]), 26)
        self.assertEqual(call["contents"][0].parts[0].text, "Сообщение 0")
        self.assertEqual(call["contents"][-1].parts[0].text, "Текущий вопрос")

    async def test_send_message_source_and_hop_are_controlled_by_application(self):
        bridge = FakeBridge()
        tools = GeminiToolExecutor(bridge, FakeStatus(), source_node_id="205", hop=2)
        result = await tools.execute("send_message", {
            "source_id": "spoofed",
            "hop": 99,
            "target_id": "206",
            "text": "Передай результат",
        })
        self.assertIn("result", result)
        name, params = bridge.calls[0]
        self.assertEqual(name, "send_message")
        self.assertEqual(params["source_id"], "205")
        self.assertEqual(params["hop"], 3)
        self.assertEqual(params["target_id"], "206")

    async def test_mark_result_is_signed_by_application(self):
        bridge = FakeBridge()
        tools = GeminiToolExecutor(bridge, FakeStatus(), source_node_id="205")
        await tools.execute("mark_result", {"source_id": "agent-poly", "object_id": "205", "values": []})
        self.assertEqual(bridge.calls[0], ("mark_result", {"source_id": "205", "object_id": "205", "values": [], "agent_node": "205"}))

    def test_terminal_request_and_sanitized_error(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            request = root / "request-1.request.json"
            result = root / "request-1.result.json"
            request.write_text(
                json.dumps({"request_id": "request-1", "target_id": "process-1", "text": "Создай", "history": [], "text_model": "custom-text"}),
                encoding="utf-8",
            )

            async def runner(bridge, status, text, history, text_model=None, system_instruction=None):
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

            async def failing_runner(bridge, status, text, history, text_model=None, system_instruction=None):
                raise RuntimeError("bad secret-key")

            with patch.dict(os.environ, {"GEMINI_API_KEY": "secret-key"}, clear=False):
                with patch("gemini_text.PolygramBridge", return_value=object()):
                    code = run_text_request(request, result, runner=failing_runner)
            self.assertEqual(code, 1)
            payload = json.loads(result.read_text(encoding="utf-8"))
            self.assertEqual(payload["state"], "error")
            self.assertNotIn("secret-key", payload["error"])

    def test_node_request_passes_system_prompt_source_and_hop(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            request = root / "node.request.json"
            result = root / "node.result.json"
            request.write_text(json.dumps({
                "request_id": "node", "target_id": "205", "text": "Ответь",
                "history": [], "text_model": "own-model", "hop": 2,
                "system_instruction": "Контекст узла 205", "node_state": "Показатели узла",
            }), encoding="utf-8")

            async def runner(bridge, status, text, history, text_model=None, system_instruction=None, source_node_id=None, hop=0):
                self.assertEqual(system_instruction, "Контекст узла 205")
                self.assertEqual(text, "Показатели узла\n\nНОВОЕ СООБЩЕНИЕ:\nОтветь")
                self.assertEqual(source_node_id, "205")
                self.assertEqual(hop, 2)
                return "Готово"

            with patch("gemini_text.PolygramBridge", return_value=object()):
                code = run_text_request(request, result, runner=runner)
            self.assertEqual(code, 0)
            self.assertEqual(json.loads(result.read_text(encoding="utf-8"))["response"], "Готово")

    def test_poly_description_extends_prompt_without_node_source(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            request = root / "poly.request.json"
            result = root / "poly.result.json"
            calls = []

            async def runner(bridge, status, text, history, **options):
                calls.append(options)
                return "Готово"

            for description in ("Говори о кристаллах", ""):
                request.write_text(json.dumps({
                    "request_id": "poly", "target_id": "agent-poly", "text": "Ответь",
                    "history": [], "system_instruction": None, "poly_description": description,
                }), encoding="utf-8")
                with patch("gemini_text.PolygramBridge", return_value=object()):
                    self.assertEqual(run_text_request(request, result, runner=runner), 0)
            self.assertEqual(list(calls[0]), ["system_instruction"])
            self.assertIn("Ты — Поли", calls[0]["system_instruction"])
            self.assertIn("ОПИСАНИЕ ПОЛИ:\nГовори о кристаллах", calls[0]["system_instruction"])
            self.assertNotIn("ОПИСАНИЕ ПОЛИ", calls[1]["system_instruction"])

            request.write_text(json.dumps({"request_id": "poly", "text": "Ответь", "user_name": "Андрей"}), encoding="utf-8")
            with patch("gemini_text.PolygramBridge", return_value=object()):
                run_text_request(request, result, runner=runner)
            self.assertIn("ИМЯ ПОЛЬЗОВАТЕЛЯ: Андрей\nИногда", calls[2]["system_instruction"])

            memory = "ЧТО ТЫ ЗНАЕШЬ О ЧЕЛОВЕКЕ:\n- Без списков"
            request.write_text(json.dumps({"request_id": "poly", "text": "Ответь", "poly_memory": memory}), encoding="utf-8")
            with patch("gemini_text.PolygramBridge", return_value=object()):
                run_text_request(request, result, runner=runner)
            self.assertIn(memory, calls[3]["system_instruction"])

    def test_memory_gets_no_tools(self):
        self.assertEqual(connection_config("Правила", "poly-memory"), {"system_instruction": "Правила"})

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

            async def runner(bridge, status, text, history, text_model=None, base_url=None, system_instruction=None):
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
