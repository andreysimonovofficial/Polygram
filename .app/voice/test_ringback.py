"""Гудки проверяются без звукового устройства."""

import array
import sys
import unittest
from types import SimpleNamespace
from unittest.mock import patch

from ringback import SAMPLE_RATE, Ringback, ringback_cycle


class RingbackTests(unittest.TestCase):
    def test_cycle_is_one_second_of_tone_and_four_of_silence(self):
        samples = array.array("h", ringback_cycle())
        self.assertEqual(len(samples), SAMPLE_RATE * 5)
        self.assertGreater(max(samples[:SAMPLE_RATE]), 3000)
        self.assertEqual(samples[0], 0)
        self.assertEqual(samples[SAMPLE_RATE - 1], 0)
        self.assertFalse(any(samples[SAMPLE_RATE:]))

    def test_tone_repeats_without_gaps_between_blocks(self):
        ring = Ringback()
        ring.position = len(ring.cycle) - 4
        output = bytearray(8)
        ring._callback(output, 4, None, None)
        self.assertEqual(bytes(output), ring.cycle[-4:] + ring.cycle[:4])
        self.assertEqual(ring.position, 4)

    def test_call_goes_on_without_sound_device(self):
        def broken(**_):
            raise RuntimeError("нет устройства")

        with patch.dict(sys.modules, {"sounddevice": SimpleNamespace(RawOutputStream=broken)}):
            ring = Ringback()
            ring.start()
        self.assertIsNone(ring.stream)
        ring.stop()


if __name__ == "__main__":
    unittest.main()
