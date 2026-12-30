//! The shared type model. One `Ty` describes a value in every source language
//! and in the Blood port; input generation, Blood type names, literals,
//! defaults and validation live here. Adding a source language means mapping
//! its annotations onto `Ty`, nothing else.
//!
//! Verified against Blood 0.0.28: `["a"]` coerces to `Vec<str>`, `[]` to an
//! empty vector, `.Some(x)`/`.None` and `.EnumVariant` work as arguments and in
//! `==`, and structs with `@derive(Eq, Show)` compare with `==`.

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The source language a unit is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceLang {
    #[default]
    Ts,
    Python,
    Rust,
    Java,
    C,
    Go,
    Ruby,
    Php,
    Csharp,
    Kotlin,
    Powershell,
    Swift,
}

impl SourceLang {
    pub fn label(self) -> &'static str {
        match self {
            SourceLang::Ts => "TypeScript/JavaScript",
            SourceLang::Python => "Python",
            SourceLang::Rust => "Rust",
            SourceLang::Java => "Java",
            SourceLang::C => "C",
            SourceLang::Go => "Go",
            SourceLang::Ruby => "Ruby",
            SourceLang::Php => "PHP",
            SourceLang::Csharp => "C#",
            SourceLang::Kotlin => "Kotlin",
            SourceLang::Powershell => "PowerShell",
            SourceLang::Swift => "Swift",
        }
    }

    pub fn from_extension(path: &std::path::Path) -> Option<Self> {
        match path.extension().and_then(|e| e.to_str()) {
            Some("ts") | Some("js") | Some("mjs") | Some("cjs") => Some(SourceLang::Ts),
            Some("py") => Some(SourceLang::Python),
            Some("rs") => Some(SourceLang::Rust),
            Some("java") => Some(SourceLang::Java),
            Some("c") => Some(SourceLang::C),
            Some("go") => Some(SourceLang::Go),
            Some("rb") => Some(SourceLang::Ruby),
            Some("php") => Some(SourceLang::Php),
            Some("cs") => Some(SourceLang::Csharp),
            Some("kt") => Some(SourceLang::Kotlin),
            Some("ps1") | Some("psm1") => Some(SourceLang::Powershell),
            Some("swift") => Some(SourceLang::Swift),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub ty: Ty,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variant {
    /// The value in the source language, e.g. `"open"`.
    pub wire: String,
    /// The Blood enum variant, e.g. `Open`.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Ty {
    Str,
    F64,
    Bool,
    I64,
    Vec {
        elem: Box<Ty>,
    },
    Option {
        elem: Box<Ty>,
    },
    Struct {
        name: String,
        fields: Vec<Field>,
    },
    Enum {
        name: String,
        variants: Vec<Variant>,
    },
}

/// `snake_case`, `kebab-case` and `camelCase` words -> `PascalCase` Blood
/// identifier (`addPoint` -> `AddPoint`, `in progress` -> `InProgress`).
pub fn pascal_case(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            continue;
        }
        if !current.is_empty() && c.is_ascii_uppercase() {
            let prev = chars[i - 1];
            if prev.is_ascii_lowercase() || prev.is_ascii_digit() {
                words.push(std::mem::take(&mut current));
            }
        }
        current.push(c);
    }
    if !current.is_empty() {
        words.push(current);
    }
    let mut out = String::new();
    for word in words {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars.map(|c| c.to_ascii_lowercase()));
        }
    }
    if out.is_empty() {
        out.push_str("Value");
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, 'V');
    }
    out
}

/// The Blood variant name for a wire value (`"in progress"` -> `InProgress`).
pub fn variant_name(wire: &str) -> String {
    pascal_case(wire)
}

impl Ty {
    pub fn vec(elem: Ty) -> Ty {
        Ty::Vec {
            elem: Box::new(elem),
        }
    }

    pub fn opt(elem: Ty) -> Ty {
        Ty::Option {
            elem: Box::new(elem),
        }
    }

    /// The Blood type name for this type.
    pub fn blood(&self) -> String {
        match self {
            Ty::Str => "str".to_string(),
            Ty::F64 => "f64".to_string(),
            Ty::Bool => "bool".to_string(),
            Ty::I64 => "i64".to_string(),
            Ty::Vec { elem } => format!("Vec<{}>", elem.blood()),
            Ty::Option { elem } => format!("Option<{}>", elem.blood()),
            Ty::Struct { name, .. } | Ty::Enum { name, .. } => name.clone(),
        }
    }

