//! Fresh inputs for the held-out gate step and `blood-anything fuzz`.
//!
//! Recorded cases prove the port matches the inputs it was shown. Fresh inputs
//! the port has never seen catch a lookup table of recorded answers: type-driven
//! random inputs plus one-step perturbations of recorded arguments, generated
//! from a seed that is thrown away after the run (pass `--held-out-seed` to
//! replay one).

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use crate::unit::bloodport::Function;
use crate::unit::types::Ty;

/// xorshift64*: small, deterministic, good enough for inputs.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }

    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    pub fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// splitmix64, used to mix a run seed with a function name.
pub fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

pub fn seed_for(seed: u64, function: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in function.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    splitmix(seed ^ hash)
}

/// Words chosen to exercise trimming, case folding (including non-ASCII),
/// separators, digits-as-text and punctuation without wandering into
/// locale-specific case tables (no Turkish dotted I).
const WORDS: &[&str] = &[
    "hello", "World", "slug", "Test", "café", "ÜBER", "straße", "foo", "bar", "MiXeD", "a", "Z",
    "x", "9", "42", "---", "_",
];
const SEPARATORS: &[&str] = &[" ", "  ", "-", "_", " ", ""];
const PUNCT: &[&str] = &["", "", "", "!", "?", ".", "-", "_", " ", "  "];

fn random_string(rng: &mut Rng) -> String {
    match rng.below(5) {
        0 => String::new(),
        1 => {
            // Letters only, mixed case.
            let len = rng.below(9);
            (0..len)
                .map(|_| {
                    let c = (b'a' + rng.below(26) as u8) as char;
                    if rng.chance(30) {
                        c.to_ascii_uppercase()
                    } else {
                        c
                    }
                })
                .collect()
        }
        2 => {
            // Digits only (a number written as text, never hex/exponent forms).
            let len = 1 + rng.below(4);
            (0..len)
                .map(|_| char::from(b'0' + rng.below(10) as u8))
                .collect()
        }
        3 => {
            let word = WORDS[rng.below(WORDS.len())];
            format!("{word}{}", PUNCT[rng.below(PUNCT.len())])
        }
        _ => {
            let count = 1 + rng.below(3);
            let mut s = String::new();
            if rng.chance(25) {
                s.push(' ');
            }
            for i in 0..count {
                if i > 0 {
                    s.push_str(SEPARATORS[rng.below(SEPARATORS.len())]);
                }
                let word = WORDS[rng.below(WORDS.len())];
                if rng.chance(20) {
                    s.push_str(&word.to_lowercase());
                } else {
                    s.push_str(word);
                }
            }
            if rng.chance(25) {
                s.push(' ');
            }
            s
        }
    }
}

fn random_f64(rng: &mut Rng) -> f64 {
    match rng.below(6) {
        0 => 0.0,
        1 => rng.below(41) as f64 - 20.0,
        2 => -(rng.below(41) as f64 - 20.0),
        3 => rng.below(2000) as f64 / 10.0 - 100.0,
        4 => rng.below(2000) as f64 / 100.0 - 10.0,
        _ => rng.below(100) as f64 * 0.25 - 12.5,
    }
}

fn random_i64(rng: &mut Rng) -> i64 {
    match rng.below(5) {
        0 => 0,
        1 => rng.below(21) as i64 - 10,
        2 => -(rng.below(21) as i64),
        3 => rng.below(2001) as i64 - 1000,
        _ => [1, -1, 2, 7, 42, 255, 1000, -100][rng.below(8)],
    }
}

/// A random value of `ty`.
pub fn random_value(ty: &Ty, rng: &mut Rng) -> Value {
    match ty {
        Ty::Str => Value::from(random_string(rng)),
        Ty::F64 => json!(random_f64(rng)),
        Ty::I64 => json!(random_i64(rng)),
        Ty::Bool => json!(rng.chance(50)),
        Ty::Vec { elem } => {
            let len = rng.below(5);
            Value::Array((0..len).map(|_| random_value(elem, rng)).collect())
        }
        Ty::Option { elem } => {
            if rng.chance(35) {
                Value::Null
            } else {
                random_value(elem, rng)
            }
        }
        Ty::Struct { fields, .. } => {
            let mut map = Map::new();
            for field in fields {
                map.insert(field.name.clone(), random_value(&field.ty, rng));
            }
            Value::Object(map)
        }
        Ty::Enum { variants, .. } => Value::from(variants[rng.below(variants.len())].wire.clone()),
    }
}

