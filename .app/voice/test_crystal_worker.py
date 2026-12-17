"""Изолированные проверки генерации без сети и секретов в результатах."""

import base64
import json
import os
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from crystal_worker import atomic_json, redact, run


class CrystalWorkerTests(unittest.TestCase):
    def test_packaging_passes_exact_input_image_to_gemini(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "source.png"
            output = root / "boxed.png"
            source.write_bytes(b"exact-source-image")
            calls = []

            class Models:
                def generate_content(self, **kwargs):
                    calls.append(kwargs)
                    return SimpleNamespace(parts=[SimpleNamespace(
                        inline_data=SimpleNamespace(data=base64.b64decode("aVBORw=="))
                    )])

            client = SimpleNamespace(models=Models())
            task = {
                "schema_version": 1, "operation": "package", "provider": "gemini",
                "model": "gemini-2.5-flash-image", "prompt": "Preserve crystal",
                "input_path": str(source), "output_path": str(output),
            }
            with patch.dict(os.environ, {"GEMINI_API_KEY": "test-key"}, clear=False):
                with patch("google.genai.Client", return_value=client):
                    run(task)
            self.assertEqual(output.read_bytes(), b"iPNG")
            parts = calls[0]["contents"][0].parts
            self.assertEqual(parts[1].inline_data.data, b"exact-source-image")
            self.assertEqual(calls[0]["config"].response_modalities, ["IMAGE"])

    def test_litellm_generation_uses_configured_endpoint(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "crystal.png"
            encoded = base64.b64encode(b"image-bytes").decode("ascii")
            calls = []

            class Response:
                def __enter__(self):
                    return self

                def __exit__(self, *args):
                    return False

                def read(self):
                    return json.dumps({"data": [{"b64_json": encoded}]}).encode("utf-8")

            def fake_open(http_request, timeout):
                calls.append((http_request.full_url, timeout))
                return Response()

            task = {
                "schema_version": 1, "operation": "mine", "provider": "litellm",
                "model": "local/image", "base_url": "http://127.0.0.1:4000/v1",
                "prompt": "Crystal", "output_path": str(output),
            }
            with patch("urllib.request.urlopen", fake_open):
                run(task)
            self.assertEqual(output.read_bytes(), b"image-bytes")
            self.assertEqual(calls[0][0], "http://127.0.0.1:4000/v1/images/generations")

    def test_nim_flux_uses_live_schema_and_success(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "crystal.download"
            calls = []

            class Response:
                def __enter__(self):
                    return self

                def __exit__(self, *args):
                    return False

                def read(self):
                    return json.dumps({"artifacts": [{
                        "finishReason": "SUCCESS",
                        "base64": base64.b64encode(b"nim-image").decode("ascii"),
                    }]}).encode("utf-8")

            def fake_open(http_request, timeout):
                calls.append((http_request.full_url, json.loads(http_request.data.decode("utf-8"))))
                return Response()

            task = {
                "schema_version": 1, "operation": "mine", "provider": "litellm",
                "model": "black-forest-labs/flux.2-klein-4b", "base_url": "http://127.0.0.1:4000",
                "prompt": "Polished gemstone", "output_path": str(output),
            }
            with patch.dict(os.environ, {"NVIDIA_API_KEY": "nim-test-key"}, clear=False):
                with patch("urllib.request.urlopen", fake_open):
                    run(task)
            self.assertEqual(output.read_bytes(), b"nim-image")
            self.assertEqual(calls[0][0], "https://ai.api.nvidia.com/v1/genai/black-forest-labs/flux.2-klein-4b")
            self.assertEqual(calls[0][1]["cfg_scale"], 1)
            self.assertEqual(calls[0][1]["steps"], 4)
            self.assertNotIn("mode", calls[0][1])

    def test_nim_content_filtered_is_not_success(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "crystal.download"

            class Response:
                def __enter__(self):
                    return self

                def __exit__(self, *args):
                    return False

                def read(self):
                    return json.dumps({"artifacts": [{"finishReason": "CONTENT_FILTERED", "base64": ""}]}).encode("utf-8")

            task = {
                "schema_version": 1, "operation": "mine", "provider": "litellm",
                "model": "black-forest-labs/flux.2-klein-4b", "base_url": "http://127.0.0.1:4000",
                "prompt": "Gemstone", "output_path": str(output),
            }
            with patch.dict(os.environ, {"NVIDIA_API_KEY": "nim-test-key"}, clear=False):
                with patch("urllib.request.urlopen", lambda *args, **kwargs: Response()):
                    with self.assertRaisesRegex(RuntimeError, "CONTENT_FILTERED"):
                        run(task)
            self.assertFalse(output.exists())

    def test_atomic_result_and_secret_redaction(self):
        with tempfile.TemporaryDirectory() as directory:
            result = Path(directory) / "result.json"
            atomic_json(result, {"success": True, "error": ""})
            self.assertEqual(json.loads(result.read_text(encoding="utf-8"))["success"], True)
            with patch.dict(os.environ, {"GEMINI_API_KEY": "never-show", "NVIDIA_API_KEY": "nim-secret"}, clear=False):
                self.assertNotIn("never-show", redact("failed with never-show"))
                self.assertNotIn("nim-secret", redact("failed with nim-secret"))

    def test_packaging_without_input_fails_before_provider(self):
        with tempfile.TemporaryDirectory() as directory:
            task = {
                "schema_version": 1, "operation": "package", "provider": "gemini",
                "model": "image", "prompt": "Package",
                "output_path": str(Path(directory) / "boxed.png"),
            }
            with self.assertRaisesRegex(RuntimeError, "Исходный PNG"):
                run(task)


if __name__ == "__main__":
    unittest.main()
