// One program, four modes: hello | int | float | string.
use std::env;

fn int_loop() -> i64 {
    let mut acc: i64 = 0;
    for i in 0..50_000_000i64 {
        acc = (acc * 31 + i) % 1_000_000_007;
    }
    acc
}

fn float_loop() -> i64 {
    let mut sum: f64 = 0.0;
    for i in 0..100_000_000i64 {
        let denom = (2 * i + 1) as f64;
        if i % 2 == 0 {
            sum += 1.0 / denom;
        } else {
            sum -= 1.0 / denom;
        }
    }
    (sum * 1_000_000.0) as i64
}

fn string_scan() -> i64 {
    let pattern = "the quick brown fox jumps over the lazy dog. ";
    let text = pattern.repeat(23302);
    let mut count: i64 = 0;
    for _ in 0..50 {
        for b in text.bytes() {
            if b == b'e' {
                count += 1;
            }
        }
    }
    count
}

fn main() {
    let mode = env::args().nth(1).unwrap_or_else(|| "hello".to_string());
    match mode.as_str() {
        "int" => println!("{}", int_loop()),
        "float" => println!("{}", float_loop()),
        "string" => println!("{}", string_scan()),
        _ => println!("hello"),
    }
}
