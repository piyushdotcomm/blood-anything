package textkit

import "strings"

func Twice(n float64) float64 {
	return n * 2.0
}

func Clamp(n, lo, hi float64) float64 {
	if n < lo {
		return lo
	}
	if n > hi {
		return hi
	}
	return n
}

func Slugify(text string) string {
	lower := strings.ToLower(strings.TrimSpace(text))
	parts := strings.Split(lower, " ")
	kept := make([]string, 0)
	for _, part := range parts {
		if part != "" {
			kept = append(kept, part)
		}
	}
	return strings.Join(kept, "-")
}

func CountWords(text string) int64 {
	trimmed := strings.TrimSpace(text)
	if trimmed == "" {
		return 0
	}
	parts := strings.Split(trimmed, " ")
	var count int64 = 0
	for _, part := range parts {
		if part != "" {
			count++
		}
	}
	return count
}

func DoubleAll(xs []float64) []float64 {
	out := make([]float64, 0, len(xs))
	for _, x := range xs {
		out = append(out, x*2.0)
	}
	return out
}
