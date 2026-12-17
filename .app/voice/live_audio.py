"""Полнодуплексный PCM-звук Gemini Live без блокировки цикла событий."""

import asyncio
import queue
import threading
import time

from audio import pcm16_level
from echo import BARGE_IN, SUPPRESS, WAIT, EchoGate


class LiveAudio:
    """Связывает PortAudio с asyncio и поддерживает мгновенное прерывание ответа.

    Вход: моно PCM16, 16 кГц. Выход: моно PCM16, 24 кГц. Очереди ограничены,
    чтобы сетевая задержка не приводила к росту памяти и воспроизведению старого звука.
    """

    def __init__(self, status, speech_enabled=True, echo_gate=None):
        self.status = status
        self.speech_enabled = speech_enabled
        self.echo_gate = echo_gate or EchoGate()
        self.playback_active = False
        self.assistant_text = ""
        self.echo_grace_until = 0.0
        self.barging = False
        self.barge_buffer = []
        self.loop = asyncio.get_running_loop()
        self.input_chunks = asyncio.Queue(maxsize=100)
        self.playback_chunks = queue.Queue(maxsize=40)
        self.playback_remainder = b""
        self.playback_lock = threading.Lock()
        self.active = True
        self.input_stream = None
        self.output_stream = None

    def start(self):
        """Открывает микрофон и, если включена речь, поток воспроизведения."""
        import sounddevice

        self.echo_gate.start()
        self.input_stream = sounddevice.RawInputStream(
            samplerate=16000,
            blocksize=800,
            dtype="int16",
            channels=1,
            callback=self._input_callback,
        )
        self.input_stream.start()
        if self.speech_enabled:
            self.output_stream = sounddevice.RawOutputStream(
                samplerate=24000,
                blocksize=1200,
                dtype="int16",
                channels=1,
                callback=self._output_callback,
            )
            self.output_stream.start()

    def close(self):
        """Останавливает оба аудиопотока и отбрасывает ещё не сыгранный ответ."""
        self.active = False
        for stream in (self.input_stream, self.output_stream):
            if stream is not None:
                try:
                    stream.stop()
                    stream.close()
                except Exception:
                    pass
        self.input_stream = None
        self.output_stream = None
        self.clear_playback()

    async def read_input(self):
        """Ожидает следующий фрагмент микрофона без блокировки event loop."""
        return await self.input_chunks.get()

    def play(self, data):
        """Ставит PCM-ответ модели в ограниченную очередь воспроизведения."""
        if not self.speech_enabled or not self.active or not data:
            return
        self.playback_active = True
        self.barging = False
        self.barge_buffer.clear()
        self._put_latest(self.playback_chunks, bytes(data))

    def set_assistant_text(self, text):
        """Текущая речь модели — эталон для подавления self-echo."""
        self.assistant_text = text or ""

    def clear_playback(self):
        """Удаляет буферизованную речь после barge-in или завершения сеанса."""
        self.playback_active = False
        self.echo_grace_until = time.monotonic() + 0.8
        with self.playback_lock:
            self.playback_remainder = b""
            while not self.playback_chunks.empty():
                try:
                    self.playback_chunks.get_nowait()
                except queue.Empty:
                    break

    def _input_callback(self, indata, frames, time_info, stream_status):
        if not self.active:
            return
        data = bytes(indata)
        self.status.set_level(pcm16_level(data))
        try:
            self.loop.call_soon_threadsafe(self._route_input, data)
        except RuntimeError:
            self.active = False

    def _route_input(self, data):
        """Не отправляет self-echo в Live, но пропускает речь пользователя."""
        if not self.active:
            return
        gated = self.playback_active or time.monotonic() < self.echo_grace_until
        if self.barging or not gated:
            self._enqueue_input(data)
            return
        self.barge_buffer.append(data)
        self.barge_buffer = self.barge_buffer[-20:]
        decision = self.echo_gate.process(data, self.assistant_text)
        if decision == BARGE_IN and self.playback_active and not self.assistant_text.strip():
            decision = WAIT
        if decision == BARGE_IN:
            self.barging = True
            buffered = self.barge_buffer[-10:]
            self.barge_buffer.clear()
            self.clear_playback()
            for chunk in buffered:
                self._enqueue_input(chunk)
        elif decision == SUPPRESS:
            self.barge_buffer.clear()

    def _enqueue_input(self, data):
        if not self.active:
            return
        if self.input_chunks.full():
            try:
                self.input_chunks.get_nowait()
            except asyncio.QueueEmpty:
                pass
        try:
            self.input_chunks.put_nowait(data)
        except asyncio.QueueFull:
            pass

    def _output_callback(self, outdata, frames, time_info, stream_status):
        required = len(outdata)
        with self.playback_lock:
            if not self.active:
                outdata[:] = b"\x00" * required
                return
            data = bytearray()
            while len(data) < required:
                if not self.playback_remainder:
                    try:
                        self.playback_remainder = self.playback_chunks.get_nowait()
                    except queue.Empty:
                        break
                take = min(required - len(data), len(self.playback_remainder))
                data.extend(self.playback_remainder[:take])
                self.playback_remainder = self.playback_remainder[take:]
            if len(data) < required:
                data.extend(b"\x00" * (required - len(data)))
            outdata[:] = bytes(data)
            if self.playback_active and not self.playback_remainder and self.playback_chunks.empty():
                self.playback_active = False
                self.echo_grace_until = time.monotonic() + 0.8

    @staticmethod
    def _put_latest(target, data):
        if target.full():
            try:
                target.get_nowait()
            except queue.Empty:
                pass
        try:
            target.put_nowait(data)
        except queue.Full:
            pass
