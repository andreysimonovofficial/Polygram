"""Изолированная генерация изображения для шаблонов Polygram.

Задание читается из request.json, terminal result атомарно появляется в result.json.
Секреты берутся только из environment и вырезаются из любых ошибок.
"""

import argparse
import base64
import json
import os
import uuid
from pathlib import Path
from urllib import error, request


MINE_PROMPT = "A polished gemstone with clearly visible facets on a plain dark gray background, soft studio lighting, centered product photograph, no text."


def atomic_json(path, payload):
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")
    os.replace(temporary, path)


def redact(text):
    result = str(text)
    for variable in ("GEMINI_API_KEY", "GOOGLE_API_KEY", "LITELLM_API_KEY", "NVIDIA_API_KEY"):
        secret = os.environ.get(variable, "")
        if secret:
            result = result.replace(secret, "<redacted>")
    return result


def write_image(path, data):
    if not isinstance(data, bytes) or not data:
        raise RuntimeError("Модель завершилась без данных изображения.")
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_bytes(data)
    os.replace(temporary, path)


def gemini_image(task, input_path):
    from google import genai
    from google.genai import types

    client = genai.Client(
        api_key=os.environ.get("GEMINI_API_KEY"),
        http_options={"api_version": "v1beta", "timeout": 240000},
    )
    prompt = task["prompt"]
    if input_path is not None:
        prompt += "\nPreserve the exact same crystal from the supplied image. Place that same crystal inside an elegant open presentation box, entire crystal visible, no text or watermark."
        contents = [types.Content(role="user", parts=[
            types.Part(text=prompt),
            types.Part.from_bytes(data=input_path.read_bytes(), mime_type="image/png"),
        ])]
    else:
        contents = prompt
    response = client.models.generate_content(
        model=task["model"],
        contents=contents,
        config=types.GenerateContentConfig(response_modalities=["IMAGE"]),
    )
    parts = getattr(response, "parts", None)
    if parts is None:
        parts = []
        for candidate in getattr(response, "candidates", []) or []:
            content = getattr(candidate, "content", None)
            parts.extend(getattr(content, "parts", []) or [])
    for part in parts or []:
        inline = getattr(part, "inline_data", None)
        if inline is not None and getattr(inline, "data", None):
            data = inline.data
            if isinstance(data, str):
                data = base64.b64decode(data)
            return data
    raise RuntimeError("Gemini завершилась без изображения.")


def endpoint(base_url, suffix):
    base = (base_url or "http://127.0.0.1:4000").rstrip("/")
    if base.endswith("/v1"):
        base = base[:-3]
    return base + "/v1" + suffix


def headers():
    key = os.environ.get("LITELLM_API_KEY", "")
    return {"Authorization": f"Bearer {key}"} if key else {}


def decode_openai_response(response):
    payload = json.loads(response.decode("utf-8"))
    encoded = payload.get("data", [{}])[0].get("b64_json")
    if not encoded:
        raise RuntimeError("LiteLLM завершился без b64_json изображения.")
    return base64.b64decode(encoded)


def nim_flux_image(task, input_path):
    """Бесплатный hosted NIM FLUX: generation, без Preview editing."""
    if input_path is not None:
        raise RuntimeError("NIM Free Preview не редактирует произвольный PNG; Упаковка выполняется локально рамкой.")
    model = task["model"]
    if model not in ("black-forest-labs/flux.2-klein-4b", "black-forest-labs/flux-3-image-klein"):
        raise RuntimeError(f"Для NIM visual endpoint не настроен адаптер модели {model}.")
    # Даже если сохранён локальный LiteLLM URL, hosted FLUX вызывается только
    # через его настоящий NIM visual endpoint, а не OpenAI images proxy.
    configured_base = task.get("base_url") or ""
    base = (configured_base if "ai.api.nvidia.com" in configured_base else "https://ai.api.nvidia.com").rstrip("/")
    key = os.environ.get("NVIDIA_API_KEY") or os.environ.get("LITELLM_API_KEY", "")
    if not key:
        raise RuntimeError("Для NIM нужен NVIDIA_API_KEY или сохранённый LiteLLM key.")
    payload = {
        "prompt": task["prompt"], "width": 1024, "height": 1024,
        "steps": 4 if model.endswith("flux.2-klein-4b") else 50,
        "samples": 1,
        "cfg_scale": 1 if model.endswith("flux.2-klein-4b") else 3.5,
    }
    http_request = request.Request(
        base + "/v1/genai/" + model,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json", "Accept": "application/json"},
        method="POST",
    )
    try:
        with request.urlopen(http_request, timeout=240) as response:
            payload = json.loads(response.read().decode("utf-8"))
    except error.HTTPError as exc:
        detail = exc.read().decode("utf-8", errors="replace")[:1000]
        raise RuntimeError(f"NIM HTTP {exc.code}: {detail}") from exc
    artifacts = payload.get("artifacts") or []
    if not artifacts:
        raise RuntimeError("NIM завершился без изображения.")
    artifact = artifacts[0]
    if artifact.get("finishReason") != "SUCCESS":
        raise RuntimeError(f"NIM не создал изображение: {artifact.get('finishReason')}.")
    data = base64.b64decode(artifact.get("base64") or "")
    if not data:
        raise RuntimeError("NIM вернул пустое изображение.")
    return data


