"""Полнодуплексный PCM-звук Gemini Live без блокировки цикла событий."""

import asyncio
import queue
import threading
import time
from functools import partial
from pathlib import Path

from audio import RING_SECONDS, Loudness, Resampler, open_stream, pcm16_level, pcm16_rms, phone_ring, without_ring
from echo import BARGE_IN, STOP, SUPPRESS, WAIT, EchoGate, EchoLevel
from status import write_json_atomic


# Звук из колонок доходит до микрофона с опозданием: столько ждём после конца речи.
ECHO_GRACE = 0.8
# Более поздний звук внутри ожидания уже не эхо, а начало ответа пользователя.
ECHO_TAIL = 0.4
# Сколько не играть остаток прерванного ответа, если сервер не подтвердил прерывание.
DISCARD_LIMIT = 3.0
# Если за это время слов человека не слышно, перебивания не было: Поли договаривает.
RESUME_AFTER = 2.5
# И сам человек столько молчит.
RESUME_QUIET = 1.0
# Начало перебившей фразы: пока слова распознаются, она уже звучит.
BARGE_BEFORE = 20
# Частоты, которые понимает модель.
INPUT_RATE = 16000
OUTPUT_RATE = 24000
# Полминуты речи по 50 мс: столько ждёт отправки, пока соединения ещё нет.
INPUT_LIMIT = 600
# Громкость и длительность, с которых звук до соединения считается речью, а не шумом.
SPEECH_LEVEL = 0.08
SPEECH_CHUNKS = 5
# Гудок ещё слышен в комнате, когда он уже кончился.
RING_ECHO = 0.5
# Столько речи копится до начала: иначе каждая задержка сети слышна как обрыв.
LEAD = 0.25
# После обрыва запас растёт до этого: связь у человека медленнее обычной.
MOST_LEAD = 1.0
# Более долгая тишина внутри ответа — это работа инструмента, а не обрыв звука.
GAP = 1.5
# Больше устройство не задерживает; невозможное значение драйвера не должно глушить микрофон.
MOST_DELAY = 0.5


