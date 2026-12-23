"""Поли: локальный голосовой контур или двунаправленный Gemini Live."""

import argparse
import asyncio
import json
import queue
import uuid
from pathlib import Path

from agent import VoiceAgent, command_after_wake_word
from audio import pcm16_level
from bridge import PolygramBridge
from speech import speak
from status import VoiceStatus, write_voice_event


def main():
    """Запускает текстовую проверку или непрерывное прослушивание с пробуждением «Поли»."""
    parser = argparse.ArgumentParser(description="Голосовой посредник Polygram")
    parser.add_argument(
        "--mode",
        choices=("local", "gemini"),
        default="local",
        help="Автономная Поли или облачный Gemini Live",
    )
    parser.add_argument("--text", help="Выполнить одну команду текстом без микрофона")
    parser.add_argument("--request-file", help="JSON текстового поручения Polygram")
    parser.add_argument("--result-file", help="Путь для terminal JSON текстового поручения")
    parser.add_argument("--no-speech", action="store_true", help="Не произносить ответы")
    parser.add_argument("--devices", action="store_true", help="Показать звуковые устройства")
    parser.add_argument("--once", action="store_true", help="Завершиться после одной голосовой команды")
    args = parser.parse_args()

    if args.devices:
        import sounddevice

        print(sounddevice.query_devices())
        return

    status = VoiceStatus(mode=args.mode)
    try:
        if args.text is None:
            status.update(state="starting")
        if args.request_file is not None:
            if args.mode != "gemini":
                raise RuntimeError("Файловые текстовые поручения выполняются в режиме Gemini.")
            from gemini_text import run_text_request

            request_path = Path(args.request_file)
            result_path = Path(args.result_file) if args.result_file else request_path.with_suffix(".result.json")
            raise SystemExit(run_text_request(request_path, result_path))
        bridge = PolygramBridge()
        if args.mode == "gemini":
            if args.text is not None:
                from gemini_text import run_gemini_text

                response = asyncio.run(run_gemini_text(bridge, status, args.text))
                print(response, flush=True)
                return
            from gemini_live import run_gemini_live

            asyncio.run(
                run_gemini_live(
                    bridge,
                    status,
                    speech_enabled=not args.no_speech,
                )
            )
            return
        agent = VoiceAgent(bridge)
        if args.text is not None:
            reply = agent.execute(args.text)
            responses = speak_agent_reply(agent, reply, status, not args.no_speech)
            write_voice_event(uuid.uuid4().hex, args.text, "\n".join(responses))
            return
        listen(agent, status, once=args.once, speech_enabled=not args.no_speech)
    except KeyboardInterrupt:
        status.update(state="stopped")
    except Exception as exc:
        status.fail(exc)
        print(f"Ошибка Поли: {exc}", flush=True)
        raise SystemExit(1) from exc


def speak_agent_reply(agent, reply, status, speech_enabled):
    """Произносит ответ, синхронизируя каждый шаг экскурсии с фокусом и TTS."""
    steps = reply.tour if reply.tour is not None else [None]
    responses = []
    for step in steps:
        if step is not None:
            agent.present_tour_step(step)
        text = step["text"] if step is not None else reply.text
        print(text, flush=True)
        status.update(state="speaking", response=text)
        speak(text, speech_enabled)
        responses.append(text)
    return responses


def listen(agent, status, once=False, speech_enabled=True):
    """Слушает микрофон только локально и сообщает каждое состояние в Polygram."""
    import sounddevice
    from vosk import KaldiRecognizer, SetLogLevel

    from vosk_model import load_model

    SetLogLevel(-1)
    status.update(state="loading_model")
    model_path = Path(__file__).resolve().parent / "models" / "vosk-model-small-ru-0.22"
    if not model_path.exists():
        raise RuntimeError("Сначала выполните voice\\setup.ps1 для установки русской модели.")
    model = load_model(model_path)
    recognizer = KaldiRecognizer(model, 16000)
    audio = queue.Queue()
    muted = False
    armed = False

    def callback(indata, frames, time_info, stream_status):
        if not muted:
            status.set_level(pcm16_level(indata))
            audio.put(bytes(indata))

    def execute(text):
        nonlocal armed, muted
        print(f"Команда: {text}", flush=True)
        status.update(state="executing", heard=text)
        reply = agent.execute(text)
        muted = True
        try:
            responses = speak_agent_reply(agent, reply, status, speech_enabled)
            write_voice_event(uuid.uuid4().hex, text, "\n".join(responses))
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
            if armed:
                if execute(text):
                    status.update(state="stopped")
                    return
                continue
            command = command_after_wake_word(text)
            if command is not None:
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
