"""События Gemini Live проверяются на модельных ответах без облака и микрофона."""

import asyncio
import io
import os
import unittest
from types import SimpleNamespace
from unittest.mock import patch

import gemini_live
from gemini_live import GREETING, GREETING_AGAIN, GeminiLiveSession, safe_error


class FakeStatus:
    def __init__(self):
        self.updates = []
        self.state = ""
        self.last_heard = ""
        self.response = ""

    def update(self, state=None, heard=None, response=None, **kwargs):
        self.updates.append({"state": state, "heard": heard, "response": response})
        if state is not None:
            self.state = state
        if heard is not None:
            self.last_heard = heard
        if response is not None:
            self.response = response


class FakeAudio:
    def __init__(self):
        self.played = []
        self.cleared = 0
        self.assistant_text = ""

    def set_assistant_text(self, text):
        self.assistant_text = text

    def play(self, data):
        self.played.append(data)

    def person_heard(self):
        pass

    def clear_playback(self):
        self.cleared += 1

    def end_turn(self):
        pass

    async def wait_until_played(self):
        return True


class FakeBridge:
    def call(self, method, params=None):
        return {"id": "process-1", "saved": True}


class FakeSession:
    def __init__(self):
        self.tool_responses = []
        self.texts = []

    async def send_realtime_input(self, text):
        self.texts.append(text)

    async def send_tool_response(self, function_responses):
        self.tool_responses.extend(function_responses)


class GeminiLiveEventTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.status = FakeStatus()
        self.live = GeminiLiveSession(FakeBridge(), self.status)
        self.audio = FakeAudio()
        self.session = FakeSession()

    async def test_audio_transcripts_and_tool_result_are_all_processed(self):
        response = SimpleNamespace(
            session_resumption_update=SimpleNamespace(resumable=True, new_handle="resume-1"),
            go_away=None,
            server_content=SimpleNamespace(
                model_turn=SimpleNamespace(
                    parts=[SimpleNamespace(inline_data=SimpleNamespace(data=b"pcm"))]
                ),
                input_transcription=SimpleNamespace(text="Создай "),
                output_transcription=SimpleNamespace(text="Создаю "),
                interrupted=False,
                turn_complete=False,
            ),
            tool_call=SimpleNamespace(
                function_calls=[
                    SimpleNamespace(
                        id="call-1",
                        name="create_object",
                        args={"name": "Проект", "kind": "process"},
                    )
                ]
            ),
        )
        await self.live.handle_response(self.session, self.audio, response)
        await self.live.calls

        self.assertEqual(self.live.resumption_handle, "resume-1")
        self.assertEqual(self.audio.played, [b"pcm"])
        self.assertEqual(self.status.last_heard, "Создай ")
        self.assertEqual(self.status.response, "Создаю ")
        self.assertEqual(len(self.session.tool_responses), 1)
        tool_response = self.session.tool_responses[0]
        self.assertEqual(tool_response.id, "call-1")
        self.assertTrue(tool_response.response["result"]["saved"])

    async def test_poly_hears_while_an_action_runs_and_never_repeats_it(self):
        done, gate = [], asyncio.Event()

        async def slow(name, args):
            await gate.wait()
            done.append(args["name"])
            return {"result": {"saved": True}}

        def asked(id, name):
            call = SimpleNamespace(id=id, name="create_object", args={"name": name})
            return SimpleNamespace(tool_call=SimpleNamespace(function_calls=[call]))

        self.live.tools.execute = slow
        await self.live.handle_response(self.session, self.audio, asked("1", "Отдел"))
        await self.live.handle_response(self.session, self.audio, asked("2", "Процесс"))
        words = SimpleNamespace(input_transcription=SimpleNamespace(text="И ещё одно дело"))
        await self.live.handle_response(self.session, self.audio, SimpleNamespace(server_content=words))
        self.assertEqual((self.status.last_heard, done), ("И ещё одно дело", []))
        await asyncio.sleep(0)
        await self.live.handle_response(self.session, self.audio, SimpleNamespace(tool_call_cancellation=SimpleNamespace(ids=["1"])))
        gate.set()
        await self.live.calls
        self.assertEqual(done, ["Отдел", "Процесс"], "по порядку")
        self.assertEqual([answer.id for answer in self.session.tool_responses], ["2"])
        await self.live.handle_response(self.session, self.audio, asked("3", "Отдел"))
        await self.live.calls
        self.assertEqual(done, ["Отдел", "Процесс"], "сделанное не повторяется")
        self.assertEqual(self.session.tool_responses[-1].id, "3")

    async def test_last_token_count_of_a_turn_goes_with_the_turn(self):
        self.live.input_text = "Привет"
        self.live.output_text = "Здравствуйте"
        for read in (100, 120):
            used = SimpleNamespace(prompt_token_count=read, response_token_count=8)
            await self.live.handle_response(self.session, self.audio, SimpleNamespace(usage_metadata=used))
        with patch("gemini_live.write_voice_event") as write_event:
            self.live.emit_turn()
        self.assertEqual(write_event.call_args.kwargs["usage"], {"read": 120, "reread": 0, "written": 8})
        self.assertIsNone(self.live.used)

    async def test_barge_in_clears_audio_and_turn_completion_restores_listening(self):
        interrupted = SimpleNamespace(
            session_resumption_update=None,
            go_away=None,
            server_content=SimpleNamespace(
                model_turn=None,
                input_transcription=None,
                output_transcription=None,
                interrupted=True,
                turn_complete=True,
            ),
            tool_call=None,
        )
        await self.live.handle_response(self.session, self.audio, interrupted)
        self.assertEqual(self.audio.cleared, 1)
        self.assertEqual(self.status.state, "listening")

    async def test_turn_completion_emits_one_deduplicated_chat_event(self):
        self.live.input_text = "Создай процесс"
        self.live.output_text = "Процесс создан"
        completed = SimpleNamespace(
            session_resumption_update=None,
            go_away=None,
            server_content=SimpleNamespace(
                model_turn=None,
                input_transcription=None,
                output_transcription=None,
                interrupted=False,
                turn_complete=True,
            ),
            tool_call=None,
        )
        with patch("gemini_live.write_voice_event") as write_event:
            await self.live.handle_response(self.session, self.audio, completed)
            await self.live.handle_response(self.session, self.audio, completed)
        write_event.assert_called_once_with(
            f"{self.live.session_id}:1",
            "Создай процесс",
            "Процесс создан",
            interrupted=False,
            told=[],
            usage=None,
        )

    async def test_successful_creation_turn_is_saved_with_short_reply(self):
        self.live.input_text = "Создай процесс Маркетинг"
        self.live.input_open = True
        self.live.output_text = "Создала процесс Маркетинг и добавила описание."
        self.live.creation_completed = True
        completed = SimpleNamespace(
            session_resumption_update=None,
            go_away=None,
            server_content=SimpleNamespace(
                model_turn=None,
                input_transcription=None,
                output_transcription=None,
                interrupted=False,
                turn_complete=True,
            ),
            tool_call=None,
        )
        with patch("gemini_live.write_voice_event") as write_event:
            await self.live.handle_response(self.session, self.audio, completed)
        write_event.assert_called_once_with(
            f"{self.live.session_id}:1",
            "Создай процесс Маркетинг",
            "Готово.",
            interrupted=False,
            told=[],
            usage=None,
        )
        self.assertEqual(self.status.response, "Готово.")

    async def test_self_echo_transcript_is_not_accepted_as_user_input(self):
        self.live.output_text = "Поли слушает вас и помогает с картой"
        response = SimpleNamespace(
            session_resumption_update=None,
            go_away=None,
            server_content=SimpleNamespace(
                model_turn=None,
                input_transcription=SimpleNamespace(text="Поли слушает вас"),
                output_transcription=None,
                interrupted=False,
                turn_complete=False,
            ),
            tool_call=None,
        )
        await self.live.handle_response(self.session, self.audio, response)
        self.assertEqual(self.live.input_text, "")
        self.assertEqual(self.status.last_heard, "")

    async def test_tour_goes_on_after_a_story_and_waits_after_a_question(self):
        completed = SimpleNamespace(
            session_resumption_update=None,
            go_away=None,
            server_content=SimpleNamespace(
                model_turn=None,
                input_transcription=None,
                output_transcription=None,
                interrupted=False,
                turn_complete=True,
            ),
            tool_call=None,
        )
        with patch("gemini_live.write_voice_event"):
            for text, speaking, expected in (
                ("Отдел PR.", True, 1),
                ("Отдел PR. Подробнее или дальше?", True, 1),
                ("Обычный ответ.", False, 1),
            ):
                self.live.output_text = text
                self.live.tools.tour_speaking = speaking
                await self.live.handle_response(self.session, self.audio, completed)
                await asyncio.sleep(0.01)
                self.assertEqual(len(self.session.texts), expected, text)

    async def test_microphone_listens_before_connection_and_survives_a_reconnect(self):
        steps = []
        session = self.session

        class Connection:
            async def __aenter__(self):
                steps.append("connected")
                return session

            async def __aexit__(self, *_):
                return False

        class CallAudio(FakeAudio):
            speaking = False

            def __init__(self, *_, **__):
                super().__init__()

            def start(self):
                steps.append("microphone")

            def close(self):
                steps.append("closed")

            async def wait_until_played(self):
                return True

            def heard_speech(self):
                return self.speaking

        async def finished(*_):
            return None

        client = SimpleNamespace(
            aio=SimpleNamespace(live=SimpleNamespace(connect=lambda **_: Connection()))
        )

        async def two_connections(bridge, status, audio, news):
            live = GeminiLiveSession(bridge, status, audio)
            live._send_audio = finished
            live._receive = finished
            await live.run_once(client)
            await live.run_once(client)

        with (
            patch.dict(os.environ, {"GEMINI_API_KEY": "key"}),
            patch.object(gemini_live, "LiveAudio", CallAudio),
            patch.object(gemini_live, "_keep_connected", two_connections),
        ):
            await gemini_live.run_gemini_live(FakeBridge(), self.status)
            self.assertEqual(steps, ["microphone", "connected", "connected", "closed"])
            self.assertEqual(session.texts, [GREETING])
            session.texts.clear()
            with patch.dict(os.environ, {"POLYGRAM_CALL_GREETED": "1"}):
                await gemini_live.run_gemini_live(FakeBridge(), self.status)
            self.assertEqual(session.texts, [GREETING_AGAIN], "второй раз за день не представляются")
            session.texts.clear()
            with patch.dict(os.environ, {"POLYGRAM_CALL_GREETED": "1", "POLYGRAM_CALL_BEGUN": "1", "POLYGRAM_POLY_MEMORY": "НАЧАТОЕ: эфир"}):
                await gemini_live.run_gemini_live(FakeBridge(), self.status)
                self.assertIn("НАЧАТОЕ: эфир", gemini_live.call_instruction())
            self.assertIn("«Алло».", session.texts[0])
            self.assertIn("вернись к самому важному делу", session.texts[0])
            # Человек заговорил раньше соединения: Поли отвечает ему, а не здоровается поверх.
            session.texts.clear()
            CallAudio.speaking = True
            await gemini_live.run_gemini_live(FakeBridge(), self.status)
        self.assertEqual(session.texts, [])

    async def test_agent_answer_is_told_when_both_are_silent(self):
        class Session:
            def __init__(self):
                self.texts = []

            async def send_realtime_input(self, text):
                self.texts.append(text)

        session = Session()
        audio = FakeAudio()
        audio.playback_active = False
        with patch.object(gemini_live, "NEWS_PAUSE", 0.05), patch.object(gemini_live, "NEWS_WAIT", 0.5):
            stream = io.StringIO('{"id": "a1", "from": "Помощник", "text": "Лучше второй"}\n')
            live = GeminiLiveSession(FakeBridge(), self.status, audio, gemini_live.listen_to_news(stream))
            live.input_open = True
            task = asyncio.create_task(live._tell_news(session, audio))
            await asyncio.sleep(0.3)
            self.assertEqual(session.texts, [], "человека не перебивают")
            live.input_open = False
            await asyncio.sleep(0.3)
            self.assertEqual(len(session.texts), 1)
            self.assertIn("«Помощник»", session.texts[0])
            self.assertIn("Лучше второй", session.texts[0])
            await asyncio.sleep(0.7)
            self.assertEqual(len(session.texts), 2, "без ответа Поли напоминание повторяется")
            live.creation_completed = True
            with patch("gemini_live.write_voice_event") as write_event:
                live.output_text = "Создала."
                live.telling, news = None, live.telling
                live.emit_turn(False)
                live.telling, live.turn_emitted, live.output_text = news, False, "Лучше второй."
                live.emit_turn(False)
            self.assertEqual([call.args[2] for call in write_event.call_args_list], ["Готово.", "Лучше второй."])
            self.assertEqual(write_event.call_args.kwargs["told"], ["a1"])
            self.assertIsNone(live.telling)
            task.cancel()

    async def test_missing_microphone_is_explained(self):
        class Silent(FakeAudio):
            def __init__(self, *_, **__):
                super().__init__()

            def start(self):
                raise OSError("нет устройства")

            def close(self):
                pass

        with patch.dict(os.environ, {"GEMINI_API_KEY": "key"}), patch.object(gemini_live, "LiveAudio", Silent):
            with self.assertRaisesRegex(RuntimeError, "Микрофон"):
                await gemini_live.run_gemini_live(FakeBridge(), self.status)

    def test_a_node_keeps_its_own_voice(self):
        self.assertNotIn("voice_config", self.live.connection_config()["speech_config"])
        with patch.dict(os.environ, {"POLYGRAM_CALL_VOICE": "Kore"}):
            voice = self.live.connection_config()["speech_config"]["voice_config"]
        self.assertEqual(voice["prebuilt_voice_config"]["voice_name"], "Kore")

    def test_tour_is_a_separate_opt_in_live_interaction(self):
        config = self.live.connection_config()
        instruction = config["system_instruction"]
        self.assertIn("Экскурсия — отдельный режим только по явной просьбе", instruction)
        self.assertIn("строго по одному шагу", instruction)
        self.assertIn("сообщению пользователя и родительскому Отделу", instruction)
        self.assertIn("При каждом вызове add_metric обязательно", instruction)
        self.assertIn("каждый инструмент это подтвердил", instruction)
        declarations = config["tools"][0]["function_declarations"]
        self.assertIn("get_tour", {item["name"] for item in declarations})

    def test_poly_description_extends_live_prompt_only_when_set(self):
        with patch.dict(os.environ, {"POLYGRAM_POLY_DESCRIPTION": " "}, clear=False):
            base = self.live.connection_config()["system_instruction"]
        with patch.dict(os.environ, {"POLYGRAM_POLY_DESCRIPTION": "Говори о кристаллах"}, clear=False):
            extended = self.live.connection_config()["system_instruction"]
        self.assertNotIn("ОПИСАНИЕ ПОЛИ", base)
        self.assertIn("КАК ГОВОРИТЬ", base)
        self.assertIn("КАК ГОВОРИТЬ", extended)
        self.assertIn("Говори о кристаллах", extended)

    def test_call_to_a_node_speaks_for_that_node(self):
        with patch.dict(
            os.environ,
            {"POLYGRAM_NODE_INSTRUCTION": "Ты — Агент Процесса «Склад»", "POLYGRAM_CALL_TARGET": "205",
             "POLYGRAM_CALL_WORDS": "Собеседник: Коробок сорок"},
            clear=False,
        ):
            live = GeminiLiveSession(FakeBridge(), FakeStatus())
            instruction = live.connection_config()["system_instruction"]
        self.assertTrue(instruction.startswith("Ты — Агент Процесса «Склад»"))
        self.assertIn("голосовой звонок", instruction)
        self.assertIn("Коробок сорок", instruction)
        self.assertEqual(live.tools.source_node_id, "205")
        tools = live.connection_config()["tools"][0]["function_declarations"]
        self.assertNotIn("show_place", {tool["name"] for tool in tools})

    def test_diagnostic_error_does_not_expose_api_key(self):
        with patch.dict(os.environ, {"GEMINI_API_KEY": "secret-key"}, clear=False):
            self.assertNotIn("secret-key", safe_error(RuntimeError("bad secret-key")))


if __name__ == "__main__":
    unittest.main()
