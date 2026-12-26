"""Проверки голосового ввода без микрофона и облака."""

import io
import json
import os
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import patch

import dictation


class HeldStream:
    """Поток закрывается, когда человек нажимает «Готово»."""

    def __init__(self):
        self.closed_by_person = threading.Event()

    def read(self):
        self.closed_by_person.wait(5)
        return ""


class DictationTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.result = Path(folder.name) / "dictation.json"

    def read(self):
        return json.loads(self.result.read_text(encoding="utf-8"))

    def test_listens_until_the_person_finishes(self):
        stream = HeldStream()
        states = []

        def record(finished, started):
            started()
            states.append(self.read()["state"])
            self.assertFalse(finished.is_set())
            stream.closed_by_person.set()
            self.assertTrue(finished.wait(5))
            return b"sound"

        with (
            patch.object(dictation, "record", record),
            patch.object(dictation, "recognize", lambda sound: ("Привет", "")),
        ):
            self.assertEqual(dictation.serve_dictation(stream, self.result), 0)
        self.assertEqual(states, ["listening"])
        self.assertEqual(self.read(), {"state": "completed", "text": "Привет", "notice": ""})

    def test_missing_microphone_is_explained_without_the_key(self):
        def record(*_):
            raise RuntimeError("Микрофон недоступен: secret-key")

        with (
            patch.dict(os.environ, {"GEMINI_API_KEY": "secret-key"}),
            patch.object(dictation, "record", record),
        ):
            self.assertEqual(dictation.serve_dictation(io.StringIO(""), self.result), 1)
        self.assertEqual(self.read(), {"state": "error", "notice": "Микрофон недоступен: ***"})

    def test_speech_is_not_lost_without_gemini_and_the_person_knows(self):
        def broken(_):
            raise OSError("нет сети")

        with patch.dict(os.environ, {"GEMINI_API_KEY": "key"}):
            self.assertEqual(dictation.recognize(b"", lambda _: "точно", broken), ("точно", ""))
            text, notice = dictation.recognize(b"", broken, lambda _: "примерно")
            self.assertEqual(text, "примерно")
            self.assertIn("Проверьте текст", notice)
        with patch.dict(os.environ, {"GEMINI_API_KEY": ""}):
            text, notice = dictation.recognize(b"", broken, lambda _: "здесь")
            self.assertEqual(text, "здесь")
            self.assertIn("ключом", notice)


if __name__ == "__main__":
    unittest.main()
