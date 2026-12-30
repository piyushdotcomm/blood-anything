"""A small text/number toolkit: the demo unit for Blood-Anything with a Python source."""

import math


def double(n: float) -> float:
    return n * 2


def clamp(n: float, lo: float, hi: float) -> float:
    if n < lo:
        return lo
    if n > hi:
        return hi
    return n


def slugify(text: str) -> str:
    words = [word for word in text.strip().lower().split(" ") if word]
    return "-".join(words)


def count_words(text: str) -> int:
    return len([word for word in text.strip().split(" ") if word])


def double_all(xs: list[float]) -> list[float]:
    return [x * 2 for x in xs]


def first_or_none(xs: list[int]) -> int | None:
    return xs[0] if xs else None


def parse_positive(text: str) -> float:
    trimmed = text.strip()
    if len(trimmed) == 0:
        raise ValueError("empty input")
    try:
        value = float(trimmed)
    except ValueError:
        raise ValueError("not a positive number")
    if not math.isfinite(value) or value <= 0:
        raise ValueError("not a positive number")
    return value
