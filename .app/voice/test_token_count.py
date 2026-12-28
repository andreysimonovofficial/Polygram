import unittest
from types import SimpleNamespace

import token_count


class TokenCountTests(unittest.TestCase):
    def test_answers_of_one_request_are_added(self):
        status = SimpleNamespace()
        first = SimpleNamespace(prompt_token_count=100, cached_content_token_count=40, candidates_token_count=7, thoughts_token_count=3)
        token_count.add(status, token_count.of_gemini(first))
        token_count.add(status, token_count.of_openai({"prompt_tokens": 50, "completion_tokens": 5, "prompt_tokens_details": {"cached_tokens": 10}}))
        self.assertEqual(status.tokens, {"read": 100, "reread": 50, "written": 15})

    def test_missing_numbers_are_zero(self):
        self.assertEqual(token_count.of_openai(None), {"read": 0, "reread": 0, "written": 0})
        live = SimpleNamespace(prompt_token_count=9, response_token_count=2, cached_content_token_count=None)
        self.assertEqual(token_count.of_gemini(live), {"read": 9, "reread": 0, "written": 2})


if __name__ == "__main__":
    unittest.main()
