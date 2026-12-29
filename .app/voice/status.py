"""Атомарная передача живого состояния Поли в окно Polygram."""

import json
import os
import time
import uuid
from datetime import datetime, timezone
from pathlib import Path


def write_json_atomic(path, payload):
    """Пишет один JSON через уникальный временный файл и атомарную замену."""
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    for attempt in range(3):
        temporary = path.with_name(f"{path.name}.{uuid.uuid4().hex}.tmp")
        try:
            temporary.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")
            temporary.replace(path)
            return
        except OSError:
            temporary.unlink(missing_ok=True)
            if attempt == 2:
                raise
            time.sleep(0.02)


def write_voice_event(event_id, last_heard, response, interrupted=False, usage=None, told=None):
    """Сохраняет финальный turn для дедуплицированного чата в Rust."""
    default = Path(__file__).resolve().parents[1] / "logs" / "poly-events"
    directory = Path(os.environ.get("POLYGRAM_VOICE_EVENTS", default))
    safe_name = "".join(
        character if character.isalnum() or character in "-_." else "_"
        for character in event_id
    )
    payload = {
        "schema_version": 1,
        "event_id": event_id,
        "last_heard": last_heard,
        "response": response,
        "interrupted": interrupted,
        "told": told or [],
        "usage": usage or {},
        "completed_at": datetime.now(timezone.utc).isoformat(),
    }
    # Без собеседника событие относится к Поли, как и раньше.
    if target_id := os.environ.get("POLYGRAM_CALL_TARGET"):
        payload["target_id"] = target_id
    write_json_atomic(directory / f"{safe_name}.json", payload)


class VoiceStatus:
    """Пишет только диагностические данные, без аудио и секретов."""

    def __init__(self, path=None, mode="local"):
        default = Path(__file__).resolve().parents[1] / "logs" / "voice-status.json"
        self.path = Path(path or os.environ.get("POLYGRAM_VOICE_STATUS", default))
        self.mode = mode
        self.state = "stopped"
        self.last_heard = ""
        self.response = ""
        self.error = ""
        self.level = 0.0
        self.last_level_write = 0.0

    def update(self, state=None, heard=None, response=None, error=None, level=None):
        """Обновляет выбранные поля и атомарно заменяет JSON-файл."""
        if state is not None:
            self.state = state
        if heard is not None:
            self.last_heard = heard
        if response is not None:
            self.response = response
        if error is not None:
            self.error = error
        if level is not None:
            self.level = max(0.0, min(1.0, float(level)))
        payload = {
            "mode": self.mode,
            "state": self.state,
            "last_heard": self.last_heard,
            "response": self.response,
            "error": self.error,
            "level": round(self.level, 3),
            "pid": os.getpid(),
            "updated_at": datetime.now(timezone.utc).isoformat(),
        }
        self.path.parent.mkdir(parents=True, exist_ok=True)
        temporary = self.path.with_suffix(".tmp")
        for attempt in range(3):
            try:
                temporary.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")
                temporary.replace(self.path)
                break
            except OSError:
                if attempt == 2:
                    return
                time.sleep(0.02)

    def set_level(self, level):
        """Ограничивает запись индикатора громкости пятью обновлениями в секунду."""
        now = time.monotonic()
        if now - self.last_level_write < 0.2 and abs(level - self.level) < 0.15:
            return
        self.last_level_write = now
        self.update(level=level)

    def fail(self, error):
        """Сохраняет понятную ошибку запуска или микрофона в окно приложения."""
        self.update(state="error", error=str(error))
