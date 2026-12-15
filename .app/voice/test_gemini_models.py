"""Каталог моделей проверяется локально, без обращения к Gemini API."""

import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from gemini_models import fetch_models, main


class FakeResponse:
    def __init__(self, payload):
        self.payload = payload

    def __enter__(self):
        return self

    def read(self):
        return json.dumps(self.payload).encode("utf-8")

    def __exit__(self, *args):
        return False


class GeminiModelsTests(unittest.TestCase):
    def test_fetch_reads_pages_and_keeps_key_out_of_url(self):
        requests = []

        def open_page(request, timeout):
            requests.append(request)
            if len(requests) == 1:
                return FakeResponse({
                    "models": [{
                        "name": "models/gemini-3.5-flash-lite",
                        "displayName": "Gemini 3.5 Flash-Lite",
                        "supportedGenerationMethods": ["generateContent"],
                    }],
                    "nextPageToken": "next",
                })
            return FakeResponse({
                "models": [{
                    "name": "models/gemini-4-live",
                    "supportedGenerationMethods": ["bidiGenerateContent"],
                }]
            })

        with patch.dict(os.environ, {"GEMINI_API_KEY": "secret-key"}, clear=False):
            models = fetch_models("secret-key", urlopen=open_page)
        self.assertEqual([model["id"] for model in models], ["gemini-3.5-flash-lite", "gemini-4-live"])
        self.assertEqual(len(requests), 2)
        for request in requests:
            self.assertIn("pageSize=100", request.full_url)
            self.assertNotIn("maxPageSize", request.full_url)
            self.assertNotIn("secret-key", request.full_url)
            self.assertEqual(request.headers["X-goog-api-key"], "secret-key")

    def test_main_writes_public_catalog_and_redacts_errors(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "models.json"
            with patch("gemini_models.fetch_models", return_value=[{
                "id": "gemini-3.5-flash-lite",
                "display_name": "Gemini 3.5 Flash-Lite",
                "methods": ["generateContent"],
            }]):
                with patch.dict(os.environ, {"GEMINI_API_KEY": "secret-key"}, clear=False):
                    code = main(["--output", str(output)])
            self.assertEqual(code, 0)
            text = output.read_text(encoding="utf-8")
            self.assertNotIn("secret-key", text)
            self.assertEqual(json.loads(text)["models"][0]["id"], "gemini-3.5-flash-lite")

            with patch("gemini_models.fetch_models", side_effect=RuntimeError("bad secret-key")):
                with patch.dict(os.environ, {"GEMINI_API_KEY": "secret-key"}, clear=False):
                    code = main(["--output", str(output)])
            self.assertEqual(code, 1)
            payload = json.loads(output.read_text(encoding="utf-8"))
            self.assertNotIn("secret-key", payload["error"])
            self.assertIn("[redacted]", payload["error"])


if __name__ == "__main__":
    unittest.main()
