"""Проверки голосового ввода без микрофона и облака."""

import io
import json
import os
import tempfile
import time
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

        def record(finished, started, listen):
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

    def test_words_appear_while_the_person_speaks(self):
        class Recognizer:
            heard = 0

            def AcceptWaveform(self, chunk):
                self.heard += 1
                return self.heard == 2

            def PartialResult(self):
                return json.dumps({"partial": "добрый" if self.heard == 1 else "как дела"})

            def Result(self):
                return json.dumps({"text": "добрый день"})

        shown = []
        with patch.object(dictation, "SHOW_EVERY", 0):
            words = dictation.LiveWords(shown.append, Recognizer)
            for _ in range(3):
                words.add(b"sound")
            for _ in range(200):
                if len(shown) == 3:
                    break
                time.sleep(0.01)
            words.close()
        self.assertEqual(shown, ["добрый", "добрый день", "добрый день как дела"])
        self.assertFalse(words.thread.is_alive())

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
