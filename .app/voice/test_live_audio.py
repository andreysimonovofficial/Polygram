"""Проверки ограниченных очередей и прерывания PCM-воспроизведения."""

import asyncio
import math
import unittest
from array import array
from unittest.mock import Mock, patch

from audio import Loudness, Resampler, open_stream, phone_ring
from live_audio import INPUT_LIMIT, LiveAudio


class DeviceRateTests(unittest.TestCase):
    def test_sound_keeps_length_volume_and_pitch(self):
        for source, target in ((44100, 16000), (48000, 16000), (24000, 44100), (24000, 48000)):
            tone = array("h", (int(10000 * math.sin(2 * math.pi * 440 * i / source)) for i in range(source)))
            resampler = Resampler(source, target)
            block = source // 20
            result = array("h")
            for start in range(0, source, block):
                result.frombytes(resampler.convert(tone[start:start + block].tobytes()))
            self.assertAlmostEqual(len(result), target, delta=2)
            rms = math.sqrt(sum(sample * sample for sample in result) / len(result))
            self.assertAlmostEqual(rms, 7071, delta=100)
            rises = sum(1 for left, right in zip(result, result[1:]) if left < 0 <= right)
            self.assertAlmostEqual(rises, 440, delta=2)
            # На стыках фрагментов нет скачков.
            steepest = 10000 * 2 * math.pi * 440 / target
            self.assertLess(max(abs(right - left) for left, right in zip(result, result[1:])), steepest * 1.2)

    def test_device_without_the_wanted_rate_uses_its_own(self):
        tried, prepared = [], []

        class Stream:
            def __init__(self, samplerate, **_):
                tried.append(samplerate)
                if samplerate != 44100:
                    raise OSError("частота не поддерживается")

            def start(self):
                self.started = True

        self.assertTrue(open_stream(Stream, 16000, 44100.0, prepared.append).started)
        self.assertEqual((tried, prepared), ([16000, 44100], [44100]))

    def test_missing_device_reports_the_first_reason(self):
        def create(samplerate, **_):
            raise OSError(str(samplerate))

        with self.assertRaisesRegex(OSError, "16000"):
            open_stream(create, 16000, 44100.0, lambda rate: None)


class LoudnessTests(unittest.TestCase):
    def test_quiet_voice_grows_and_loud_one_is_not_distorted(self):
        quiet = array("h", [4000, -4000] * 100).tobytes()
        grown = array("h")
        grown.frombytes(Loudness().convert(quiet))
        self.assertAlmostEqual(max(grown), 6400, delta=2)
        loud = array("h", [32000, -32768] * 100).tobytes()
        self.assertEqual(Loudness().convert(loud), loud)


class FakeStatus:
    def set_level(self, level):
        pass


class LiveAudioTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.audio = LiveAudio(FakeStatus(), speech_enabled=True)

    async def asyncTearDown(self):
        self.audio.close()

    async def test_input_queue_drops_oldest_audio_instead_of_growing(self):
        for _ in range(INPUT_LIMIT):
            self.audio._enqueue_input(b"old")
        self.audio._enqueue_input(b"new")
        self.assertEqual(self.audio.input_chunks.qsize(), INPUT_LIMIT)
        chunks = [await self.audio.read_input() for _ in range(INPUT_LIMIT)]
        self.assertEqual(chunks[-1], b"new")

    async def test_words_said_before_connection_wait_in_order(self):
        quiet, loud = bytes(1600), b"\x00\x20" * 800
        for chunk in (quiet, loud, loud, loud, loud, loud):
            self.audio._input_callback(chunk, 800, None, None)
        await asyncio.sleep(0)
        self.assertTrue(self.audio.heard_speech())
        self.assertEqual([await self.audio.read_input() for _ in range(6)], [quiet] + [loud] * 5)

    async def test_phone_rings_until_the_answer_and_is_not_heard_as_speech(self):
        self.audio.ring = phone_ring(24000)
        length = 24000 * 24 // 10 * 2
        output = bytearray(length * 2)
        self.audio._output_callback(output, length, None, None)
        self.assertEqual(output[:length], output[length:], "после паузы гудок звучит снова")
        self.assertEqual(max(output[length - 48000:length]), 0)
        echo = phone_ring(16000)
        for start in range(0, len(echo), 1600):
            self.audio._input_callback(echo[start:start + 1600], 800, None, None)
        self.assertFalse(self.audio.heard_speech())
        self.audio.play(b"ab")
        output = bytearray(4)
        self.audio._output_callback(output, 2, None, None)
        self.assertEqual(output, b"ab\x00\x00")

    async def test_ringing_begun_by_the_application_goes_on_from_the_pause(self):
        for rung in (False, True):
            audio = LiveAudio(None, echo_gate=Mock(), rung=rung)
            device = Mock(query_devices=Mock(return_value={"default_samplerate": 24000}))
            with patch.dict("sys.modules", sounddevice=device), patch("live_audio.open_stream"):
                audio.start()
            output = bytearray(24000)
            audio._output_callback(output, 12000, None, None)
            self.assertEqual(any(output), not rung)

    async def test_person_who_speaks_first_stops_the_ringing(self):
        self.audio.ring = phone_ring(24000)
        for _ in range(5):
            self.audio._input_callback(b"\x00\x20" * 800, 800, None, None)
        self.assertEqual(self.audio.ring, b"")

    async def test_noise_is_not_speech(self):
        for _ in range(100):
            self.audio._input_callback(b"\x40\x00" * 800, 800, None, None)
        self.assertFalse(self.audio.heard_speech())

    async def test_interruption_clears_all_unplayed_model_audio(self):
        self.audio.play(b"1234")
        self.audio.play(b"5678")
        self.audio.clear_playback()
        output = bytearray(8)
        self.audio._output_callback(output, 4, None, None)
        self.assertEqual(output, b"\x00" * 8)

    async def test_waiting_for_speech_tells_end_from_interruption(self):
        self.assertTrue(await self.audio.wait_until_played())
        self.audio.play(b"ab")
        self.audio._output_callback(bytearray(2), 1, None, None)
        self.assertTrue(await self.audio.wait_until_played())
        self.audio.play(b"ab")
        waiting = asyncio.create_task(self.audio.wait_until_played())
        await asyncio.sleep(0)
        self.audio.clear_playback()
        self.audio.barging = True
        self.assertFalse(await waiting)
        # Перебивание закончилось: новая просьба не считается прерванной.
        self.assertTrue(await self.audio.wait_until_played())

    async def test_long_answer_is_never_cut(self):
        for index in range(500):
            self.audio.play(index.to_bytes(2, "little"))
        output = bytearray(1000)
        self.audio._output_callback(output, 500, None, None)
        self.assertEqual(output, b"".join(index.to_bytes(2, "little") for index in range(500)))
        self.assertFalse(self.audio.playback_active)

    async def test_uneven_network_is_smoothed_by_a_short_lead(self):
        self.audio.lead = 0.25
        output = bytearray(2400)
        self.audio.play(b"\x01\x01" * 1200)
        self.audio._output_callback(output, 1200, None, None)
        self.assertEqual(max(output), 0, "первый кусок ждёт следующих")
        self.assertTrue(self.audio.playback_active)
        for _ in range(4):
            self.audio.play(b"\x01\x01" * 1200)
        self.audio._output_callback(output, 1200, None, None)
        self.assertEqual(min(output), 1)
        self.audio.clear_playback()
        self.audio.play(b"\x01\x01")
        self.audio.hold_until = 1.0
        self.audio._output_callback(output, 1200, None, None)
        self.assertEqual(max(output), 1, "короткий ответ не ждёт вечно")

    async def test_a_gap_inside_an_answer_grows_the_lead(self):
        self.audio.lead = 0.25
        piece = b"\x01\x01" * 12000
        self.audio.play(piece)
        self.audio._output_callback(bytearray(len(piece)), 12000, None, None)
        self.assertFalse(self.audio.playback_active)
        self.audio.play(piece)
        self.assertEqual((self.audio.quality["gaps"], self.audio.lead), (1, 0.5))
        self.audio.end_turn()
        self.audio.clear_playback()
        self.audio.play(piece)
        self.assertEqual((self.audio.quality["gaps"], self.audio.lead), (1, 0.5), "новый ответ не обрыв")

    async def test_playback_pads_missing_pcm_with_silence(self):
        self.audio.play(b"\x01\x02")
        output = bytearray(6)
        self.audio._output_callback(output, 3, None, None)
        self.assertEqual(output, b"\x01\x02\x00\x00\x00\x00")


if __name__ == "__main__":
    unittest.main()
