"""Безопасная обработка PCM16-данных микрофона в callback PortAudio."""

import math
from array import array


def pcm16_level(data):
    """Возвращает громкость 0..1 и корректно разбирает байты CFFI."""
    samples = array("h")
    samples.frombytes(data)
    rms = math.sqrt(sum(sample * sample for sample in samples) / max(1, len(samples)))
    return min(1.0, rms / 32768.0 * 8.0)
