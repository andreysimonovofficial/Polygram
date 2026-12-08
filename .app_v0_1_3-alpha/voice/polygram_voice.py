"""Локальная Поли: микрофон → офлайн-распознавание → MCP → голосовой ответ."""

import argparse
import json
import queue
from pathlib import Path

from agent import WAKE_WORDS, VoiceAgent
from bridge import PolygramBridge
from speech import speak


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

    agent = VoiceAgent(PolygramBridge())
    if args.text is not None:
        reply = agent.execute(args.text)
        print(reply.text)
        speak(reply.text, not args.no_speech)
        return

    listen(agent, once=args.once, speech_enabled=not args.no_speech)


def listen(agent, once=False, speech_enabled=True):
    """Слушает микрофон только локально и выполняет команды после обращения «Поли»."""
    import sounddevice
    from vosk import KaldiRecognizer, Model, SetLogLevel

    SetLogLevel(-1)
    model_path = Path(__file__).resolve().parent / "models" / "vosk-model-small-ru-0.22"
    if not model_path.exists():
        raise RuntimeError("Сначала выполните voice\\setup.ps1 для установки русской модели.")
    model = Model(str(model_path))
    recognizer = KaldiRecognizer(model, 16000)
    audio = queue.Queue()
    muted = False
    armed = False

    def callback(indata, frames, time_info, status):
        if not muted:
            audio.put(bytes(indata))

    def execute(text):
        nonlocal armed, muted
        print(f"Команда: {text}", flush=True)
        reply = agent.execute(text)
        print(reply.text, flush=True)
        muted = True
        try:
            speak(reply.text, speech_enabled)
        finally:
            while not audio.empty():
                audio.get_nowait()
            recognizer.Reset()
            muted = False
        armed = False
        return once

    print("Поли слушает. Скажите «Поли» и команду. Завершение: Ctrl+C.", flush=True)
    speak("Поли слушает.", speech_enabled)
    with sounddevice.RawInputStream(
        samplerate=16000,
        blocksize=4000,
        dtype="int16",
        channels=1,
        callback=callback,
    ):
        while True:
            data = audio.get()
            if not recognizer.AcceptWaveform(data):
                continue
            text = json.loads(recognizer.Result()).get("text", "").strip()
            if not text:
                continue
            folded = text.casefold()
            if armed:
                if execute(text):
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
                        return
                else:
                    armed = True
                    print("Поли слушает команду…", flush=True)
                    speak("Слушаю.", speech_enabled)
                    recognizer.Reset()


if __name__ == "__main__":
    main()
