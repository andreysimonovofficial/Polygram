"""Проверки общего звонка: очередь голосов, перебивание и фразы человека."""

import asyncio
import json
import tempfile
import unittest
from array import array
from pathlib import Path
from unittest.mock import patch

from meeting_call import MeetingCall, is_said, Phrases, Speaker

QUIET = array("h", [0] * 800).tobytes()
LOUD = array("h", [9000, -9000] * 400).tobytes()
SOUND = b"\x10\x20" * 4000


class FakeAudio:
    def __init__(self):
        self.input = asyncio.Queue()
        self.playback_active = False
        self.barging = False
        self.played = []
        self.closed = False
        self.playback_ended = -100.0
        self.delay = 0.0
        self.previous_text = self.assistant_text = ""

    def start(self):
        pass

    def close(self):
        self.closed = True

    async def read_input(self):
        return await self.input.get()

    def play(self, data):
        self.played.append(data)

    def end_turn(self):
        self.barging = False

    def set_assistant_text(self, text):
        self.assistant_text = text

    def clear_playback(self):
        self.playback_active = False


class PhraseTests(unittest.TestCase):
    def test_a_phrase_ends_with_a_pause_and_keeps_its_beginning(self):
        phrases = Phrases()
        for _ in range(20):
            self.assertIsNone(phrases.add(QUIET))
        for _ in range(10):
            self.assertIsNone(phrases.add(LOUD))
        self.assertTrue(phrases.speaking)
        ended = [phrases.add(QUIET) for _ in range(Phrases.PAUSE)]
        self.assertEqual([bool(phrase) for phrase in ended], [False] * (Phrases.PAUSE - 1) + [True])
        self.assertGreaterEqual(ended[-1].count(LOUD), 10)
        self.assertFalse(phrases.speaking)

    def test_a_click_is_not_speech(self):
        phrases = Phrases()
        for chunk in (LOUD, QUIET, LOUD, QUIET, QUIET):
            phrases.add(chunk)
        self.assertFalse(phrases.speaking)


class CallTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.path = Path(self.folder.name) / "meeting.json"
        self.audio = FakeAudio()
        self.voices = []

        async def speaker(text, voice):
            self.voices.append((voice, text))
            yield SOUND

        self.call = MeetingCall(self.path, self.audio, speaker, lambda phrase: ("Маркетинг, а бюджет?", ""))
        self.orders = asyncio.Queue()
        self.work = asyncio.create_task(self.call.run(self.orders))

    async def asyncTearDown(self):
        self.orders.put_nowait(None)
        await asyncio.wait_for(asyncio.gather(self.work, return_exceptions=True), 3)
        self.assertTrue(self.audio.closed)
        self.folder.cleanup()

    def say(self, number, voice):
        self.orders.put_nowait({"say": {"id": number, "voice": voice, "text": f"Реплика {number}"}})

    async def until(self, ready):
        for _ in range(200):
            if ready():
                return
            await asyncio.sleep(0.01)
        self.fail(f"не дождались: {self.call.report}")

    async def test_voices_follow_each_other_and_the_next_one_is_ready(self):
        self.audio.playback_active = True
        self.say("1", "Charon")
        self.say("2", "Kore")
        await self.until(lambda: self.call.report["speaking"] == "1" and len(self.voices) == 2)
        self.assertEqual(self.voices, [("Charon", "Реплика 1"), ("Kore", "Реплика 2")])
        self.assertEqual(len(self.audio.played), 1, "вторая реплика ждёт конца первой")
        self.audio.playback_active = False
        await self.until(lambda: self.call.report["done"] == ["1", "2"])
        self.call.write()
        self.assertEqual(json.loads(self.path.read_text(encoding="utf-8"))["done"], ["1", "2"])

    async def test_person_interrupts_and_everyone_waits_for_the_words(self):
        self.audio.playback_active = True
        self.say("1", "Charon")
        self.say("2", "Kore")
        await self.until(lambda: self.call.report["speaking"] == "1")
        self.audio.barging = True
        for chunk in [LOUD] * 6:
            self.audio.input.put_nowait(chunk)
        await self.until(lambda: self.call.report["done"] == ["1", "2"])
        self.assertFalse(self.call.free.is_set())
        self.say("3", "Puck")
        await asyncio.sleep(0.05)
        self.assertEqual(len(self.audio.played), 1, "пока человек говорит, все молчат")
        for chunk in [QUIET] * Phrases.PAUSE:
            self.audio.input.put_nowait(chunk)
        await self.until(lambda: self.call.report["heard"] == ["Маркетинг, а бюджет?"])
        await self.until(lambda: "3" in self.call.report["done"])
        self.assertEqual(len(self.audio.played), 2)

    async def test_a_silent_line_does_not_end_the_call(self):
        whole = self.call.speaker

        async def speaker(text, voice):
            if text == "Реплика 1":
                raise RuntimeError("нет голоса")
            async for data in whole(text, voice):
                yield data

        self.call.speaker = speaker
        self.say("1", "Charon")
        self.say("2", "Kore")
        await self.until(lambda: self.call.report["done"] == ["1", "2"])
        self.assertIn("в чате", self.call.report["notice"])
        self.assertFalse(self.work.done())

    async def test_a_stray_sound_is_not_a_message(self):
        self.call.recognizer = lambda phrase: ("А.", "")
        for chunk in [LOUD] * 6 + [QUIET] * Phrases.PAUSE:
            self.audio.input.put_nowait(chunk)
        await self.until(lambda: self.audio.input.empty() and self.call.free.is_set())
        self.assertEqual(self.call.report["heard"], [])
        for text in ("А...", "Эм, ну", "Хм", "мм", ""):
            self.assertFalse(is_said(text), text)
        for text in ("Да", "Угу", "Ага.", "Нет", "А почему?", "5", "Я"):
            self.assertTrue(is_said(text), text)

    async def test_waiting_phrase_is_ready_and_gives_way_to_the_answer(self):
        phrase = {"voice": "Sulafat", "text": "Слышу Вас. Сейчас ответим."}
        self.orders.put_nowait({"prepare": [phrase]})
        self.say("1", "Charon")
        await self.until(lambda: self.call.phrases_ready)
        asked = len(self.voices)
        self.orders.put_nowait({"say": {"id": "wait", "filler": True, **phrase}})
        await self.until(lambda: "wait" in self.call.report["done"])
        self.assertEqual(len(self.voices), asked, "готовая фраза озвучена один раз")
        played = len(self.audio.played)
        self.call.free.clear()
        self.orders.put_nowait({"say": {"id": "late", "filler": True, **phrase}})
        self.say("2", "Kore")
        await self.until(lambda: len(self.call.waiting) == 2)
        self.call.free.set()
        await self.until(lambda: {"late", "2"} <= set(self.call.report["done"]))
        self.assertEqual(len(self.audio.played), played + 1, "вместо ожидания прозвучал ответ")

    async def test_own_voice_from_the_speakers_is_not_a_message(self):
        import time

        self.audio.assistant_text = "Склад просит: Маркетинг, а бюджет?"
        self.audio.playback_ended = time.monotonic()
        await self.call._recognize(LOUD * 6)
        self.assertEqual(self.call.report["heard"], [])
        self.audio.playback_ended -= 10
        await self.call._recognize(LOUD * 6)
        self.assertEqual(self.call.report["heard"], ["Маркетинг, а бюджет?"])

    async def test_hush_and_mute(self):
        self.audio.playback_active = True
        self.say("1", "Charon")
        await self.until(lambda: self.call.report["speaking"] == "1")
        self.orders.put_nowait({"hush": True})
        await self.until(lambda: self.call.report["done"] == ["1"] and not self.call.report["speaking"])
        self.orders.put_nowait({"mute": True})
        await self.until(lambda: self.call.muted)
        for chunk in [LOUD] * 10 + [QUIET] * Phrases.PAUSE:
            self.audio.input.put_nowait(chunk)
        await self.until(self.audio.input.empty)
        self.assertEqual(self.call.report["heard"], [])


