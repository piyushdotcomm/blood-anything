# A small text/number toolkit: the demo unit for Blood-Anything with a PowerShell source.

# @return [double]
function twice {
    param([double]$n)
    return $n * 2.0
}

# @return [double]
function clamp {
    param([double]$n, [double]$lo, [double]$hi)
    if ($n -lt $lo) { return $lo }
    if ($n -gt $hi) { return $hi }
    return $n
}

# @return [string]
function slugify {
    param([string]$text)
    $words = @($text.Trim().ToLowerInvariant() -split ' +' | Where-Object { $_.Length -gt 0 })
    return ($words -join '-')
}

# @return [int64]
function count_words {
    param([string]$text)
    $words = @($text.Trim() -split ' +' | Where-Object { $_.Length -gt 0 })
    return [int64]$words.Count
}

# @return [double[]]
function double_all {
    param([double[]]$xs)
    $out = [System.Collections.Generic.List[double]]::new()
    foreach ($x in $xs) { $out.Add($x * 2.0) }
    return ,$out.ToArray()
}

# @return [double]
function parse_positive {
    param([string]$text)
    $trimmed = $text.Trim()
    if ($trimmed.Length -eq 0) { throw "empty input" }
    $value = 0.0
    $style = [System.Globalization.NumberStyles]::Float
    $culture = [System.Globalization.CultureInfo]::InvariantCulture
    if (-not [double]::TryParse($trimmed, $style, $culture, [ref]$value)) {
        throw "not a positive number"
    }
    if ([double]::IsNaN($value) -or [double]::IsInfinity($value) -or $value -le 0.0) {
        throw "not a positive number"
    }
    return $value
}
