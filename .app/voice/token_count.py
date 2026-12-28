"""Сколько токенов ушло на ответ. Цену Gemini не присылает, поэтому считаются только токены."""


def _number(source, *names):
    for name in names:
        value = source.get(name) if isinstance(source, dict) else getattr(source, name, None)
        if isinstance(value, int):
            return value
    return 0


def of_gemini(metadata):
    """Счётчики Gemini. Повторно прочитанное входит в общее число прочитанного."""
    reread = _number(metadata, "cached_content_token_count")
    read = _number(metadata, "prompt_token_count") + _number(metadata, "tool_use_prompt_token_count")
    written = _number(metadata, "candidates_token_count", "response_token_count") + _number(metadata, "thoughts_token_count")
    return {"read": max(read - reread, 0), "reread": reread, "written": written}


def of_openai(usage):
    """Счётчики LiteLLM."""
    usage = usage or {}
    reread = _number(usage.get("prompt_tokens_details") or {}, "cached_tokens")
    return {
        "read": max(_number(usage, "prompt_tokens") - reread, 0),
        "reread": reread,
        "written": _number(usage, "completion_tokens"),
    }


def add(status, tokens):
    """Одно поручение может состоять из нескольких ответов модели."""
    total = getattr(status, "tokens", None) or {}
    status.tokens = {name: total.get(name, 0) + number for name, number in tokens.items()}