    /// Does a recorded JSON value have this type?
    pub fn matches(&self, value: &Value) -> bool {
        match self {
            Ty::Str => value.is_string(),
            Ty::F64 => value.as_f64().is_some_and(f64::is_finite),
            Ty::I64 => value.is_i64(),
            Ty::Bool => value.is_boolean(),
            Ty::Vec { elem } => value
                .as_array()
                .is_some_and(|items| items.iter().all(|v| elem.matches(v))),
            Ty::Option { elem } => value.is_null() || elem.matches(value),
            Ty::Struct { fields, .. } => {
                let Some(map) = value.as_object() else {
                    return false;
                };
                fields
                    .iter()
                    .all(|f| map.get(&f.name).is_some_and(|v| f.ty.matches(v)))
            }
            Ty::Enum { variants, .. } => value
                .as_str()
                .is_some_and(|s| variants.iter().any(|v| v.wire == s)),
        }
    }

    /// Inputs worth asking the original about, at most `max` of them. `max`
    /// bounds container samples so a product of parameters stays reasonable.
    pub fn samples(&self) -> Vec<Value> {
        match self {
            Ty::Str => STRINGS.iter().map(|s| Value::from(*s)).collect(),
            Ty::F64 => FLOATS.iter().map(|v| json!(v)).collect(),
            Ty::I64 => INTS.iter().map(|v| json!(v)).collect(),
            Ty::Bool => vec![json!(true), json!(false)],
            Ty::Vec { elem } => {
                let inner = elem.limited(6);
                let at = |i: usize| inner.get(i % inner.len()).cloned().unwrap_or(Value::Null);
                let mut out = vec![json!([])];
                for pattern in [vec![0usize], vec![1], vec![0, 1], vec![0, 0], vec![2, 4, 0]] {
                    out.push(Value::Array(pattern.into_iter().map(at).collect()));
                }
                out
            }
            Ty::Option { elem } => {
                let inner = elem.limited(3);
                let mut out = vec![Value::Null];
                out.extend(inner);
                out
            }
            Ty::Struct { fields, .. } => {
                if fields.is_empty() {
                    return vec![json!({})];
                }
                let per_field: Vec<Vec<Value>> = fields
                    .iter()
                    .map(|f| {
                        let s = f.ty.samples();
                        if s.is_empty() { vec![Value::Null] } else { s }
                    })
                    .collect();
                let total: usize = per_field.iter().map(|v| v.len()).product();
                let cap = 8usize;
                let mut combos: Vec<Vec<Value>> = Vec::new();
                if total <= cap {
                    let mut idx = vec![0usize; per_field.len()];
                    loop {
                        combos.push(
                            idx.iter()
                                .enumerate()
                                .map(|(i, &k)| per_field[i][k].clone())
                                .collect(),
                        );
                        let mut carry = true;
                        for i in (0..per_field.len()).rev() {
                            if carry {
                                idx[i] += 1;
                                if idx[i] == per_field[i].len() {
                                    idx[i] = 0;
                                } else {
                                    carry = false;
                                }
                            }
                        }
                        if carry {
                            break;
                        }
                    }
                } else {
                    let stride = total as f64 / cap as f64;
                    for k in 0..cap {
                        let mut flat = ((k as f64) * stride).floor() as usize;
                        let mut args = Vec::with_capacity(per_field.len());
                        for values in per_field.iter().rev() {
                            args.push(values[flat % values.len()].clone());
                            flat /= values.len();
                        }
                        args.reverse();
                        combos.push(args);
                    }
                }
                combos
                    .into_iter()
                    .map(|values| {
                        let mut map = serde_json::Map::new();
                        for (field, value) in fields.iter().zip(values) {
                            map.insert(field.name.clone(), value);
                        }
                        Value::Object(map)
                    })
                    .collect()
            }
            Ty::Enum { variants, .. } => variants
                .iter()
                .map(|v| Value::from(v.wire.clone()))
                .collect(),
        }
    }

    /// Samples trimmed to at most `max`, used inside containers.
    fn limited(&self, max: usize) -> Vec<Value> {
        let s = self.samples();
        if s.len() > max {
            s.into_iter().take(max).collect()
        } else {
            s
        }
    }

