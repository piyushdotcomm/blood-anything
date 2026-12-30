<?php
// One program, four modes: hello | int | float | string.

function int_loop(): int
{
    $acc = 0;
    for ($i = 0; $i < 50000000; $i++) {
        $acc = ($acc * 31 + $i) % 1000000007;
    }
    return $acc;
}

function float_loop(): int
{
    $sum = 0.0;
    for ($i = 0; $i < 100000000; $i++) {
        $denom = (float) (2 * $i + 1);
        if ($i % 2 === 0) {
            $sum += 1.0 / $denom;
        } else {
            $sum -= 1.0 / $denom;
        }
    }
    return (int) ($sum * 1000000.0);
}

function string_scan(): int
{
    $pattern = "the quick brown fox jumps over the lazy dog. ";
    $text = str_repeat($pattern, 23302);
    $len = strlen($text);
    $count = 0;
    for ($pass = 0; $pass < 50; $pass++) {
        for ($i = 0; $i < $len; $i++) {
            if ($text[$i] === 'e') {
                $count++;
            }
        }
    }
    return $count;
}

$mode = $argv[1] ?? "hello";
if ($mode === "int") {
    echo int_loop() . "\n";
} elseif ($mode === "float") {
    echo float_loop() . "\n";
} elseif ($mode === "string") {
    echo string_scan() . "\n";
} else {
    echo "hello\n";
}
