"""Одноразовые текстовые поручения Поли через текстовую Gemini-модель без микрофона."""

import asyncio
import copy
import json
import os
import time
from datetime import datetime, timezone
from pathlib import Path

from bridge import PolygramBridge
from gemini_live import safe_error
from poly_rules import SYSTEM_INSTRUCTION, poly_instruction
from gemini_tools import GeminiToolExecutor, declarations, has_tool_error, is_successful_creation
from status import VoiceStatus, write_json_atomic
import attached
import token_count

DEFAULT_TEXT_MODEL = "gemini-3.5-flash-lite"
# Чаще окно всё равно не перерисовывается.
SHOW_EVERY = 0.1
RETRY_DELAYS = (1, 3, 8)
# Разбор разговора для памяти Поли: ответ читает Polygram, инструменты не нужны.
MEMORY = "poly-memory"


def connection_config(system_instruction=None, node_id=None):
    """GenerateContent не использует Live response_modalities и Live-only behavior."""
    if node_id == MEMORY:
        return {"system_instruction": system_instruction}
    tools = declarations(node_id)
    for tool in tools:
        for declaration in tool.get("function_declarations", []):
            declaration.pop("behavior", None)
    return {
        "system_instruction": system_instruction or SYSTEM_INSTRUCTION,
        "tools": tools,
    }


def _turns(history, text):
    """Передаёт текущий запрос ровно один раз и ограничивает историю контекста."""
    from google.genai import types

    turns = []
    for message in history or []:
        content = str(message.get("text", "")).strip()
        if not content:
            continue
        role = "model" if message.get("role") in ("model", "agent") else "user"
        turns.append(types.Content(role=role, parts=[types.Part(text=content)]))
    turns.append(types.Content(role="user", parts=[types.Part(text=text)]))
    return turns


def with_state(state, text):
    """Состояние узла стоит после переписки: её начало не меняется и читается повторно дёшево."""
    return f"{state}\n\nНОВОЕ СООБЩЕНИЕ:\n{text}" if state and text.strip() else text


def is_overloaded(exc):
    """Временный сбой сервиса: тот же запрос через несколько секунд обычно проходит."""
    code = getattr(exc, "code", None) or getattr(exc, "status_code", None)
    message = str(exc).casefold()
    return code in (500, 502, 503, 504) or "overloaded" in message or "unavailable" in message


async def insist(ask, name="Gemini", delays=RETRY_DELAYS):
    """Повторяет один запрос к модели. Действия на карте выполняются между запросами и не повторяются."""
    for delay in delays:
        try:
            return await ask()
        except Exception as exc:
            if not is_overloaded(exc):
                raise
            print(f"{name} перегружен, повтор через {delay} с: {safe_error(exc)}", flush=True)
            await asyncio.sleep(delay)
    try:
        return await ask()
    except Exception as exc:
        if is_overloaded(exc):
            raise RuntimeError(
                f"{name} сейчас перегружен. Запрос повторён {len(delays)} раза, ответа нет. "
                "Напишите ещё раз через несколько минут."
            ) from exc
        raise


async def _stream_answer(models, status, visible, **request):
    """Собирает ответ из частей и показывает готовый текст, пока модель пишет остальное."""
    parts = []
    text = ""
    shown_at = 0.0
    used = None
    async for chunk in await models.generate_content_stream(**request):
        # Каждая часть называет расход с начала ответа: верна последняя.
        used = getattr(chunk, "usage_metadata", None) or used
        for candidate in (chunk.candidates or [])[:1]:
            for part in (candidate.content and candidate.content.parts) or []:
                parts.append(part)
                if part.text and not part.thought:
                    text += part.text
        if visible and text.strip() and time.monotonic() - shown_at >= SHOW_EVERY:
            shown_at = time.monotonic()
            status.update(state="speaking", response=text)
    if used is not None:
        token_count.add(status, token_count.of_gemini(used))
    return parts, text.strip()