fn toggle_case(s: &str, rng: &mut Rng) -> Option<String> {
    let positions: Vec<usize> = s
        .char_indices()
        .filter(|(_, c)| c.is_ascii_alphabetic())
        .map(|(i, _)| i)
        .collect();
    if positions.is_empty() {
        return None;
    }
    let at = positions[rng.below(positions.len())];
    let mut out = s.to_string();
    let ch = s[at..].chars().next()?;
    let flipped = if ch.is_ascii_lowercase() {
        ch.to_ascii_uppercase()
    } else {
        ch.to_ascii_lowercase()
    };
    out.replace_range(at..at + ch.len_utf8(), &flipped.to_string());
    Some(out)
}

/// Change one value by a single step, keeping its type. Always returns a value
/// different from `value` whenever the type has more than one inhabitant.
pub fn perturb_value(ty: &Ty, value: &Value, rng: &mut Rng) -> Value {
    match ty {
        Ty::Str => {
            let original = value.as_str().unwrap_or("");
            let candidate = match rng.below(5) {
                0 => toggle_case(original, rng),
                1 => Some(format!("{original} ")),
                2 => Some(original.replace(' ', "-")),
                3 => Some(format!("{original}a")),
                _ => Some(format!(" {original}")),
            }
            .unwrap_or_default();
            if candidate != original {
                Value::from(candidate)
            } else {
                Value::from(format!("{original}z"))
            }
        }
        Ty::F64 => {
            let original = value.as_f64().unwrap_or(0.0);
            let mut candidate = match rng.below(4) {
                0 => -original,
                1 => original + 1.0,
                2 => original * 2.0,
                _ => 0.0,
            };
            if candidate == original || !candidate.is_finite() {
                candidate = original + 1.5;
            }
            json!(candidate)
        }
        Ty::I64 => {
            let original = value.as_i64().unwrap_or(0);
            let mut candidate = match rng.below(4) {
                0 => original.wrapping_add(1),
                1 => original.wrapping_sub(1),
                2 => original.wrapping_neg(),
                _ => 0,
            };
            if candidate == original {
                candidate = original + 1;
            }
            json!(candidate)
        }
        Ty::Bool => json!(!value.as_bool().unwrap_or(false)),
        Ty::Vec { elem } => {
            let mut items = value.as_array().cloned().unwrap_or_default();
            match rng.below(4) {
                0 if !items.is_empty() => {
                    let at = rng.below(items.len());
                    items.remove(at);
                }
                1 if !items.is_empty() => {
                    let at = rng.below(items.len());
                    items[at] = perturb_value(elem, &items[at], rng);
                }
                2 if items.len() >= 2 => {
                    let a = rng.below(items.len());
                    let b = rng.below(items.len());
                    if a != b {
                        items.swap(a, b);
                    } else {
                        items.push(random_value(elem, rng));
                    }
                }
                _ => {
                    if items.len() < 6 {
                        items.push(random_value(elem, rng));
                    } else if !items.is_empty() {
                        let at = rng.below(items.len());
                        items[at] = perturb_value(elem, &items[at], rng);
                    }
                }
            }
            Value::Array(items)
        }
        Ty::Option { elem } => {
            if value.is_null() {
                random_value(elem, rng)
            } else if rng.chance(60) {
                Value::Null
            } else {
                perturb_value(elem, value, rng)
            }
        }
        Ty::Struct { fields, .. } => {
            let mut map = value.as_object().cloned().unwrap_or_default();
            if !fields.is_empty() {
                let field = &fields[rng.below(fields.len())];
                let old = map.get(&field.name).cloned().unwrap_or(Value::Null);
                map.insert(field.name.clone(), perturb_value(&field.ty, &old, rng));
            }
            Value::Object(map)
        }
        Ty::Enum { variants, .. } => {
            let current = value.as_str().unwrap_or("");
            if variants.len() <= 1 {
                return Value::from(current);
            }
            let index = variants.iter().position(|v| v.wire == current).unwrap_or(0);
            let next = (index + 1) % variants.len();
            Value::from(variants[next].wire.clone())
        }
    }
}

