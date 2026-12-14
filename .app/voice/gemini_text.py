"""Одноразовые текстовые поручения Поли через Gemini Live TEXT без микрофона."""

import asyncio
import json
import os
from datetime import datetime, timezone
from pathlib import Path

from bridge import PolygramBridge
from gemini_live import MODEL, SYSTEM_INSTRUCTION, safe_error
from gemini_tools import GeminiToolExecutor, declarations
from status import VoiceStatus, write_json_atomic


def connection_config():
    """Текстовая сессия использует те же инструкции и инструменты, но не аудио."""
    return {
        "response_modalities": ["TEXT"],
        "system_instruction": SYSTEM_INSTRUCTION,
        "tools": declarations(),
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


async def consume_text_session(session, tools, status, text, history=None):
    """Принимает текст и function calls до завершения одного turn."""
    await session.send_client_content(
        turns=_turns(history, text),
        turn_complete=True,
    )
    fragments = []
    completed = False
    async for response in session.receive():
        content = getattr(response, "server_content", None)
        if content is not None:
            model_turn = getattr(content, "model_turn", None)
            for part in getattr(model_turn, "parts", None) or []:
                fragment = getattr(part, "text", None)
                if fragment and not getattr(part, "thought", False):
                    fragments.append(fragment)
                    status.update(state="speaking", response="".join(fragments))
            completed = completed or bool(getattr(content, "turn_complete", False))

        tool_call = getattr(response, "tool_call", None)
        if tool_call is not None:
            from google.genai import types

            function_responses = []
            for call in getattr(tool_call, "function_calls", None) or []:
                result = await tools.execute(call.name, getattr(call, "args", None) or {})
                function_responses.append(
                    types.FunctionResponse(id=call.id, name=call.name, response=result)
                )
            if function_responses:
                await session.send_tool_response(function_responses=function_responses)
        if completed:
            break

    response_text = "".join(fragments).strip()
    if not response_text:
        raise RuntimeError("Gemini завершила текстовый ответ без содержимого.")
    return response_text


async def run_gemini_text(bridge, status, text, history=None):
    """Выполняет одно поручение без автоматического повтора после сбоя."""
    if not (os.environ.get("GEMINI_API_KEY") or os.environ.get("GOOGLE_API_KEY")):
        raise RuntimeError("Введите GEMINI_API_KEY в настройках Поли.")
    if not text.strip():
        raise RuntimeError("Введите текст поручения для Поли.")

    from google import genai

    client = genai.Client(http_options={"api_version": "v1beta"})
    tools = GeminiToolExecutor(bridge, status)
    async with client.aio.live.connect(model=MODEL, config=connection_config()) as session:
        return await consume_text_session(session, tools, status, text.strip(), history)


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
        response = asyncio.run(
            runner(
                bridge,
                status,
                str(request.get("text", "")),
                request.get("history") or [],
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
