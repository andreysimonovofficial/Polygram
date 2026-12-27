"""Безопасная обработка PCM16-данных микрофона в callback PortAudio."""

import math
from array import array


class Resampler:
    """Переводит поток моно PCM16 с одной частоты на другую, без щелчков между фрагментами."""

    def __init__(self, source, target):
        self.source = source
        self.target = target
        self.previous = 0
        # Место следующего отсчёта между прошлым и новым, в долях 1/target.
        self.position = 0

    def convert(self, data):
        if self.source == self.target:
            return data
        samples = array("h")
        samples.frombytes(data)
        if self.source > self.target:
            # Соседние отсчёты сглаживаются, чтобы понижение частоты не добавило свиста.
            samples = [(left + right) // 2 for left, right in zip(samples, [*samples[1:], samples[-1]])]
        result = array("h")
        previous, position = self.previous, self.position
        for sample in samples:
            while position < self.target:
                result.append(previous + (sample - previous) * position // self.target)
                position += self.source
            position -= self.target
            previous = sample
        self.previous, self.position = previous, position
        return result.tobytes()


def refresh_devices():
    """Наушники могли подключить, пока помощник ждал поручения."""
    import sounddevice

    sounddevice._terminate()
    sounddevice._initialize()


def open_stream(create, wanted, own_rate, prepare):
    """Включает звук на нужной частоте, а если устройство её не умеет — на его собственной."""
    failure = None
    for rate in dict.fromkeys((wanted, int(own_rate), 48000, 44100)):
        stream = None
        try:
            stream = create(samplerate=rate, blocksize=rate // 20, dtype="int16", channels=1)
            # Первый звук может прийти сразу после запуска.
            prepare(rate)
            stream.start()
            return stream
        except Exception as exc:
            failure = failure or exc
            if stream is not None:
                stream.close()
    raise failure


RING_TONE = 425


def phone_ring(rate=24000, seconds=0.8, pause=1.6, volume=0.08):
    """Гудок как в телефоне и пауза после него: моно PCM16 с плавными краями, чтобы не щёлкал."""
    count, edge = int(rate * seconds), rate * 0.1
    tone = array("h", (
        int(32767 * volume * min(1.0, index / edge, (count - index) / edge) * math.sin(2 * math.pi * RING_TONE * index / rate))
        for index in range(count)
    ))
    return tone.tobytes() + bytes(int(rate * pause) * 2)


def without_ring(data, rate):
    """Убирает из микрофона гудок, пришедший из колонок: слова, сказанные поверх него, остаются."""
    samples = array("h")
    samples.frombytes(data)
    if not samples:
        return data
    step = 2 * math.pi * RING_TONE / rate
    waves = [(math.sin(step * index), math.cos(step * index)) for index in range(len(samples))]
    sine = 2 * sum(sample * wave[0] for sample, wave in zip(samples, waves)) / len(samples)
    cosine = 2 * sum(sample * wave[1] for sample, wave in zip(samples, waves)) / len(samples)
    return array("h", (
        max(-32768, min(32767, round(sample - sine * wave[0] - cosine * wave[1])))
        for sample, wave in zip(samples, waves)
    )).tobytes()


def pcm16_level(data):
    """Возвращает громкость 0..1 и корректно разбирает байты CFFI."""
    samples = array("h")
    samples.frombytes(data)
    rms = math.sqrt(sum(sample * sample for sample in samples) / max(1, len(samples)))
    return min(1.0, rms / 32768.0 * 8.0)
