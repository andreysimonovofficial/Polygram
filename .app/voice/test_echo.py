"""Регрессии self-echo и пользовательского barge-in."""

import threading
import time
import unittest
from unittest.mock import patch

from echo import BARGE_IN, STOP, SUPPRESS, WAIT, EchoGate, EchoLevel, is_self_echo, speech_decision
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

    def test_single_or_misheard_own_word_never_interrupts_poly(self):
        spoken = "Отдел маркетинга. Внутри два отдела и реклама."
        for heard in ("отдел", "маркетинг", "внутри два", "реклама отдел", "ага"):
            self.assertNotEqual(speech_decision(heard, spoken), BARGE_IN, heard)
        self.assertEqual(speech_decision("", spoken), WAIT)
        for heard, decision in (("стоп", STOP), ("подробнее", STOP), ("расскажи про продажи", BARGE_IN), ("создай ещё процесс продажи книг", STOP)):
            self.assertEqual(speech_decision(heard, spoken), decision, heard)

    def test_speakers_do_not_interrupt_but_a_louder_person_does(self):
        import random

        chance = random.Random(1)
        for share in (0.05, 0.3, 1.2):
            for delay in (2, 5, 9):
                level = EchoLevel()
                sound = [chance.choice((0.0, 0.05, 0.1, 0.2)) for _ in range(400)]
                for index, playing in enumerate(sound):
                    level.played(playing)
                    level.add(share * sound[index - delay] if index >= delay else 0.0)
                    if index > 60:
                        self.assertFalse(level.person_speaks(), (share, delay, index))
                for index in range(12):
                    level.played(sound[index])
                    level.add(share * sound[index] + 0.25 * max(share, 0.3))
                self.assertTrue(level.person_speaks(), (share, delay))

    async def test_misheard_echo_does_not_stop_poly(self):
        audio = LiveAudio(FakeStatus(), echo_gate=ScriptedGate([BARGE_IN]))
        audio.echo_level.person_speaks = lambda: False
        audio.play(b"model1")
        audio.set_assistant_text("Поли слушает вас")
        audio._route_input(b"echo")
        self.assertFalse(audio.barging)
        self.assertTrue(audio.playback_active)
        audio.close()

    async def test_first_phrase_is_not_eaten_while_the_echo_is_unknown(self):
        audio = LiveAudio(FakeStatus(), echo_gate=ScriptedGate([BARGE_IN]))
        audio.play(b"model1")
        audio.set_assistant_text("Здравствуйте")
        audio._route_input(b"echo")
        self.assertFalse(audio.barging)
        self.assertFalse(audio.playback_chunks.empty())
        audio.close()

    async def test_stop_is_believed_from_the_first_word(self):
        audio = LiveAudio(FakeStatus(), echo_gate=ScriptedGate([STOP]))
        audio.play(b"model1")
        audio.set_assistant_text("Здравствуйте")
        audio._route_input(b"echo")
        self.assertTrue(audio.barging)
        audio.close()

    async def test_slow_recognition_does_not_stop_the_call(self):
        gate = EchoGate()
        gate.recognizer = object()
        gate._recognize = lambda data, text: time.sleep(0.2) or BARGE_IN
        worker = threading.Thread(target=gate._work, daemon=True)
        worker.start()
        started = time.monotonic()
        self.assertEqual(gate.process(b"ab", "слова"), WAIT)
        self.assertLess(time.monotonic() - started, 0.1)
        time.sleep(0.3)
        self.assertEqual(gate.process(b"ab", "слова"), BARGE_IN, "решение приходит следующим фрагментом")
        gate.FRESH = 0.05
        time.sleep(0.4)
        self.assertEqual(gate.process(b"ab", "слова"), WAIT, "решение о прошлой речи не действует")
        gate.close()
        worker.join(2)
        self.assertFalse(worker.is_alive())

    async def test_answer_goes_on_when_nobody_spoke(self):
        for spoken in (False, True):
            audio = LiveAudio(FakeStatus(), echo_gate=ScriptedGate([STOP, WAIT]))
            audio.play(b"first1")
            audio.set_assistant_text("Поли слушает вас")
            audio._route_input(b"echo")
            audio.play(b"second")
            self.assertFalse(audio.playback_active, "замолчала сразу")
            if spoken:
                audio.person_heard()
            audio.held_until = 0.0
            audio._route_input(b"quiet")
            self.assertEqual(audio.playback_active, not spoken)
            self.assertEqual(audio.quality["resumed"], int(not spoken))
            if not spoken:
                output = bytearray(12)
                audio._output_callback(output, 6, None, None)
                self.assertEqual(bytes(output), b"first1second", "ни слова не пропало")
            audio.close()

    async def test_new_answer_replaces_the_held_one(self):
        audio = LiveAudio(FakeStatus(), echo_gate=ScriptedGate([STOP]))
        audio.play(b"old answer")
        audio.set_assistant_text("Поли слушает вас")
        audio.end_turn()
        audio._route_input(b"user")
        audio.discard_until = 0.0
        audio.play(b"new1")
        output = bytearray(4)
        audio._output_callback(output, 2, None, None)
        self.assertEqual(bytes(output), b"new1")
        audio.close()

    async def test_rest_of_interrupted_answer_is_not_played(self):
        audio = LiveAudio(FakeStatus(), echo_gate=ScriptedGate([BARGE_IN]))
        audio.echo_level.person_speaks = lambda: True
        audio.play(b"first")
        audio.set_assistant_text("Поли слушает вас")
        audio._route_input(b"user")
        audio.play(b"late")
        self.assertTrue(audio.playback_chunks.empty())
        audio.end_turn()
        audio.play(b"new")
        self.assertEqual(audio.playback_chunks.get_nowait(), b"new")
        audio.close()

    async def test_short_reply_right_after_poly_is_kept(self):
        audio = LiveAudio(FakeStatus(), echo_gate=ScriptedGate([WAIT, WAIT]))
        audio.playback_ended = 100.0
        audio.echo_grace_until = 100.8
        with patch("live_audio.time.monotonic", side_effect=[100.1, 100.1]):
            audio._route_input(b"echo-tail")
        with patch("live_audio.time.monotonic", side_effect=[100.6, 100.6]):
            audio._route_input(b"yes")
        with patch("live_audio.time.monotonic", return_value=100.9):
            audio._route_input(b"silence")
        self.assertEqual(await audio.read_input(), b"yes")
        self.assertEqual(await audio.read_input(), b"silence")
        audio.close()

    async def test_echo_is_suppressed_but_user_barge_in_clears_playback(self):
        audio = LiveAudio(FakeStatus(), echo_gate=ScriptedGate([SUPPRESS, BARGE_IN]))
        audio.echo_level.person_speaks = lambda: True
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
