"""Локальная Поли: микрофон → офлайн-распознавание → MCP → голосовой ответ."""

import argparse
import json
import math
import queue
from array import array
from pathlib import Path

from agent import WAKE_WORDS, VoiceAgent
from bridge import PolygramBridge
from speech import speak
from status import VoiceStatus


def main():
    """Запускает текстовую проверку или непрерывное прослушивание с пробуждением «Поли»."""
    parser = argparse.ArgumentParser(description="Локальный голосовой посредник Polygram")
    parser.add_argument("--text", help="Выполнить одну команду текстом без микрофона")
    parser.add_argument("--no-speech", action="store_true", help="Не произносить ответы")
    parser.add_argument("--devices", action="store_true", help="Показать звуковые устройства")
    parser.add_argument("--once", action="store_true", help="Завершиться после одной голосовой команды")
    args = parser.parse_args()

    if args.devices:
        import sounddevice

        print(sounddevice.query_devices())
        return

    status = VoiceStatus()
    try:
        if args.text is None:
            status.update(state="starting")
        agent = VoiceAgent(PolygramBridge())
        if args.text is not None:
            reply = agent.execute(args.text)
            print(reply.text)
            speak(reply.text, not args.no_speech)
            return
        listen(agent, status, once=args.once, speech_enabled=not args.no_speech)
    except Exception as exc:
        status.fail(exc)
        print(f"Ошибка Поли: {exc}", flush=True)
        raise SystemExit(1) from exc


def listen(agent, status, once=False, speech_enabled=True):
    """Слушает микрофон только локально и сообщает каждое состояние в Polygram."""
    import sounddevice
    from vosk import KaldiRecognizer, Model, SetLogLevel

    SetLogLevel(-1)
    status.update(state="loading_model")
    model_path = Path(__file__).resolve().parent / "models" / "vosk-model-small-ru-0.22"
    if not model_path.exists():
        raise RuntimeError("Сначала выполните voice\\setup.ps1 для установки русской модели.")
    model = Model(str(model_path))
    recognizer = KaldiRecognizer(model, 16000)
    audio = queue.Queue()
    muted = False
    armed = False

    def callback(indata, frames, time_info, stream_status):
        if not muted:
            samples = array("h", indata)
            rms = math.sqrt(sum(sample * sample for sample in samples) / max(1, len(samples)))
            level = min(1.0, rms / 32768.0 * 8.0)
            status.set_level(level)
            audio.put(bytes(indata))

    def execute(text):
        nonlocal armed, muted
        print(f"Команда: {text}", flush=True)
        status.update(state="executing", heard=text)
        reply = agent.execute(text)
        print(reply.text, flush=True)
        status.update(state="speaking", response=reply.text)
        muted = True
        try:
            speak(reply.text, speech_enabled)
        finally:
            while not audio.empty():
                audio.get_nowait()
            recognizer.Reset()
            muted = False
        armed = False
        status.update(state="listening")
        return once

    print("Поли слушает. Скажите «Поли» и команду. Завершение: Ctrl+C.", flush=True)
    status.update(state="speaking", response="Поли слушает.")
    speak("Поли слушает.", speech_enabled)
    with sounddevice.RawInputStream(
        samplerate=16000,
        blocksize=4000,
        dtype="int16",
        channels=1,
        callback=callback,
    ):
        status.update(state="listening")
        while True:
            data = audio.get()
            if not recognizer.AcceptWaveform(data):
                continue
            text = json.loads(recognizer.Result()).get("text", "").strip()
            if not text:
                continue
            status.update(heard=text)
            print(f"Слышу: {text}", flush=True)
            folded = text.casefold()
            if armed:
                if execute(text):
                    status.update(state="stopped")
                    return
                continue
            wake_word = next(
                (word for word in WAKE_WORDS if folded == word or folded.startswith(f"{word} ")),
                None,
            )
            if wake_word:
                command = text[len(wake_word):].strip()
                if command:
                    if execute(command):
                        status.update(state="stopped")
                        return
                else:
                    armed = True
                    print("Поли слушает команду…", flush=True)
                    status.update(state="armed", response="Слушаю.")
                    speak("Слушаю.", speech_enabled)
                    recognizer.Reset()
                    status.update(state="listening")


if __name__ == "__main__":
    main()
