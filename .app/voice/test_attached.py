import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

import attached

W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'
X = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"'


class AttachedTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def file(self, name, data):
        path = self.folder / name
        path.write_bytes(data)
        return str(path)

    def office(self, name, parts):
        with zipfile.ZipFile(self.folder / name, "w") as archive:
            for part, text in parts.items():
                archive.writestr(part, text)
        return str(self.folder / name)

    def text(self, path):
        return attached.read([path])[0]["text"]

    def test_pictures_and_pdf_reach_the_model_whole(self):
        files = attached.read([self.file("Фото.JPG", b"photo"), self.file("План.pdf", b"%PDF")])
        self.assertEqual([(file["mime"], file["data"]) for file in files], [("image/jpeg", b"photo"), ("application/pdf", b"%PDF")])
        gemini = attached.for_gemini(files)
        self.assertEqual((gemini[1].text, gemini[2].inline_data.data), ("ФАЙЛ «Фото.JPG»:", b"photo"))
        other = attached.for_openai(files)
        self.assertEqual([part["type"] for part in other], ["text", "text", "image_url", "text", "file"])

    def test_text_is_read_in_any_usual_encoding(self):
        for coding in ("utf-8", "utf-8-sig", "utf-16", "cp1251"):
            self.assertEqual(self.text(self.file("Заметка.txt", "Привет, Поли".encode(coding))), "Привет, Поли", coding)

    def test_office_documents_give_their_text(self):
        word = f"<w:document {W}><w:p><w:r><w:t>Первая </w:t></w:r><w:r><w:t>строка</w:t></w:r></w:p><w:p><w:r><w:t>Вторая</w:t></w:r></w:p></w:document>"
        self.assertEqual(self.text(self.office("План.docx", {"word/document.xml": word})), "Первая строка\nВторая")
        words = f"<sst {X}><si><t>Скачивания</t></si></sst>"
        sheet = f'<worksheet {X}><sheetData><row><c t="s"><v>0</v></c><c><v>120</v></c></row></sheetData></worksheet>'
        table = self.office("Числа.xlsx", {"xl/worksheets/sheet1.xml": sheet, "xl/sharedStrings.xml": words})
        self.assertEqual(self.text(table), "Лист 1\nСкачивания\t120")

    def test_what_cannot_be_read_is_named_and_nothing_breaks(self):
        self.assertIn("нет на этом компьютере", self.text(str(self.folder / "нет.txt")))
        self.assertIn("не читаются", self.text(self.file("app.exe", b"MZ\0\0")))
        self.assertIn("не прочитан", self.text(self.file("битый.docx", b"zip")))
        self.assertIn("app.exe", self.text(str(self.folder)))
        with patch("attached.MEDIA_LIMIT", 6):
            files = attached.read([self.file("1.png", b"12345"), self.file("2.png", b"12345")])
        self.assertEqual(("data" in files[0], "слишком большой" in files[1]["text"]), (True, True))


if __name__ == "__main__":
    unittest.main()
