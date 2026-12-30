"""Подавление self-echo с сохранением пользовательского barge-in."""

import difflib
import json
import queue
import re
import threading
import time
from collections import deque
from pathlib import Path


WAIT = "wait"
SUPPRESS = "suppress"
BARGE_IN = "barge_in"
# Прямая просьба остановиться или длинная чужая фраза: им верят без сравнения громкости.
STOP = "stop"
# Столько незнакомых слов подряд — это человек, как бы тихо он ни говорил.
SURE_WORDS = 4
# Одного такого слова хватает, чтобы остановить речь Поли.
STOP_WORDS = {"стоп", "хватит", "подожди", "погоди", "остановись", "тихо", "дальше", "подробнее"}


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


def _was_said(word, assistant_words):
    """Распознаватель слышит речь из колонок с ошибками, поэтому сравнение нечёткое."""
    if word in assistant_words:
        return True
    return len(word) >= 4 and any(
        difflib.SequenceMatcher(None, word, said).ratio() >= 0.7 for said in assistant_words
    )


def speech_decision(text, assistant_text):
    """Перебивание — это слова, которых Поли не говорила. Одно случайное слово не в счёт."""
    words = _words(text)
    if not words:
        return WAIT
    assistant_words = set(_words(assistant_text))
    new = [word for word in words if not _was_said(word, assistant_words)]
    if not new:
        return SUPPRESS
    if STOP_WORDS.intersection(new) or len(new) >= SURE_WORDS and len(new) * 4 >= len(words) * 3:
        return STOP
    if len(new) >= 2 and len(new) * 2 >= len(words):
        return BARGE_IN
    return WAIT


class EchoLevel:
    """Отличает человека от колонок по громкости: эхо не громче того, что сейчас звучит.

    Распознаватель слышит речь из колонок с ошибками, и ошибка похожа на новые слова. Поэтому
    перебить можно, только если микрофон слышит заметно больше обычного эха. В наушниках эха нет,
    и хватает любой речи.
    """

    # Всё измеряется фрагментами по 50 мс.
    WINDOW = 12
    # Настолько звук из колонок может опоздать в микрофон.
    DELAY = 10
    KNOWN = 20
    LOUDER = 1.5
    SILENCE = 0.003

    def __init__(self):
        self.playing = deque([0.0] * (self.WINDOW + self.DELAY), maxlen=self.WINDOW + self.DELAY)
        self.heard = deque(maxlen=self.WINDOW)
        self.shares = deque(maxlen=160)

    def played(self, level):
        self.playing.append(level)

    def add(self, level):
        self.heard.append(level)
        if len(self.heard) < self.WINDOW:
            return
        playing = list(self.playing)
        # Точное опоздание неизвестно, поэтому берётся самое громкое из возможных мест.
        most = max(sum(playing[start:start + self.WINDOW]) for start in range(self.DELAY + 1)) / self.WINDOW
        if most >= self.SILENCE:
            self.shares.append(sum(self.heard) / self.WINDOW / most)

    def known(self):
        """Обычная громкость эха уже измерена."""
        return len(self.shares) >= self.KNOWN + self.DELAY

    def person_speaks(self):
        """Пока обычная громкость эха неизвестна, ошибка распознавания съела бы первую фразу Поли."""
        if not self.known():
            return False
        usual = sorted(list(self.shares)[:-self.DELAY])
        return max(list(self.shares)[-self.DELAY:]) > usual[len(usual) * 3 // 4] * self.LOUDER


class EchoGate:
    """Vosk-gate; при отсутствии модели использует осторожный energy fallback.

    Конец фразы Vosk разбирает до 0,4 с. В основном цикле это останавливало приём речи Поли,
    и её голос пропадал, поэтому слова разбирает отдельный поток.
    """

    # Более старый ответ относится к уже законченной речи.
    FRESH = 1.0

    def __init__(self):
        self.recognizer = None
        self.loud_chunks = 0
        self.heard = queue.Queue()
        self.decided = queue.Queue()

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
            return
        threading.Thread(target=self._work, daemon=True).start()

    def close(self):
        self.heard.put(None)

    def _work(self):
        while (item := self.heard.get()) is not None:
            data, assistant_text, received = item
            decision = self._recognize(data, assistant_text)
            if decision != WAIT:
                self.decided.put((received, decision))

    def process(self, data, assistant_text):
        """Отдаёт звук на разбор и сразу возвращает то, что уже решено о прежнем."""
        if self.recognizer is None:
            return self._energy_decision(data)
        now = time.monotonic()
        self.heard.put((data, assistant_text, now))
        while True:
            try:
                received, decision = self.decided.get_nowait()
            except queue.Empty:
                return WAIT
            if now - received <= self.FRESH:
                return decision

    def _recognize(self, data, assistant_text):
        if self.recognizer.AcceptWaveform(data):
            text = json.loads(self.recognizer.Result()).get("text", "")
            self.recognizer.Reset()
            self.loud_chunks = 0
            return speech_decision(text, assistant_text)
        partial = json.loads(self.recognizer.PartialResult()).get("partial", "")
        decision = speech_decision(partial, assistant_text)
        if decision in (BARGE_IN, STOP):
            self.recognizer.Reset()
            self.loud_chunks = 0
            return decision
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
