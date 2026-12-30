// A small text/number toolkit: the demo unit for Blood-Anything with a Kotlin source.

fun twice(n: Double): Double {
    return n * 2.0
}

fun clamp(n: Double, lo: Double, hi: Double): Double {
    if (n < lo) return lo
    if (n > hi) return hi
    return n
}

fun slugify(text: String): String {
    val words = text.trim().lowercase().split(Regex(" +")).filter { it.isNotEmpty() }
    return words.joinToString("-")
}

fun count_words(text: String): Long {
    val words = text.trim().split(Regex(" +")).filter { it.isNotEmpty() }
    return words.size.toLong()
}

fun double_all(xs: List<Double>): List<Double> {
    return xs.map { it * 2.0 }
}

fun parse_positive(text: String): Double {
    val trimmed = text.trim()
    if (trimmed.isEmpty()) throw IllegalArgumentException("empty input")
    val value = trimmed.toDoubleOrNull()
        ?: throw IllegalArgumentException("not a positive number")
    if (!value.isFinite() || value <= 0.0) {
        throw IllegalArgumentException("not a positive number")
    }
    return value
}
