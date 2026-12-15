"""Получает актуальный каталог моделей Gemini без сохранения API key."""

import json
import os
import sys
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

from status import write_json_atomic

API_URL = "https://generativelanguage.googleapis.com/v1beta/models"


def fetch_models(api_key, urlopen=urllib.request.urlopen):
    """Читает все страницы каталога и оставляет только публичные поля моделей."""
    models = []
    page_token = None
    while True:
        url = f"{API_URL}?pageSize=100"
        if page_token:
            url += f"&pageToken={page_token}"
        request = urllib.request.Request(url, headers={"x-goog-api-key": api_key})
        with urlopen(request, timeout=30) as response:
            payload = json.load(response)
        for item in payload.get("models", []):
            model_id = str(item.get("name", "")).removeprefix("models/")
            if not model_id:
                continue
            models.append({
                "id": model_id,
                "display_name": item.get("displayName") or model_id,
                "methods": item.get("supportedGenerationMethods") or [],
            })
        page_token = payload.get("nextPageToken")
        if not page_token:
            return models


def main(argv=None):
    args = argv if argv is not None else sys.argv[1:]
    if len(args) != 2 or args[0] != "--output":
        raise SystemExit("Usage: gemini_models.py --output <catalog.json>")
    output = Path(args[1])
    api_key = os.environ.get("GEMINI_API_KEY") or os.environ.get("GOOGLE_API_KEY") or ""
    try:
        if not api_key:
            raise RuntimeError("GEMINI_API_KEY не задан.")
        models = fetch_models(api_key)
        payload = {"schema_version": 1, "models": models, "error": ""}
        code = 0
    except Exception as exc:
        error = str(exc).replace(api_key, "[redacted]")[:500]
        payload = {"schema_version": 1, "models": [], "error": error}
        code = 1
    payload["updated_at"] = datetime.now(timezone.utc).isoformat()
    write_json_atomic(output, payload)
    return code


if __name__ == "__main__":
    raise SystemExit(main())
