<?php
// A small text/number toolkit: the demo unit for Blood-Anything with a PHP source.

function twice(float $n): float
{
    return $n * 2.0;
}

function clamp(float $n, float $lo, float $hi): float
{
    if ($n < $lo) {
        return $lo;
    }
    if ($n > $hi) {
        return $hi;
    }
    return $n;
}

function slugify(string $text): string
{
    $lower = mb_strtolower(trim($text), 'UTF-8');
    $parts = explode(' ', $lower);
    $kept = array_values(array_filter($parts, fn ($word) => strlen($word) > 0));
    return implode('-', $kept);
}

function count_words(string $text): int
{
    $parts = explode(' ', trim($text));
    $kept = array_filter($parts, fn ($word) => strlen($word) > 0);
    return count($kept);
}

function parse_positive(string $text): float
{
    $trimmed = trim($text);
    if (strlen($trimmed) === 0) {
        throw new InvalidArgumentException('empty input');
    }
    if (!is_numeric($trimmed)) {
        throw new InvalidArgumentException('not a positive number');
    }
    $value = (float) $trimmed;
    if (!is_finite($value) || $value <= 0.0) {
        throw new InvalidArgumentException('not a positive number');
    }
    return $value;
}