async def consume_text_model(models, tools, status, text, history=None, text_model=None, system_instruction=None, files=None):
    """Выполняет запросы к модели и function calls до финального текстового ответа."""
    from google.genai import types

    contents = _turns(history, text)
    contents[-1].parts.extend(attached.for_gemini(attached.read(files or [])))
    model = text_model or os.environ.get("POLYGRAM_GEMINI_TEXT_MODEL", DEFAULT_TEXT_MODEL)
    creation_completed = False
    tool_failed = False
    for _ in range(16):
        # После создания объектов ответ заменяется на «Готово.», показывать его текст незачем.
        visible = not creation_completed or tool_failed
        parts, response_text = await insist(lambda: _stream_answer(
            models,
            status,
            visible=visible,
            model=model,
            contents=contents,
            config=connection_config(system_instruction, getattr(tools, "source_node_id", None)),
        ))
        function_calls = [part.function_call for part in parts if part.function_call]
        if function_calls:
            status.update(state="executing", response="")
            contents.append(types.Content(role="model", parts=parts))
            response_parts = []
            for call in function_calls:
                result = await tools.execute(call.name, getattr(call, "args", None) or {})
                creation_completed |= is_successful_creation(call.name, result)
                tool_failed |= has_tool_error(result)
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

        if not response_text:
            raise RuntimeError("Gemini завершила текстовый ответ без содержимого.")
        if creation_completed and not tool_failed:
            response_text = "Готово."
        status.update(state="speaking", response=response_text)
        return response_text
    raise RuntimeError("Превышено число шагов текстового поручения; команды не повторялись.")


async def run_gemini_text(bridge, status, text, history=None, text_model=None, system_instruction=None, source_node_id=None, hop=0, files=None):
    """Выполняет одно поручение."""
    if not (os.environ.get("GEMINI_API_KEY") or os.environ.get("GOOGLE_API_KEY")):
        raise RuntimeError("Введите ключ Gemini в настройках Поли.")
    if not text.strip():
        raise RuntimeError("Введите текст поручения для Поли.")

    from google import genai

    client = genai.Client(http_options={"api_version": "v1beta"})
    tools = GeminiToolExecutor(bridge, status, source_node_id=source_node_id, hop=hop)
    return await consume_text_model(
        client.aio.models,
        tools,
        status,
        text.strip(),
        history,
        text_model=text_model,
        system_instruction=system_instruction,
        files=files,
    )


async def run_litellm_text(bridge, status, text, history=None, text_model=None, base_url=None, system_instruction=None, source_node_id=None, hop=0, files=None):
    """OpenAI-compatible tool calling через LiteLLM."""
    import urllib.request

    model = text_model or os.environ.get("LITELLM_TEXT_MODEL")
    if not model:
        raise RuntimeError("Выберите текстовую LiteLLM-модель.")
    base = (base_url or os.environ.get("LITELLM_BASE_URL", "http://127.0.0.1:4000")).rstrip("/")
    if base.endswith("/v1"):
        base = base[:-3]
    url = base + "/v1/chat/completions"
    declarations_flat = []
    for group in connection_config(system_instruction, source_node_id).get("tools", []):
        for declaration in group.get("function_declarations", []):
            declarations_flat.append({"type": "function", "function": {
                "name": declaration["name"], "description": declaration.get("description", ""),
                "parameters": declaration.get("parameters", {}),
            }})
    messages = [{"role": "system", "content": system_instruction or SYSTEM_INSTRUCTION}]
    for message in history or []:
        content = str(message.get("text", "")).strip()
        if content:
            messages.append({"role": "assistant" if message.get("role") in ("model", "agent") else "user", "content": content})
    parts = attached.for_openai(attached.read(files or []))
    messages.append({"role": "user", "content": [{"type": "text", "text": text.strip()}, *parts] if parts else text.strip()})
    tools = GeminiToolExecutor(bridge, status, source_node_id=source_node_id, hop=hop)
    creation_completed = False
    tool_failed = False
    headers = {"Content-Type": "application/json"}
    key = os.environ.get("LITELLM_API_KEY", "")
    if key:
        headers["Authorization"] = f"Bearer {key}"
    for _ in range(16):
        payload = json.dumps({"model": model, "messages": messages, **({"tools": declarations_flat} if declarations_flat else {})}).encode("utf-8")
        http_request = urllib.request.Request(url, data=payload, headers=headers, method="POST")
        try:
            raw = await insist(
                lambda: asyncio.to_thread(lambda: urllib.request.urlopen(http_request, timeout=145).read()), "LiteLLM"
            )
        except Exception as exc:
            raise RuntimeError(f"LiteLLM недоступен или вернул ошибку: {safe_error(exc)}") from exc
        response = json.loads(raw.decode("utf-8"))
        token_count.add(status, token_count.of_openai(response.get("usage")))
        message = response.get("choices", [{}])[0].get("message", {})
        messages.append(message)
        calls = message.get("tool_calls") or []
        if calls:
            for call in calls:
                function = call.get("function", {})
                try:
                    args = json.loads(function.get("arguments") or "{}")
                except json.JSONDecodeError:
                    args = {}
                result = await tools.execute(function.get("name", ""), args)
                creation_completed |= is_successful_creation(function.get("name", ""), result)
                tool_failed |= has_tool_error(result)
                messages.append({"role": "tool", "tool_call_id": call.get("id"), "content": json.dumps(result, ensure_ascii=False)})
            continue
        response_text = str(message.get("content") or "").strip()
        if not response_text:
            raise RuntimeError("LiteLLM завершил текстовый ответ без содержимого.")
        if creation_completed and not tool_failed:
            response_text = "Готово."
        status.update(state="speaking", response=response_text)
        return response_text
    raise RuntimeError("Превышено число шагов LiteLLM-поручения.")


