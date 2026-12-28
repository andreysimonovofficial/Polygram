"""Загрузка голосовой модели из любой папки Windows."""

import os
from pathlib import Path


def model_argument(path, cwd=None):
    """Возвращает путь, который прочитает Vosk.

    Библиотека не открывает пути с кириллицей, например `C:\\Users\\Андрей`.
    Относительный путь обходит общую часть с именем пользователя, а короткое имя Windows —
    кириллицу в самой папке программы или другой диск.
    """
    absolute = os.path.abspath(path)
    if absolute.isascii():
        return absolute
    try:
        relative = os.path.relpath(absolute, cwd or os.getcwd())
    except ValueError:
        relative = absolute
    return relative if relative.isascii() else short_name(absolute) or relative


def short_name(path):
    """Имя вида `C:\\PROGRA~1`, если Windows его завела."""
    if os.name != "nt":
        return ""
    import ctypes

    name = ctypes.create_unicode_buffer(1024)
    size = ctypes.windll.kernel32.GetShortPathNameW(path, name, len(name))
    return name.value if 0 < size < len(name) and name.value.isascii() else ""


def load_model(path):
    """Загружает модель; импорт отложен, чтобы тесты не требовали Vosk."""
    from vosk import Model

    return Model(model_argument(Path(path)))