class SpeakerTests(unittest.IsolatedAsyncioTestCase):
    async def test_the_call_model_reads_when_speech_is_over_the_limit(self):
        speaker = Speaker.__new__(Speaker)
        asked = []

        async def speech(text, voice):
            asked.append("speech")
            raise RuntimeError("429 RESOURCE_EXHAUSTED")
            yield b""

        async def aloud(text, voice):
            asked.append(voice)
            yield SOUND

        speaker._speech, speaker._read_aloud = speech, aloud
        speaker._begin()
        for _ in range(2):
            self.assertEqual([data async for data in speaker("Текст", "Kore")], [SOUND])
        self.assertEqual(asked, ["speech", "Kore", "Kore"])

    async def test_the_second_voice_starts_when_the_first_is_slow(self):
        speaker = Speaker.__new__(Speaker)

        async def slow(text, voice):
            await asyncio.sleep(60)
            yield b"slow"

        async def quick(text, voice):
            yield SOUND

        speaker._speech, speaker._read_aloud = slow, quick
        speaker._begin()
        with patch("meeting_call.SECOND_VOICE", 0.01):
            sound = await asyncio.wait_for(anext(speaker("Текст", "Kore")), 1)
        self.assertEqual(sound, SOUND)
        # Модель речи очнулась, но звонок уже говорит другими голосами.
        self.assertEqual(speaker.chosen, quick)

    async def test_windows_reads_when_gemini_keeps_silent(self):
        speaker = Speaker.__new__(Speaker)
        texts = []

        async def silent(text, voice):
            texts.append(text)
            await asyncio.sleep(60)
            yield SOUND

        speaker._speech = speaker._read_aloud = silent
        speaker._begin()
        with patch("meeting_call.FIRST_SOUND", 0.01), patch("meeting_call.windows_speech", lambda text: SOUND):
            self.assertEqual([data async for data in speaker("Я Поли, с Полиграмом", "Kore")], [SOUND])
        self.assertEqual(texts[0], "Я По\u0301ли, с Полиграмом")

    async def test_one_service_speaks_for_everyone_until_the_end(self):
        speaker = Speaker.__new__(Speaker)
        broken = set()

        async def speech(text, voice):
            if "speech" in broken:
                raise RuntimeError("500")
            yield b"speech-" + voice.encode()

        async def aloud(text, voice):
            if "aloud" in broken:
                raise RuntimeError("500")
            yield b"aloud-" + voice.encode()

        async def said(voice):
            return b"".join([data async for data in speaker("Текст", voice)])

        speaker._speech, speaker._read_aloud = speech, aloud
        speaker._begin()
        # Реплики готовятся сразу для нескольких участников.
        first = await asyncio.gather(*(said(voice) for voice in ("Kore", "Puck", "Kore")))
        self.assertEqual(first, [b"speech-Kore", b"speech-Puck", b"speech-Kore"])
        broken.add("speech")
        self.assertEqual(await said("Kore"), b"aloud-Kore")
        broken.clear()
        self.assertEqual(await said("Puck"), b"aloud-Puck")
        # Замолчали оба: чужой голос вместо участника не звучит, его текст остаётся в чате.
        broken.update(("speech", "aloud"))
        with patch("meeting_call.windows_speech", lambda text: b"windows"), self.assertRaises(RuntimeError):
            await said("Kore")


if __name__ == "__main__":
    unittest.main()