def serve_text_request(stream):
    """Загружается заранее и ждёт одно поручение, звонок или голосовой ввод: загрузка длится дольше самого ответа.

    Поручение приходит одной строкой JSON. Ключи передаются в ней же и не попадают на диск.
    Закрытый поток означает, что Polygram закрыт или помощник больше не нужен.
    """
    from google import genai  # noqa: F401
    from google.genai import types  # noqa: F401

    try:
        import sounddevice  # noqa: F401
    except Exception as exc:
        print(f"Звук недоступен, работают только сообщения: {exc}", flush=True)

    line = stream.readline()
    if not line.strip():
        return 0
    order = json.loads(line)
    os.environ.update(order["environment"])
    if order.get("call"):
        from gemini_live import serve_call

        return serve_call(stream)
    if order.get("dictation"):
        from dictation import serve_dictation

        return serve_dictation(stream, order["dictation"])
    if order.get("meeting"):
        from meeting_call import serve_meeting

        return serve_meeting(stream, order["meeting"])
    return run_text_request(order["request"], order["result"])


def run_text_request(request_path, result_path, runner=run_gemini_text):
    """Всегда оставляет один атомарный terminal JSON с совпадающим request_id."""
    request_path = Path(request_path)
    result_path = Path(result_path)
    request_id = request_path.stem
    target_id = "agent-poly"
    status_path = result_path.with_suffix(".status.json")
    status = None
    try:
        request = json.loads(request_path.read_text(encoding="utf-8"))
        request_id = str(request.get("request_id") or request_id)
        target_id = str(request.get("target_id") or target_id)
        if not request_id:
            raise RuntimeError("В запросе отсутствует request_id.")
        status = VoiceStatus(path=status_path, mode="gemini")
        status.update(state="starting")
        bridge = PolygramBridge()
        options = {}
        if request.get("text_model"):
            options["text_model"] = request["text_model"]
        if request.get("base_url"):
            options["base_url"] = request["base_url"]
        if request.get("system_instruction"):
            options["system_instruction"] = request["system_instruction"]
            options["source_node_id"] = target_id
            options["hop"] = int(request.get("hop") or 0)
        else:
            options["system_instruction"] = poly_instruction(
                request.get("poly_description"), request.get("user_name"), request.get("poly_memory")
            )
        if request.get("files"):
            options["files"] = request["files"]
        selected_runner = run_litellm_text if request.get("provider") == "litellm" and runner is run_gemini_text else runner
        if selected_runner is run_gemini_text:
            options.pop("base_url", None)
        response = asyncio.run(
            selected_runner(
                bridge,
                status,
                with_state(request.get("node_state"), str(request.get("text", ""))),
                request.get("history") or [],
                **options,
            )
        )
        payload = {
            "schema_version": 1,
            "request_id": request_id,
            "target_id": target_id,
            "state": "completed",
            "response": response,
            "error": "",
        }
        code = 0
    except Exception as exc:
        payload = {
            "schema_version": 1,
            "request_id": request_id,
            "target_id": target_id,
            "state": "error",
            "response": "",
            "error": safe_error(exc),
        }
        code = 1
    payload["usage"] = getattr(status, "tokens", None) or {}
    payload["pid"] = os.getpid()
    payload["updated_at"] = datetime.now(timezone.utc).isoformat()
    write_json_atomic(result_path, payload)
    try:
        status_path.unlink(missing_ok=True)
    except OSError:
        pass
    return code
