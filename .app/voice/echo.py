"""Подавление self-echo с сохранением пользовательского barge-in."""

import difflib
import json
import re
from pathlib import Path


WAIT = "wait"
SUPPRESS = "suppress"
BARGE_IN = "barge_in"


def _words(text):
    return re.findall(r"[\w]+", (text or "").casefold(), flags=re.UNICODE)


def is_self_echo(candidate, assistant_text):
    """Распознаёт фрагмент собственной речи, не блокируя новую команду."""
    candidate_words = _words(candidate)
    assistant_words = _words(assistant_text)
    if len(candidate_words) < 2 or len(assistant_words) < 2:
        return False
    candidate_text = " ".join(candidate_words)
    assistant_text = " ".join(assistant_words)
    if len(candidate_text) < 10 or len(assistant_text) < 10:
        return False
    if candidate_text in assistant_text or assistant_text in candidate_text:
        return True
    candidate_set = set(candidate_words)
    assistant_set = set(assistant_words)
    if len(candidate_set) >= 2 and candidate_set.issubset(assistant_set):
        return True
    return difflib.SequenceMatcher(None, candidate_text, assistant_text).ratio() >= 0.82


class EchoGate:
    """Vosk-gate; при отсутствии модели использует осторожный energy fallback."""

    def __init__(self):
        self.recognizer = None
        self.loud_chunks = 0

    def start(self):
        model_path = Path(__file__).resolve().parent / "models" / "vosk-model-small-ru-0.22"
        if not model_path.exists():
            return
        try:
            from vosk import KaldiRecognizer, SetLogLevel

            from vosk_model import load_model

            SetLogLevel(-1)
            self.recognizer = KaldiRecognizer(load_model(model_path), 16000)
        except Exception:
            self.recognizer = None

    def process(self, data, assistant_text):
        if self.recognizer is None:
            return self._energy_decision(data)
        if self.recognizer.AcceptWaveform(data):
            text = json.loads(self.recognizer.Result()).get("text", "")
            self.recognizer.Reset()
            self.loud_chunks = 0
            return SUPPRESS if is_self_echo(text, assistant_text) else (BARGE_IN if text.strip() else WAIT)
        partial = json.loads(self.recognizer.PartialResult()).get("partial", "")
        if partial and not is_self_echo(partial, assistant_text):
            self.recognizer.Reset()
            self.loud_chunks = 0
            return BARGE_IN
        return WAIT

    def _energy_decision(self, data):
        from audio import pcm16_level

        # Fallback только при отсутствии Vosk: громкая речь всё ещё может
        # прервать ответ, а тихий playback не уходит в Live как новая команда.
        self.loud_chunks = self.loud_chunks + 1 if pcm16_level(data) >= 0.45 else 0
        if self.loud_chunks >= 3:
            self.loud_chunks = 0
            return BARGE_IN
        return WAIT