def litellm_image(task, input_path):
    if task.get("model") in ("black-forest-labs/flux.2-klein-4b", "black-forest-labs/flux-3-image-klein"):
        return nim_flux_image(task, input_path)
    if "ai.api.nvidia.com" in (task.get("base_url") or ""):
        return nim_flux_image(task, input_path)
    if input_path is None:
        body = json.dumps({
            "model": task["model"], "prompt": task["prompt"],
            "response_format": "b64_json", "size": "1024x1024",
        }).encode("utf-8")
        http_request = request.Request(
            endpoint(task.get("base_url"), "/images/generations"), data=body,
            headers={**headers(), "Content-Type": "application/json"}, method="POST",
        )
    else:
        boundary = "----Polygram" + uuid.uuid4().hex
        chunks = []

        def field(name, value):
            chunks.extend([
                f"--{boundary}\r\n".encode(),
                f'Content-Disposition: form-data; name="{name}"\r\n\r\n'.encode(),
                str(value).encode("utf-8"), b"\r\n",
            ])

        field("model", task["model"])
        field("prompt", task["prompt"] + "\nPreserve the exact same crystal and place it inside an elegant open presentation box.")
        field("response_format", "b64_json")
        field("size", "1024x1024")
        chunks.extend([
            f"--{boundary}\r\n".encode(),
            b'Content-Disposition: form-data; name="image"; filename="crystal.png"\r\n',
            b"Content-Type: image/png\r\n\r\n", input_path.read_bytes(), b"\r\n",
            f"--{boundary}--\r\n".encode(),
        ])
        http_request = request.Request(
            endpoint(task.get("base_url"), "/images/edits"), data=b"".join(chunks),
            headers={**headers(), "Content-Type": f"multipart/form-data; boundary={boundary}"}, method="POST",
        )
    try:
        with request.urlopen(http_request, timeout=240) as response:
            return decode_openai_response(response.read())
    except error.HTTPError as exc:
        detail = exc.read().decode("utf-8", errors="replace")[:1000]
        raise RuntimeError(f"LiteLLM HTTP {exc.code}: {detail}") from exc


def run(task):
    if task.get("schema_version") != 1:
        raise RuntimeError("Неподдерживаемая версия задания.")
    operation = task.get("operation")
    if operation not in ("mine", "package"):
        raise RuntimeError("Неподдерживаемая операция генерации.")
    if not str(task.get("model", "")).strip():
        raise RuntimeError("Модель изображений не выбрана.")
    output_path = Path(task["output_path"])
    input_path = Path(task["input_path"]) if task.get("input_path") else None
    if operation == "package" and (input_path is None or not input_path.is_file()):
        raise RuntimeError("Исходный PNG кристалла не найден.")
    provider = task.get("provider")
    if provider == "gemini":
        data = gemini_image(task, input_path)
    elif provider == "litellm":
        data = litellm_image(task, input_path)
    else:
        raise RuntimeError("Неизвестный провайдер изображений.")
    write_image(output_path, data)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--request", required=True)
    parser.add_argument("--result", required=True)
    args = parser.parse_args()
    request_path = Path(args.request)
    result_path = Path(args.result)
    try:
        task = json.loads(request_path.read_text(encoding="utf-8"))
        run(task)
        atomic_json(result_path, {"success": True, "error": ""})
        return 0
    except Exception as exc:
        message = redact(exc)
        try:
            atomic_json(result_path, {"success": False, "error": message})
        finally:
            print(message, flush=True)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
