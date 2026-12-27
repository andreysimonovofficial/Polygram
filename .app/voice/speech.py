"""Бесплатные голосовые ответы через установленные голоса Windows."""

import io
import os
import subprocess
import wave

from audio import Resampler


def speak(text, enabled=True):
    """Произносит короткий ответ локально, не отправляя текст или голос в облако."""
    if not enabled or not text:
        return
    script = (
        "Add-Type -AssemblyName System.Speech; "
        "$speaker = New-Object System.Speech.Synthesis.SpeechSynthesizer; "
        "$speaker.Rate = 1; "
        "$speaker.Speak($args[0]);"
    )
    subprocess.run(
        ["powershell", "-NoProfile", "-NonInteractive", "-Command", script, text],
        check=False,
        timeout=25,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )


def windows_speech(text):
    """Возвращает русскую речь Windows как моно PCM16 24 кГц."""
    script = (
        "Add-Type -AssemblyName System.Speech; "
        "$speaker = New-Object System.Speech.Synthesis.SpeechSynthesizer; "
        "$voice = $speaker.GetInstalledVoices([Globalization.CultureInfo]'ru-RU') | Select-Object -First 1; "
        "if (-not $voice) { exit 3 }; "
        "$speaker.SelectVoice($voice.VoiceInfo.Name); $speaker.Rate = 1; "
        "$sound = New-Object IO.MemoryStream; $speaker.SetOutputToWaveStream($sound); "
        "$speaker.Speak($env:POLYGRAM_SPEECH); $speaker.SetOutputToNull(); "
        "$bytes = $sound.ToArray(); [Console]::OpenStandardOutput().Write($bytes, 0, $bytes.Length)"
    )
    done = subprocess.run(
        ["powershell", "-NoProfile", "-NonInteractive", "-Command", script],
        env={**os.environ, "POLYGRAM_SPEECH": text},
        capture_output=True,
        check=False,
        timeout=25,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )
    if done.returncode or not done.stdout:
        raise RuntimeError("в Windows нет русского голоса")
    with wave.open(io.BytesIO(done.stdout)) as sound:
        return Resampler(sound.getframerate(), 24000).convert(sound.readframes(sound.getnframes()))
