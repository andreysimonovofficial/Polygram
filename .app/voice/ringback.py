"""Гудки вызова, пока собеседник звонка подключается."""

import array
import math


SAMPLE_RATE = 24000
# Обычный телефонный гудок: 425 Гц, секунда звука и четыре секунды тишины.
FREQUENCY = 425
TONE_SECONDS = 1.0
PAUSE_SECONDS = 4.0
VOLUME = 0.12
# Плавные края, чтобы гудок не щёлкал.
FADE_SECONDS = 0.01


def ringback_cycle():
    """Один гудок с паузой: моно PCM16, 24 кГц."""
    tone = int(SAMPLE_RATE * TONE_SECONDS)
    fade = int(SAMPLE_RATE * FADE_SECONDS)
    samples = array.array("h", bytes(2 * int(SAMPLE_RATE * (TONE_SECONDS + PAUSE_SECONDS))))
    for index in range(tone):
        edge = min(1.0, index / fade, (tone - 1 - index) / fade)
        wave = math.sin(2 * math.pi * FREQUENCY * index / SAMPLE_RATE)
        samples[index] = int(32767 * VOLUME * edge * wave)
    return samples.tobytes()


class Ringback:
    """Повторяет гудки до `stop()`. Без звукового устройства звонок идёт молча."""

    def __init__(self):
        self.cycle = ringback_cycle()
        self.position = 0
        self.stream = None

    def start(self):
        try:
            import sounddevice

            self.stream = sounddevice.RawOutputStream(
                samplerate=SAMPLE_RATE,
                blocksize=1200,
                dtype="int16",
                channels=1,
                callback=self._callback,
            )
            self.stream.start()
        except Exception as exc:
            print(f"Гудки не воспроизводятся: {exc}", flush=True)
            self.stop()

    def stop(self):
        """Обрывает гудок сразу; повторный вызов безопасен."""
        stream, self.stream = self.stream, None
        if stream is None:
            return
        try:
            stream.abort()
            stream.close()
        except Exception:
            pass

    def _callback(self, outdata, frames, time_info, stream_status):
        required = len(outdata)
        data = bytearray()
        while len(data) < required:
            chunk = self.cycle[self.position : self.position + required - len(data)]
            data.extend(chunk)
            self.position = (self.position + len(chunk)) % len(self.cycle)
        outdata[:] = bytes(data)
