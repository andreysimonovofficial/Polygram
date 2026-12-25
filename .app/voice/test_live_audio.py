"""Проверки ограниченных очередей и прерывания PCM-воспроизведения."""

import asyncio
import unittest

from live_audio import LiveAudio


class FakeStatus:
    def set_level(self, level):
        pass


class LiveAudioTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.audio = LiveAudio(FakeStatus(), speech_enabled=True)

    async def asyncTearDown(self):
        self.audio.close()

    async def test_input_queue_drops_oldest_audio_instead_of_growing(self):
        for _ in range(100):
            self.audio._enqueue_input(b"old")
        self.audio._enqueue_input(b"new")
        self.assertEqual(self.audio.input_chunks.qsize(), 100)
        chunks = [await self.audio.read_input() for _ in range(100)]
        self.assertEqual(chunks[-1], b"new")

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

    async def test_playback_pads_missing_pcm_with_silence(self):
        self.audio.play(b"\x01\x02")
        output = bytearray(6)
        self.audio._output_callback(output, 3, None, None)
        self.assertEqual(output, b"\x01\x02\x00\x00\x00\x00")


if __name__ == "__main__":
    unittest.main()
