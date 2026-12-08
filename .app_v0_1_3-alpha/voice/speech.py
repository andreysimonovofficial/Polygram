"""Бесплатные голосовые ответы через установленные голоса Windows."""

import subprocess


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
