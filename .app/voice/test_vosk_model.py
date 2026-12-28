"""Проверка пути голосовой модели для пользователей с кириллицей в имени."""

import os
import tempfile
import unittest

from vosk_model import model_argument, short_name


class ModelArgumentTest(unittest.TestCase):
    def test_ascii_path_is_unchanged(self):
        path = os.path.abspath(os.path.join(os.sep, "Polygram", "voice", "model"))
        self.assertEqual(model_argument(path), path)

    def test_user_name_is_not_passed_to_vosk(self):
        home = os.path.abspath(os.path.join(os.sep, "Users", "Андрей"))
        model = os.path.join(home, "AppData", "voice", "model")
        argument = model_argument(model, os.path.join(home, "Polygram", "Данные"))
        self.assertTrue(argument.isascii(), argument)
        self.assertEqual(argument, os.path.join("..", "..", "AppData", "voice", "model"))

    @unittest.skipUnless(os.name == "nt", "короткие имена есть только в Windows")
    def test_cyrillic_program_folder_gets_a_short_name(self):
        with tempfile.TemporaryDirectory() as folder:
            model = os.path.join(folder, "Программа", "модель")
            os.makedirs(model)
            short = short_name(model)
            if not short:
                self.skipTest("Windows не ведёт короткие имена на этом диске")
            self.assertTrue(os.path.samefile(model_argument(model, os.path.join(folder, "Карта")), model))
            self.assertTrue(short.isascii(), short)


if __name__ == "__main__":
    unittest.main()
