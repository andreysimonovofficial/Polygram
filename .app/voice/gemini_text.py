"""Одноразовые текстовые поручения Поли через текстовую Gemini-модель без микрофона."""

import asyncio
import copy
import json
import os
from datetime import datetime, timezone
from pathlib import Path

from bridge import PolygramBridge
from gemini_live import SYSTEM_INSTRUCTION, safe_error
from gemini_tools import GeminiToolExecutor, declarations
from status import VoiceStatus, write_json_atomic

DEFAULT_TEXT_MODEL = "gemini-3.5-flash-lite"


def connection_config():
    """GenerateContent не использует Live response_modalities и Live-only behavior."""
    tools = copy.deepcopy(declarations())
    for tool in tools:
        for declaration in tool.get("function_declarations", []):
            declaration.pop("behavior", None)
    return {
        "system_instruction": SYSTEM_INSTRUCTION,
        "tools": tools,
    }


def _turns(history, text):
    """Передаёт текущий запрос ровно один раз и ограничивает историю контекста."""
    from google.genai import types

    turns = []
    for message in (history or [])[-20:]:
        content = str(message.get("text", "")).strip()
        if not content:
            continue
        role = "model" if message.get("role") in ("model", "agent") else "user"
        turns.append(types.Content(role=role, parts=[types.Part(text=content)]))
    turns.append(types.Content(role="user", parts=[types.Part(text=text)]))
    return turns


async def consume_text_model(models, tools, status, text, history=None, text_model=None):
    """Выполняет generate_content и function calls до финального текстового ответа."""
    contents = _turns(history, text)
    model = text_model or os.environ.get("POLYGRAM_GEMINI_TEXT_MODEL", DEFAULT_TEXT_MODEL)
    for _ in range(16):
        response = await models.generate_content(
            model=model,
            contents=contents,
            config=connection_config(),
        )
        function_calls = getattr(response, "function_calls", None) or []
        if function_calls:
            from google.genai import types

            candidate = response.candidates[0]
            contents.append(candidate.content)
            response_parts = []
            for call in function_calls:
                result = await tools.execute(call.name, getattr(call, "args", None) or {})
                response_parts.append(
                    types.Part(
                        function_response=types.FunctionResponse(
                            id=call.id,
                            name=call.name,
                            response=result,
                        )
                    )
                )
            contents.append(types.Content(role="user", parts=response_parts))
            continue

        response_text = (getattr(response, "text", None) or "").strip()
        if not response_text:
            raise RuntimeError("Gemini завершила текстовый ответ без содержимого.")
        status.update(state="speaking", response=response_text)
        return response_text
    raise RuntimeError("Превышено число шагов текстового поручения; команды не повторялись.")


async def run_gemini_text(bridge, status, text, history=None, text_model=None):
    """Выполняет одно поручение без автоматического повтора после сбоя."""
    if not (os.environ.get("GEMINI_API_KEY") or os.environ.get("GOOGLE_API_KEY")):
        raise RuntimeError("Введите GEMINI_API_KEY в настройках Поли.")
    if not text.strip():
        raise RuntimeError("Введите текст поручения для Поли.")

    from google import genai

    client = genai.Client(http_options={"api_version": "v1beta"})
    tools = GeminiToolExecutor(bridge, status)
    return await consume_text_model(
        client.aio.models,
        tools,
        status,
        text.strip(),
        history,
        text_model=text_model,
    )


def run_text_request(request_path, result_path, runner=run_gemini_text):
    """Всегда оставляет один атомарный terminal JSON с совпадающим request_id."""
    request_path = Path(request_path)
    result_path = Path(result_path)
    request_id = request_path.stem
    status_path = result_path.with_suffix(".status.json")
    try:
        request = json.loads(request_path.read_text(encoding="utf-8"))
        request_id = str(request.get("request_id") or request_id)
        if not request_id:
            raise RuntimeError("В запросе отсутствует request_id.")
        status = VoiceStatus(path=status_path, mode="gemini")
        status.update(state="starting")
        bridge = PolygramBridge()
        options = {}
        if request.get("text_model"):
            options["text_model"] = request["text_model"]
        response = asyncio.run(
            runner(
                bridge,
                status,
                str(request.get("text", "")),
                request.get("history") or [],
                **options,
            )
        )
        payload = {
            "schema_version": 1,
            "request_id": request_id,
            "state": "completed",
            "response": response,
            "error": "",
        }
        code = 0
    except Exception as exc:
        payload = {
            "schema_version": 1,
            "request_id": request_id,
            "state": "error",
            "response": "",
            "error": safe_error(exc),
        }
        code = 1
    payload["pid"] = os.getpid()
    payload["updated_at"] = datetime.now(timezone.utc).isoformat()
    write_json_atomic(result_path, payload)
    try:
        status_path.unlink(missing_ok=True)
    except OSError:
        pass
    return code
