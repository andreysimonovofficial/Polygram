"""Проверка файла индикации Polygram."""

import json
import tempfile
import unittest
from pathlib import Path

from status import VoiceStatus


class VoiceStatusTests(unittest.TestCase):
    def test_writes_heard_text_response_and_microphone_level(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "voice-status.json"
            status = VoiceStatus(path, mode="gemini")
            status.update(state="executing", heard="создай процесс", response="Выполняю")
            status.update(level=0.42)
            payload = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(payload["mode"], "gemini")
            self.assertEqual(payload["state"], "executing")
            self.assertEqual(payload["last_heard"], "создай процесс")
            self.assertEqual(payload["response"], "Выполняю")
            self.assertEqual(payload["level"], 0.42)
            self.assertGreater(payload["pid"], 0)

    def test_preserves_diagnosis_when_state_changes(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "voice-status.json"
            status = VoiceStatus(path)
            status.update(heard="Поли")
            status.update(state="listening")
            payload = json.loads(path.read_text(encoding="utf-8"))
            self.assertEqual(payload["last_heard"], "Поли")
            self.assertEqual(payload["state"], "listening")


if __name__ == "__main__":
    unittest.main()