    /// A Blood expression evaluating to this value.
    pub fn lit(&self, value: &Value) -> Result<String> {
        match self {
            Ty::Str => value
                .as_str()
                .map(lit_str)
                .ok_or_else(|| anyhow!("expected a string, found {value}")),
            Ty::F64 => value
                .as_f64()
                .map(lit_f64)
                .ok_or_else(|| anyhow!("expected a number, found {value}")),
            Ty::I64 => value
                .as_i64()
                .map(|n| format!("{n}i64"))
                .ok_or_else(|| anyhow!("expected an integer, found {value}")),
            Ty::Bool => value
                .as_bool()
                .map(|b| b.to_string())
                .ok_or_else(|| anyhow!("expected a boolean, found {value}")),
            Ty::Vec { elem } => {
                let items = value
                    .as_array()
                    .ok_or_else(|| anyhow!("expected an array, found {value}"))?;
                let mut parts = Vec::with_capacity(items.len());
                for item in items {
                    parts.push(elem.lit(item)?);
                }
                Ok(format!("[{}]", parts.join(", ")))
            }
            Ty::Option { elem } => {
                if value.is_null() {
                    Ok(".None".to_string())
                } else {
                    Ok(format!(".Some({})", elem.lit(value)?))
                }
            }
            Ty::Struct { name, fields } => {
                let map = value
                    .as_object()
                    .ok_or_else(|| anyhow!("expected an object, found {value}"))?;
                let mut parts = Vec::with_capacity(fields.len());
                for field in fields {
                    let v = map
                        .get(&field.name)
                        .ok_or_else(|| anyhow!("missing field `{}` in {value}", field.name))?;
                    parts.push(format!("{}: {}", field.name, field.ty.lit(v)?));
                }
                Ok(format!("{name} {{ {} }}", parts.join(", ")))
            }
            Ty::Enum { variants, .. } => {
                let wire = value
                    .as_str()
                    .ok_or_else(|| anyhow!("expected a string, found {value}"))?;
                let variant = variants
                    .iter()
                    .find(|v| v.wire == wire)
                    .ok_or_else(|| anyhow!("{wire:?} is not a variant of this enum"))?;
                Ok(format!(".{}", variant.name))
            }
        }
    }

    /// A Blood expression of this type used as a `TODO(bridge)` stub body.
    pub fn default_lit(&self) -> String {
        match self {
            Ty::Str => "\"\"".to_string(),
            Ty::F64 => "0.0".to_string(),
            Ty::I64 => "0i64".to_string(),
            Ty::Bool => "false".to_string(),
            Ty::Vec { .. } => "[]".to_string(),
            Ty::Option { .. } => ".None".to_string(),
            Ty::Struct { name, fields } => {
                let parts: Vec<String> = fields
                    .iter()
                    .map(|f| format!("{}: {}", f.name, f.ty.default_lit()))
                    .collect();
                format!("{name} {{ {} }}", parts.join(", "))
            }
            Ty::Enum { variants, .. } => match variants.first() {
                Some(v) => format!(".{}", v.name),
                None => "unreachable!()".to_string(),
            },
        }
    }
}

/// Deterministic inputs for a function: the cartesian product of each
/// parameter's samples, or 64 evenly spread combinations when larger.
pub fn generate_inputs(params: &[Ty]) -> Vec<Vec<Value>> {
    const CAP: usize = 64;
    let per_param: Vec<Vec<Value>> = params
        .iter()
        .map(|ty| {
            let s = ty.samples();
            if s.is_empty() { vec![Value::Null] } else { s }
        })
        .collect();
    if per_param.is_empty() {
        return vec![vec![]];
    }
    let total: usize = per_param.iter().map(|v| v.len()).product();
    let mut combos = Vec::new();
    if total <= CAP {
        let mut idx = vec![0usize; per_param.len()];
        loop {
            combos.push(
                idx.iter()
                    .enumerate()
                    .map(|(p, &i)| per_param[p][i].clone())
                    .collect(),
            );
            let mut carry = true;
            for p in (0..per_param.len()).rev() {
                if carry {
                    idx[p] += 1;
                    if idx[p] == per_param[p].len() {
                        idx[p] = 0;
                    } else {
                        carry = false;
                    }
                }
            }
            if carry {
                break;
            }
        }
    } else {
        let stride = total as f64 / CAP as f64;
        for k in 0..CAP {
            let mut flat = (((k as f64) * stride).floor() as usize) % total;
            let mut args = Vec::with_capacity(per_param.len());
            for values in per_param.iter().rev() {
                args.push(values[flat % values.len()].clone());
                flat /= values.len();
            }
            args.reverse();
            if !combos.contains(&args) {
                combos.push(args);
            }
        }
    }
    combos
}

