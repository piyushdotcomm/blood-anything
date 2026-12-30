// A small text/number toolkit: the demo unit for Blood-Anything with a Rust source.

pub fn double(n: f64) -> f64 {
    n * 2.0
}

pub fn clamp(n: f64, lo: f64, hi: f64) -> f64 {
    if n < lo {
        lo
    } else if n > hi {
        hi
    } else {
        n
    }
}

pub fn slugify(text: &str) -> String {
    text.trim()
        .to_lowercase()
        .split(' ')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

pub fn count_words(text: &str) -> i64 {
    text.trim()
        .split(' ')
        .filter(|word| !word.is_empty())
        .count() as i64
}

pub fn double_all(xs: Vec<f64>) -> Vec<f64> {
    xs.iter().map(|x| x * 2.0).collect()
}

pub fn first_or_none(xs: Vec<i64>) -> Option<i64> {
    xs.first().copied()
}

pub fn parse_positive(text: &str) -> f64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        panic!("empty input");
    }
    match trimmed.parse::<f64>() {
        Ok(value) if value.is_finite() && value > 0.0 => value,
        _ => panic!("not a positive number"),
    }
}
