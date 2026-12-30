# One program, four modes: hello | int | float | string.
import sys


def int_loop() -> int:
    acc = 0
    for i in range(50_000_000):
        acc = (acc * 31 + i) % 1_000_000_007
    return acc


def float_loop() -> int:
    total = 0.0
    for i in range(100_000_000):
        denom = float(2 * i + 1)
        if i % 2 == 0:
            total += 1.0 / denom
        else:
            total -= 1.0 / denom
    return int(total * 1_000_000.0)


def string_scan() -> int:
    pattern = "the quick brown fox jumps over the lazy dog. "
    text = pattern * 23302
    count = 0
    for _ in range(50):
        for ch in text:
            if ch == "e":
                count += 1
    return count


mode = sys.argv[1] if len(sys.argv) > 1 else "hello"
if mode == "int":
    print(int_loop())
elif mode == "float":
    print(float_loop())
elif mode == "string":
    print(string_scan())
else:
    print("hello")