/// Strings shared by every source language. They cover trimming, case folding
/// (including non-ASCII `CAFÉ`/`ÜBER Straße`, which catches ASCII-only case
/// folding in a port), separators, numbers-as-text, an embedded quote and `$`
/// (literal escaping), newlines/tabs/backslashes, emoji and whitespace edges.
pub const STRINGS: &[&str] = &[
    "",
    "a",
    "hello",
    "Hello World",
    "  padded  ",
    "a_b-c",
    "MiXeD 123",
    "café",
    "one two three",
    "---",
    "Mixed CASE  test",
    "quote \" $dollar",
    "42",
    "0",
    "-2.5",
    " 3.5 ",
    "line\nbreak",
    "tab\there",
    "back\\slash",
    "emoji 🚀 test",
    "price $5 ${total}",
    "CAFÉ",
    "ÜBER Straße",
];

pub const FLOATS: &[f64] = &[
    0.0, 1.0, -1.0, 2.0, 3.0, 7.0, 10.0, -4.0, 0.5, -1.5, 2.25, 100.0, 1000.0, -0.25,
];

pub const INTS: &[i64] = &[0, 1, -1, 2, 7, 10, -5, 42, 1000, 255, -100, 3];

/// A Blood string literal for `s`: escapes quotes, backslashes, whitespace and
/// doubles `$` (a literal dollar in Blood strings, where `$` starts interpolation).
pub fn lit_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("$$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A Blood float literal that evaluates to exactly `v`.
///
/// Blood 0.0.28's decimal literal parser mis-rounds long literals (16+
/// significant digits, e.g. `36.80000000000002` parses one ulp low), while
/// IEEE division/multiplication of exact operands and the runtime
/// `std.num.parse_f64` are correctly rounded (verified in WSL). So:
/// integral values print as `2.0`; decimals with at most 15 significant digits
/// print as-is (exact mantissa and power of ten inside 2^53); longer ones are
/// emitted as `m.0 / 10^k.0` (or `m.0 * 10^k.0`) when both operands are exact,
/// else as `(std.num.parse_f64("…") ?? 0.0)`.
pub fn lit_f64(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{v:.1}");
    }
    let sci = format!("{v:e}");
    let (mant, exp) = sci.split_once('e').unwrap_or((sci.as_str(), "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let negative = mant.starts_with('-');
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let sig = digits.len() as i32;
    let abs = v.abs();
    if sig <= 15 && (1e-4..1e15).contains(&abs) {
        return format!("{v}");
    }
    // value = digits × 10^p
    let p = exp - (sig - 1);
    let sign = if negative { "-" } else { "" };
    if sig <= 17
        && p.abs() <= 19
        && let Ok(m) = digits.parse::<u64>()
        && m > 0
        && m < (1u64 << 53)
    {
        let pow = 10u64.pow(p.unsigned_abs());
        if p == 0 {
            return format!("{sign}{m}.0");
        }
        if p > 0 {
            if let Some(prod) = m.checked_mul(pow)
                && prod < (1u64 << 53)
            {
                return format!("{sign}{prod}.0");
            }
            // Both operands are exact doubles; one multiply rounds correctly.
            return format!("({sign}{m}.0 * {pow}.0)");
        }
        return format!("({sign}{m}.0 / {pow}.0)");
    }
    format!("(std.num.parse_f64(\"{v}\") ?? 0.0)")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn user() -> Ty {
        Ty::Struct {
            name: "User".into(),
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
        }
    }

    fn mode() -> Ty {
        Ty::Enum {
            name: "Mode".into(),
            variants: vec![
                Variant {
                    wire: "open".into(),
                    name: "Open".into(),
                },
                Variant {
                    wire: "closed".into(),
                    name: "Closed".into(),
                },
            ],
        }
    }

    #[test]
    fn names_are_pascal_case_and_valid_blood_identifiers() {
        assert_eq!(pascal_case("addPoint"), "AddPoint");
        assert_eq!(pascal_case("make_user"), "MakeUser");
        assert_eq!(pascal_case("in progress"), "InProgress");
        assert_eq!(pascal_case("42"), "V42");
        assert_eq!(pascal_case("---"), "Value");
        assert_eq!(variant_name("open"), "Open");
        assert_eq!(variant_name("in progress"), "InProgress");
    }

    #[test]
    fn escapes_blood_string_literals() {
        assert_eq!(lit_str("plain"), "\"plain\"");
        assert_eq!(lit_str("a\"b"), "\"a\\\"b\"");
        assert_eq!(lit_str("$x ${y}"), "\"$$x $${y}\"");
        assert_eq!(lit_str("line\nbreak\there"), "\"line\\nbreak\\there\"");
        assert_eq!(lit_str("back\\slash"), "\"back\\\\slash\"");
        assert_eq!(lit_str("café 🚀"), "\"café 🚀\"");
    }

    #[test]
    fn formats_float_literals() {
        assert_eq!(lit_f64(0.0), "0.0");
        assert_eq!(lit_f64(-1.0), "-1.0");
        assert_eq!(lit_f64(2.25), "2.25");
        assert_eq!(lit_f64(-0.25), "-0.25");
        assert_eq!(lit_f64(1000.0), "1000.0");
        // 16+ significant digits: exact division instead of a long literal Blood
        // would mis-round.
        assert_eq!(
            lit_f64(18.40000000000001_f64 * 2.0),
            "(3680000000000002.0 / 100000000000000.0)"
        );
        assert_eq!(
            lit_f64(-18.40000000000001_f64 * 2.0),
            "(-3680000000000002.0 / 100000000000000.0)"
        );
        // Tiny values use an exact multiplication/division of small powers of ten.
        assert_eq!(lit_f64(1e-7), "(1.0 / 10000000.0)");
        // Huge values fall back to Blood's correctly rounded runtime parser.
        assert!(lit_f64(1e21).starts_with("(std.num.parse_f64(\""));
    }

    #[test]
    fn renders_rich_literals_and_defaults() {
        assert_eq!(user().default_lit(), "User { id: 0.0, tags: [] }");
        assert_eq!(
            user().lit(&json!({"id": 1.5, "tags": ["a"]})).unwrap(),
            "User { id: 1.5, tags: [\"a\"] }"
        );
        assert_eq!(mode().lit(&json!("closed")).unwrap(), ".Closed");
        assert!(mode().lit(&json!("nope")).is_err());
        assert_eq!(Ty::opt(Ty::I64).lit(&json!(null)).unwrap(), ".None");
        assert_eq!(Ty::opt(Ty::I64).lit(&json!(7)).unwrap(), ".Some(7i64)");
        assert_eq!(
            Ty::vec(Ty::F64).lit(&json!([1.5, 2.0])).unwrap(),
            "[1.5, 2.0]"
        );
        assert_eq!(Ty::vec(Ty::Str).default_lit(), "[]");
        assert_eq!(mode().default_lit(), ".Open");
        assert_eq!(Ty::I64.default_lit(), "0i64");
    }

    #[test]
    fn validation_matches_declared_types() {
        assert!(Ty::I64.matches(&json!(3)));
        assert!(!Ty::I64.matches(&json!(3.5)));
        assert!(Ty::F64.matches(&json!(3)));
        assert!(Ty::vec(Ty::Str).matches(&json!(["a", "b"])));
        assert!(!Ty::vec(Ty::Str).matches(&json!(["a", 1])));
        assert!(Ty::opt(Ty::Bool).matches(&json!(null)));
        assert!(Ty::opt(Ty::Bool).matches(&json!(true)));
        assert!(!Ty::opt(Ty::Bool).matches(&json!(3)));
        assert!(user().matches(&json!({"id": 1.0, "tags": []})));
        assert!(!user().matches(&json!({"id": "1", "tags": []})));
        assert!(mode().matches(&json!("open")));
        assert!(!mode().matches(&json!("Open")));
    }

    #[test]
    fn input_generation_covers_containers_and_caps() {
        let floats = generate_inputs(&[Ty::F64, Ty::F64, Ty::F64]);
        assert_eq!(floats.len(), 64);
        let mut unique = floats.clone();
        unique.sort_by_key(|v| format!("{v:?}"));
        unique.dedup();
        assert_eq!(unique.len(), 64);

        let strings = generate_inputs(&[Ty::Str]);
        assert_eq!(strings.len(), STRINGS.len());

        let vectors = generate_inputs(&[Ty::vec(Ty::Str)]);
        assert_eq!(vectors.len(), 6);
        assert!(vectors[0][0].as_array().unwrap().is_empty());
        assert!(vectors[1][0].as_array().unwrap().len() == 1);

        let options = generate_inputs(&[Ty::opt(Ty::I64)]);
        assert_eq!(options.len(), 4);
        assert!(options[0][0].is_null());

        assert_eq!(generate_inputs(&[mode()]).len(), 2);
        assert_eq!(generate_inputs(&[user()]).len(), 8);
        assert_eq!(generate_inputs(&[]), vec![Vec::<Value>::new()]);
    }
}