class LiveAudio:
    """Связывает PortAudio с asyncio и поддерживает мгновенное прерывание ответа.

    Для модели вход — моно PCM16, 16 кГц, выход — моно PCM16, 24 кГц. Если устройство
    работает на другой частоте, звук пересчитывается. Входная очередь
    ограничена. Выходная нет: модель присылает ответ быстрее, чем он звучит, и любое
    ограничение вырезает куски речи.
    """

    def __init__(self, status, speech_enabled=True, echo_gate=None, lead=LEAD, rung=False):
        self.status = status
        self.speech_enabled = speech_enabled
        self.echo_gate = echo_gate or EchoGate()
        self.echo_level = EchoLevel()
        self.wanted_lead = lead
        # Запас, громкость и задержка относятся к настоящему устройству, их задаёт start().
        self.lead = 0.0
        self.loudness = None
        self.delay = 0.0
        self.hold_until = 0.0
        self.buffered = 0
        self.playback_active = False
        # Ответ ещё не закончен, хотя его звук мог уже кончиться.
        self.turn_open = False
        self.started = time.monotonic()
        # Как прошёл звонок: только числа, без слов.
        self.quality = {"gaps": 0, "longest_gap": 0.0, "interruptions": 0, "resumed": 0, "ignored_echo": 0, "dropped_seconds": 0.0}
        self.assistant_text = ""
        self.previous_text = ""
        self.playback_ended = 0.0
        self.discard_until = 0.0
        self.echo_grace_until = 0.0
        self.barging = False
        self.barge_buffer = []
        # Недосказанный ответ: он прозвучит, если перебивание не подтвердится.
        self.held = None
        self.held_until = 0.0
        self.held_whole = False
        self.last_loud = 0.0
        self.loop = asyncio.get_running_loop()
        self.input_chunks = asyncio.Queue(maxsize=INPUT_LIMIT)
        self.playback_chunks = queue.Queue()
        self.playback_remainder = b""
        self.playback_lock = threading.Lock()
        self.from_microphone = Resampler(INPUT_RATE, INPUT_RATE)
        self.to_speaker = Resampler(OUTPUT_RATE, OUTPUT_RATE)
        self.loud_chunks = 0
        self.ring = b""
        self.ring_place = 0
        # Первые гудки уже сыграло приложение: здесь они продолжаются с паузы.
        self.rung = rung
        self.ring_ended = 0.0
        self.active = True
        self.input_stream = None
        self.output_stream = None

    def start(self):
        """Сразу открывает микрофон, затем поток воспроизведения. До первого ответа звучат гудки."""
        import sounddevice

        own_rate = sounddevice.query_devices(kind="input")["default_samplerate"]
        self.input_stream = open_stream(
            partial(sounddevice.RawInputStream, callback=self._input_callback),
            INPUT_RATE,
            own_rate,
            self._listen_at,
        )
        # Модель эха загружается секунды; до первого ответа Поли она не нужна.
        threading.Thread(target=self.echo_gate.start, daemon=True).start()
        if self.speech_enabled:
            own_rate = sounddevice.query_devices(kind="output")["default_samplerate"]
            self.output_stream = open_stream(
                partial(sounddevice.RawOutputStream, callback=self._output_callback),
                OUTPUT_RATE,
                own_rate,
                self._speak_at,
            )
            self.lead = self.wanted_lead
            self.loudness = Loudness()
            delays = (getattr(stream, "latency", 0.0) for stream in (self.input_stream, self.output_stream))
            self.delay = min(MOST_DELAY, sum(delay for delay in delays if isinstance(delay, float)))
            rate = self.to_speaker.target
            self.ring_place = int(rate * RING_SECONDS) * 2 if self.rung else 0
            self.ring = phone_ring(rate)

    def _listen_at(self, rate):
        self.from_microphone = Resampler(rate, INPUT_RATE)

    def _speak_at(self, rate):
        self.to_speaker = Resampler(OUTPUT_RATE, rate)

    def close(self):
        """Останавливает оба аудиопотока и отбрасывает ещё не сыгранный ответ."""
        if self.active:
            self._save_quality()
        self.active = False
        if close := getattr(self.echo_gate, "close", None):
            close()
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

    def _save_quality(self):
        """Рядом с состоянием звонка: по этим числам видно, почему пропадал голос."""
        path = getattr(self.status, "path", None)
        if not path or self.input_stream is None:
            return
        numbers = {name: round(value, 2) for name, value in self.quality.items()}
        try:
            write_json_atomic(Path(path).with_name("voice-quality.json"), {
                **numbers, "seconds": round(time.monotonic() - self.started), "lead": self.lead, "delay": round(self.delay, 2),
            })
        except OSError:
            pass

    def stop_ringing(self):
        """Ответили или человек заговорил сам."""
        if self.ring:
            self.ring = b""
            self.ring_ended = time.monotonic()

    def heard_speech(self):
        """Человек уже говорит: здороваться первой Поли не нужно."""
        return self.loud_chunks >= SPEECH_CHUNKS

    async def read_input(self):
        """Ожидает следующий фрагмент микрофона без блокировки event loop."""
        return await self.input_chunks.get()

    def play(self, data):
        """Ставит PCM-ответ модели в ограниченную очередь воспроизведения."""
        if not self.speech_enabled or not self.active or not data:
            return
        if self.held is not None:
            if not self.held_whole:
                self.held.append(self._prepared(data))
                return
            # Модель уже отвечает на новое: прежний ответ не нужен.
            self.held = None
        if time.monotonic() < self.discard_until:
            self.quality["dropped_seconds"] += len(data) / 2 / OUTPUT_RATE
            return
        self.discard_until = 0.0
        self.stop_ringing()
        if not self.playback_active:
            gap = time.monotonic() - self.playback_ended
            if self.turn_open and self.lead and gap < GAP:
                self.quality["gaps"] += 1
                self.quality["longest_gap"] = max(self.quality["longest_gap"], gap)
                self.lead = min(MOST_LEAD, self.lead * 2)
            self.barge_buffer.clear()
            self.hold_until = time.monotonic() + self.lead if self.lead else 0.0
        self.playback_active = True
        self.turn_open = True
        self.barging = False
        data = self._prepared(data)
        with self.playback_lock:
            self.buffered += len(data)
            self.playback_chunks.put(data)

    def _prepared(self, data):
        data = bytes(data)
        if self.loudness:
            data = self.loudness.convert(data)
        return self.to_speaker.convert(data)

    def _hold_playback(self):
        """Замолкает сразу, но остаток ответа бережёт: перебивание могло показаться."""
        with self.playback_lock:
            held = [self.playback_remainder] if self.playback_remainder else []
            while not self.playback_chunks.empty():
                held.append(self.playback_chunks.get_nowait())
            self.playback_remainder = b""
            self.buffered = 0
        self._finish_playback()
        self.held = held
        self.held_whole = not self.turn_open
        self.held_until = time.monotonic() + RESUME_AFTER

    def person_heard(self):
        """Модель услышала слова человека: прежний ответ больше не нужен."""
        self.held = None

    def _resume(self):
        """Слов человека не было: Поли договаривает с того же места."""
        if self.held is None:
            return
        now = time.monotonic()
        if now < self.held_until or now - self.last_loud < RESUME_QUIET:
            return
        held, self.held = self.held, None
        self.barging = False
        self.discard_until = 0.0
        if not held:
            return
        self.quality["resumed"] += 1
        self.barge_buffer.clear()
        self.hold_until = 0.0
        self.playback_active = True
        with self.playback_lock:
            self.buffered = sum(map(len, held))
            for data in held:
                self.playback_chunks.put(data)

    def end_turn(self):
        """Ответ закончен или прерван сервером: следующий звук относится к новому."""
        self.turn_open = False
        self.held_whole = True
        self.discard_until = 0.0
        # Завершённый звонок Polygram закрывает сразу, поэтому числа пишутся после каждого ответа.
        self._save_quality()

    async def wait_until_played(self, timeout=30.0):
        """Ждёт конца уже полученной речи; False означает, что человек её перебил."""
        if not self.playback_active:
            return True
        deadline = time.monotonic() + timeout
        while self.playback_active and self.active and time.monotonic() < deadline:
            await asyncio.sleep(0.05)
        return not self.barging

    def set_assistant_text(self, text):
        """Текущая речь модели — эталон для подавления self-echo."""
        text = text or ""
        # Начался новый ответ, а прежний ещё звучит: эхом может быть любой из них.
        if self.assistant_text and not text.startswith(self.assistant_text):
            self.previous_text = self.assistant_text
        self.assistant_text = text

    def clear_playback(self):
        """Удаляет буферизованную речь после barge-in или завершения сеанса."""
        self.held = None
        self._finish_playback()
        with self.playback_lock:
            self.playback_remainder = b""
            self.buffered = 0
            while not self.playback_chunks.empty():
                try:
                    self.playback_chunks.get_nowait()
                except queue.Empty:
                    break

    def _finish_playback(self):
        self.playback_active = False
        self.playback_ended = time.monotonic()
        self.echo_grace_until = self.playback_ended + ECHO_GRACE + self.delay

    def _input_callback(self, indata, frames, time_info, stream_status):
        if not self.active:
            return
        data = self.from_microphone.convert(bytes(indata))
        if self.ring or time.monotonic() - self.ring_ended < RING_ECHO:
            data = without_ring(data, INPUT_RATE)
        level = pcm16_level(data)
        self.loud_chunks += level >= SPEECH_LEVEL
        if level >= SPEECH_LEVEL:
            self.last_loud = time.monotonic()
        if self.ring and self.heard_speech():
            self.stop_ringing()
        self.status.set_level(level)
        try:
            self.loop.call_soon_threadsafe(self._route_input, data)
        except RuntimeError:
            self.active = False

    def _route_input(self, data):
        """Не отправляет self-echo в Live, но пропускает речь пользователя."""
        if not self.active:
            return
        self._resume()
        gated = self.playback_active or time.monotonic() < self.echo_grace_until
        if self.barging or not gated:
            # Короткий ответ сразу после Поли не теряется.
            for received, chunk in self.barge_buffer:
                if received >= self.playback_ended + ECHO_TAIL + self.delay:
                    self._enqueue_input(chunk)
            self.barge_buffer.clear()
            self._enqueue_input(data)
            return
        self.barge_buffer.append((time.monotonic(), data))
        self.barge_buffer = self.barge_buffer[-20:]
        decision = self.echo_gate.process(
            data, f"{self.previous_text} {self.assistant_text}"
        )
        if self.playback_active:
            self.echo_level.add(pcm16_rms(data) if len(data) % 2 == 0 else 0.0)
        believed = decision == STOP
        if decision == STOP:
            decision = BARGE_IN
        if decision == BARGE_IN and self.playback_active and not self.assistant_text.strip():
            decision = WAIT
        if decision == BARGE_IN and self.playback_active and not (believed or self.echo_level.person_speaks()):
            self.quality["ignored_echo"] += 1
            decision = WAIT
        if decision == BARGE_IN:
            self.quality["interruptions"] += 1
            self.barging = True
            buffered = self.barge_buffer[-BARGE_BEFORE:]
            self.barge_buffer.clear()
            if self.playback_active:
                self.discard_until = time.monotonic() + DISCARD_LIMIT
                self._hold_playback()
            for _, chunk in buffered:
                self._enqueue_input(chunk)
        elif decision == SUPPRESS and self.playback_active:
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
            if self.hold_until and (self.buffered >= self.lead * self.to_speaker.target * 2 or time.monotonic() >= self.hold_until):
                self.hold_until = 0.0
            while len(data) < required and not self.hold_until:
                if not self.playback_remainder:
                    try:
                        self.playback_remainder = self.playback_chunks.get_nowait()
                    except queue.Empty:
                        break
                take = min(required - len(data), len(self.playback_remainder))
                data.extend(self.playback_remainder[:take])
                self.playback_remainder = self.playback_remainder[take:]
            self.buffered -= len(data)
            self.echo_level.played(pcm16_rms(data) if len(data) % 2 == 0 else 0.0)
            if ring := self.ring:
                while len(data) < required:
                    piece = ring[self.ring_place:self.ring_place + required - len(data)]
                    data.extend(piece)
                    self.ring_place = (self.ring_place + len(piece)) % len(ring)
            if len(data) < required:
                data.extend(b"\x00" * (required - len(data)))
            outdata[:] = bytes(data)
            if self.playback_active and not self.playback_remainder and self.playback_chunks.empty():
                self._finish_playback()
