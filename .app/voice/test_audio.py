"""Регрессионные проверки PCM16 после ошибки CFFI callback."""

import unittest
from array import array

from audio import pcm16_level


class Pcm16LevelTests(unittest.TestCase):
    def test_accepts_bytes_from_cffi_callback(self):
        samples = array("h", [1000, -1000, 2000, -2000])
        self.assertGreater(pcm16_level(samples.tobytes()), 0.0)

    def test_silence_is_zero_and_full_scale_is_clamped(self):
        self.assertEqual(pcm16_level(b"\x00\x00" * 4000), 0.0)
        full_scale = array("h", [32767] * 4000).tobytes()
        self.assertLessEqual(pcm16_level(full_scale), 1.0)


if __name__ == "__main__":
    unittest.main()
