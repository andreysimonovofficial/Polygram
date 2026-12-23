"""Загрузка голосовой модели из любой папки Windows."""

import os
from pathlib import Path


def model_argument(path, cwd=None):
    """Возвращает путь, который прочитает Vosk.

    Библиотека не открывает пути с кириллицей, например `C:\\Users\\Андрей`.
    Относительный путь обходит общую часть с именем пользователя.
    """
    absolute = os.path.abspath(path)
    if absolute.isascii():
        return absolute
    try:
        return os.path.relpath(absolute, cwd or os.getcwd())
    except ValueError:
        return absolute


def load_model(path):
    """Загружает модель; импорт отложен, чтобы тесты не требовали Vosk."""
    from vosk import Model

    return Model(model_argument(Path(path)))
