"""Регрессии self-echo и пользовательского barge-in."""

import unittest

from echo import BARGE_IN, SUPPRESS, is_self_echo
from live_audio import LiveAudio


class FakeStatus:
    def set_level(self, level):
        pass


class ScriptedGate:
    def __init__(self, decisions):
        self.decisions = iter(decisions)

    def process(self, data, assistant_text):
        return next(self.decisions)


class EchoTests(unittest.IsolatedAsyncioTestCase):
    def test_similarity_distinguishes_echo_from_new_command(self):
        self.assertTrue(is_self_echo("Поли слушает вас", "Поли слушает вас и помогает с картой"))
        self.assertFalse(is_self_echo("Останови производство кристаллов", "Поли слушает вас и помогает с картой"))
        self.assertFalse(is_self_echo("Поли", "Поли слушает вас"))

    async def test_echo_is_suppressed_but_user_barge_in_clears_playback(self):
        audio = LiveAudio(FakeStatus(), echo_gate=ScriptedGate([SUPPRESS, BARGE_IN]))
        audio.play(b"model")
        audio.set_assistant_text("Поли слушает вас")
        audio._route_input(b"echo")
        self.assertEqual(audio.input_chunks.qsize(), 0)
        self.assertFalse(audio.playback_chunks.empty())

        audio._route_input(b"user")
        self.assertTrue(audio.barging)
        self.assertTrue(audio.playback_chunks.empty())
        self.assertEqual(await audio.read_input(), b"user")
        audio.close()

    async def test_empty_initial_transcript_does_not_cause_false_barge_in(self):
        audio = LiveAudio(FakeStatus(), echo_gate=ScriptedGate([BARGE_IN]))
        audio.play(b"model")
        audio.set_assistant_text("")
        audio._route_input(b"early-echo")
        self.assertFalse(audio.barging)
        self.assertEqual(audio.input_chunks.qsize(), 0)
        audio.close()


if __name__ == "__main__":
    unittest.main()