/// Fresh argument lists for one function: alternating random inputs and
/// one-step perturbations of recorded arguments, never equal to a recorded
/// input. Zero-parameter functions have no fresh input once `[]` is recorded.
pub fn fresh_inputs(
    function: &Function,
    recorded_inputs: &[Vec<Value>],
    seed: u64,
    count: usize,
) -> Vec<Vec<Value>> {
    if function.params.is_empty() {
        return Vec::new();
    }
    let mut rng = Rng::new(seed_for(seed, &function.name));
    let recorded_keys: HashSet<String> = recorded_inputs
        .iter()
        .map(|args| serde_json::to_string(args).unwrap_or_default())
        .collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    let mut attempts = 0usize;
    let max_attempts = count.max(1) * 20;
    while out.len() < count && attempts < max_attempts {
        attempts += 1;
        let mut args: Vec<Value> = if !recorded_inputs.is_empty() && attempts.is_multiple_of(2) {
            let base = &recorded_inputs[rng.below(recorded_inputs.len())];
            let at = rng.below(function.params.len());
            let mut args = base.clone();
            args[at] = perturb_value(&function.params[at].ty, &args[at], &mut rng);
            args
        } else {
            function
                .params
                .iter()
                .map(|p| random_value(&p.ty, &mut rng))
                .collect()
        };
        // A perturbation can collide with a recorded row; fall back to random.
        let key = serde_json::to_string(&args).unwrap_or_default();
        if recorded_keys.contains(&key) || seen.contains(&key) {
            args = function
                .params
                .iter()
                .map(|p| random_value(&p.ty, &mut rng))
                .collect();
        }
        let key = serde_json::to_string(&args).unwrap_or_default();
        if recorded_keys.contains(&key) || !seen.insert(key) {
            continue;
        }
        out.push(args);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unit::bloodport::Param;
    use crate::unit::types::{Field, Variant};

    fn f(params: Vec<(&str, Ty)>, ret: Ty) -> Function {
        Function {
            name: "f".into(),
            params: params
                .into_iter()
                .map(|(name, ty)| Param {
                    name: name.into(),
                    ty,
                })
                .collect(),
            ret: Some(ret),
        }
    }

    #[test]
    fn fresh_inputs_are_deterministic_typed_and_unseen() {
        let function = f(vec![("text", Ty::Str), ("n", Ty::F64)], Ty::Str);
        let recorded = vec![
            vec![json!("hello"), json!(1.0)],
            vec![json!(""), json!(0.0)],
        ];
        let a = fresh_inputs(&function, &recorded, 7, 12);
        let b = fresh_inputs(&function, &recorded, 7, 12);
        assert_eq!(a, b, "same seed must give the same inputs");
        assert_eq!(a.len(), 12);
        for args in &a {
            assert_eq!(args.len(), 2);
            assert!(function.params[0].ty.matches(&args[0]));
            assert!(function.params[1].ty.matches(&args[1]));
            assert!(
                !recorded.contains(args),
                "recorded row leaked into fresh inputs"
            );
        }
        let c = fresh_inputs(&function, &recorded, 8, 12);
        assert_ne!(a, c, "a different seed gives different inputs");
    }

    #[test]
    fn perturbations_change_the_value_and_keep_the_type() {
        let mut rng = Rng::new(42);
        let cases: Vec<(Ty, Value)> = vec![
            (Ty::Str, json!("Hello World")),
            (Ty::Str, json!("")),
            (Ty::F64, json!(2.0)),
            (Ty::F64, json!(0.0)),
            (Ty::I64, json!(3)),
            (Ty::I64, json!(0)),
            (Ty::Bool, json!(true)),
            (Ty::vec(Ty::Str), json!(["a", "b"])),
            (Ty::vec(Ty::Str), json!([])),
            (Ty::opt(Ty::I64), Value::Null),
            (Ty::opt(Ty::I64), json!(5)),
            (
                Ty::Struct {
                    name: "U".into(),
                    fields: vec![Field {
                        name: "id".into(),
                        ty: Ty::F64,
                    }],
                },
                json!({"id": 1.0}),
            ),
            (
                Ty::Enum {
                    name: "M".into(),
                    variants: vec![
                        Variant {
                            wire: "a".into(),
                            name: "A".into(),
                        },
                        Variant {
                            wire: "b".into(),
                            name: "B".into(),
                        },
                    ],
                },
                json!("a"),
            ),
        ];
        for (ty, value) in &cases {
            for _ in 0..10 {
                let changed = perturb_value(ty, value, &mut rng);
                assert!(ty.matches(&changed), "{changed} is not {ty:?}");
                assert_ne!(&changed, value, "perturbation of {value} did not change it");
            }
        }
    }

    #[test]
    fn random_values_match_their_types_and_zero_arg_functions_have_no_fresh_input() {
        let mut rng = Rng::new(99);
        let tys = vec![
            Ty::Str,
            Ty::F64,
            Ty::I64,
            Ty::Bool,
            Ty::vec(Ty::F64),
            Ty::opt(Ty::Str),
            Ty::Enum {
                name: "M".into(),
                variants: vec![Variant {
                    wire: "open".into(),
                    name: "Open".into(),
                }],
            },
            Ty::Struct {
                name: "U".into(),
                fields: vec![
                    Field {
                        name: "id".into(),
                        ty: Ty::F64,
                    },
                    Field {
                        name: "tags".into(),
                        ty: Ty::vec(Ty::Str),
                    },
                ],
            },
        ];
        for ty in &tys {
            for _ in 0..50 {
                let v = random_value(ty, &mut rng);
                assert!(ty.matches(&v), "{v} does not match {ty:?}");
            }
        }
        let no_args = f(vec![], Ty::Bool);
        assert!(fresh_inputs(&no_args, &[vec![]], 1, 8).is_empty());
    }
}
