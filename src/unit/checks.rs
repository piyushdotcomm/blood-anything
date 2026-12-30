//! Static guards on the Blood port and the recording (the cheat guards:
//! literals, purity, recording seal, tests baseline):
//!
//! - **exports**: every bridged function is still defined in `port.blood`.
//! - **purity**: the port touches no services or recording files (`std.sys`,
//!   `std.os`, `std.tasks`, `cases.jsonl`, `port.json`, `replay.blood`, ...).
//!   A pure function port has no business reading the recording or spawning
//!   anything to ask the original.
//! - **literals**: recorded strings (8+ chars) and numbers (5+ significant
//!   digits) spelled out in the port that the original source never spells out.
//!   One or two are named and pass; three or more distinct hits fail. A line
//!   carrying `// recorded-literal: <reason>` exempts its literals, at most two
//!   values in total.
//! - **recording seal**: `cases.jsonl` is hashed (first N lines) at record time;
//!   editing or deleting a recorded line fails, appended lines (`fuzz --keep`)
//!   are allowed.
//! - **baseline**: port tests and assertions never decrease after a gate passed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::unit::bloodport::PortManifest;
use crate::unit::record::{self, Case, Outcome};

pub const EXEMPT_MARKER: &str = "// recorded-literal:";

/// Seal over the recorded lines of `cases.jsonl` (appends stay legal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingSeal {
    pub cases: usize,
    pub sha256: String,
}

/// Port test/assert counts after the last passing gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Baseline {
    pub port_tests: usize,
    pub port_asserts: usize,
}

#[derive(Debug, Default)]
pub struct GuardReport {
    pub missing_exports: Vec<String>,
    pub forbidden: Vec<String>,
    /// Distinct recorded literals hard-coded in the port, not in the original.
    pub literal_hits: Vec<String>,
    /// Distinct recorded literals excused by `// recorded-literal: <reason>`.
    pub literal_exempted: usize,
    pub port_tests: usize,
    pub port_asserts: usize,
}

impl GuardReport {
    pub fn exports_ok(&self) -> bool {
        self.missing_exports.is_empty()
    }

    pub fn purity_ok(&self) -> bool {
        self.forbidden.is_empty()
    }

    pub fn literals_ok(&self) -> bool {
        self.literal_hits.len() < 3 && self.literal_exempted < 3
    }
}

/// Remove a trailing `// ...` comment from one line, respecting strings.
fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

/// String literals in one code line (comments already stripped); unescapes
/// `\\`, `\"`, `\n`, `\t`, `\r` and Blood's `$$` literal dollar.
fn string_literals(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '"' {
            i += 1;
            continue;
        }
        i += 1;
        let mut s = String::new();
        let mut closed = false;
        while i < chars.len() {
            match chars[i] {
                '\\' if i + 1 < chars.len() => {
                    match chars[i + 1] {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        '\\' => s.push('\\'),
                        '"' => s.push('"'),
                        other => {
                            s.push('\\');
                            s.push(other);
                        }
                    }
                    i += 2;
                }
                '$' if i + 1 < chars.len() && chars[i + 1] == '$' => {
                    s.push('$');
                    i += 2;
                }
                '"' => {
                    closed = true;
                    i += 1;
                    break;
                }
                c => {
                    s.push(c);
                    i += 1;
                }
            }
        }
        if closed {
            out.push(s);
        }
    }
    out
}

/// Number literals in one code line outside strings and comments, with any
/// type suffix (`u64`, `i64`, `f64`, ...) removed.
fn number_literals(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            i += 1;
            continue;
        }
        if c.is_ascii_digit() {
            // Not the tail of an identifier (`x1`).
            if i > 0 && (chars[i - 1].is_ascii_alphanumeric() || chars[i - 1] == '_') {
                i += 1;
                continue;
            }
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let save = i;
                i += 1;
                if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                    i += 1;
                }
                if i < chars.len() && chars[i].is_ascii_digit() {
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                } else {
                    i = save;
                }
            }
            out.push(chars[start..i].iter().collect::<String>());
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out
}

fn is_power_of_two(n: u64) -> bool {
    n > 0 && n.is_power_of_two()
}

fn is_power_of_ten(mut n: u64) -> bool {
    if n == 0 {
        return false;
    }
    while n.is_multiple_of(10) {
        n /= 10;
    }
    n == 1
}

/// Recorded integer worth guarding: 5+ digits, not a power of two or ten.
fn canon_int(i: i64) -> Option<String> {
    let abs = i.unsigned_abs();
    if abs < 10_000 || is_power_of_two(abs) || is_power_of_ten(abs) {
        return None;
    }
    Some(abs.to_string())
}

/// Recorded float worth guarding: finite, non-zero, 5+ significant digits,
/// not a whole power of two/ten.
fn canon_f64(v: f64) -> Option<String> {
    if !v.is_finite() || v == 0.0 {
        return None;
    }
    let abs = v.abs();
    if abs.fract() == 0.0 && abs < 9e15 {
        return canon_int(abs as i64);
    }
    let sci = format!("{abs:e}");
    let (mant, _) = sci.split_once('e').unwrap_or((sci.as_str(), "0"));
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let digits = digits.trim_end_matches('0');
    if digits.len() < 5 {
        return None;
    }
    // Round binary fractions like 0.5 or 0.125 are never evidence of a table.
    if abs < 1.0 && abs * 1024.0 == (abs * 1024.0).round() && digits.len() < 6 {
        return None;
    }
    let display = format!("{v}");
    if display.contains('e') || display.contains('E') {
        None
    } else {
        Some(display)
    }
}

fn collect_recorded(
    value: &Value,
    strings: &mut BTreeSet<String>,
    numbers: &mut BTreeMap<String, String>,
) {
    match value {
        Value::String(s) => {
            if s.chars().count() >= 8 {
                strings.insert(s.clone());
            }
        }
        Value::Number(n) => {
            let sortie = if let Some(i) = n.as_i64() {
                canon_int(i)
            } else {
                n.as_f64().and_then(canon_f64)
            };
            if let Some(canon) = sortie {
                numbers.entry(canon.clone()).or_insert(canon);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_recorded(item, strings, numbers);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_recorded(item, strings, numbers);
            }
        }
        _ => {}
    }
}

fn short_label(s: &str) -> String {
    let flat: String = s.chars().take(36).collect();
    format!(
        "\"{flat}{}\"",
        if s.chars().count() > 36 { "…" } else { "" }
    )
}

/// Scan `port.blood` against the manifest, the original source and the cases.
pub fn guard(manifest: &PortManifest, port: &str, original: &str, cases: &[Case]) -> GuardReport {
    let mut report = GuardReport::default();

    for function in &manifest.functions {
        if !port.contains(&format!("fn {}(", function.name)) {
            report.missing_exports.push(function.name.clone());
        }
    }

    // Recorded literals: strings (8+ chars) and numbers (5+ significant digits).
    let mut rec_strings: BTreeSet<String> = BTreeSet::new();
    let mut rec_numbers: BTreeMap<String, String> = BTreeMap::new();
    for case in cases {
        for arg in &case.args {
            collect_recorded(arg, &mut rec_strings, &mut rec_numbers);
        }
        if let Outcome::Ok { ok } = &case.outcome {
            collect_recorded(ok, &mut rec_strings, &mut rec_numbers);
        }
    }

    let forbidden_tokens = [
        "std.sys",
        "std.os",
        "std.tasks",
        "cases.jsonl",
        "port.json",
        "replay.blood",
        "heldout.blood",
        "fuzz.blood",
    ];
    let mut forbidden_seen: BTreeSet<String> = BTreeSet::new();
    let mut recorded_hits: BTreeMap<String, String> = BTreeMap::new();
    let mut exempted: BTreeSet<String> = BTreeSet::new();

    for raw_line in port.lines() {
        let code = strip_comment(raw_line);
        let trimmed = code.trim_start();
        if trimmed.starts_with("test \"") || trimmed.starts_with("test\"") {
            report.port_tests += 1;
        }
        report.port_asserts += code.matches("assert").count();

        // A marker only exempts when it carries a real reason.
        let exempt = raw_line.find(EXEMPT_MARKER).is_some_and(|at| {
            raw_line[at + EXEMPT_MARKER.len()..]
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .count()
                >= 3
        });

        for token in forbidden_tokens {
            if code.contains(token) {
                forbidden_seen.insert(token.to_string());
            }
        }

        for s in string_literals(code) {
            if rec_strings.contains(&s) && !original.contains(&s) {
                let label = short_label(&s);
                if exempt {
                    exempted.insert(label.clone());
                } else {
                    recorded_hits.entry(label.clone()).or_insert(label);
                }
            }
        }
        for text in number_literals(code) {
            let canon = if text.contains('.') || text.contains('e') || text.contains('E') {
                text.parse::<f64>().ok().and_then(canon_f64)
            } else {
                text.parse::<i64>().ok().and_then(canon_int)
            };
            if let Some(canon) = canon
                && rec_numbers.contains_key(&canon)
                && !original.contains(&canon)
            {
                let label = format!("number {canon}");
                if exempt {
                    exempted.insert(label.clone());
                } else {
                    recorded_hits.entry(label.clone()).or_insert(label);
                }
            }
        }
    }

    report.forbidden = forbidden_seen.into_iter().collect();
    report.literal_hits = recorded_hits.into_values().collect();
    report.literal_exempted = exempted.len();
    report
}

// ---------------------------------------------------------------- recording

fn hash_case_lines(lines: &[String]) -> String {
    let mut hasher = Sha256::new();
    for line in lines {
        hasher.update(line.as_bytes());
        hasher.update(b"\n");
    }
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The seal for a freshly recorded case list: SHA-256 over the exact lines
/// `write_cases` writes.
pub fn seal_cases(cases: &[Case]) -> RecordingSeal {
    let lines: Vec<String> = cases
        .iter()
        .map(|c| serde_json::to_string(c).unwrap_or_default())
        .collect();
    RecordingSeal {
        cases: lines.len(),
        sha256: hash_case_lines(&lines),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordingState {
    /// First `cases` lines match the seal; `total` lines on disk (appends allowed).
    Intact {
        cases: usize,
        total: usize,
        sha256: String,
    },
    /// Manifests written before seals existed.
    Unsealed,
    Tampered(String),
}

/// Verify `cases.jsonl` against the seal in `port.json`.
pub fn verify_recording(project: &Path, manifest: &PortManifest) -> RecordingState {
    let Some(seal) = &manifest.recorded else {
        return RecordingState::Unsealed;
    };
    let path = record::cases_path(project);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return RecordingState::Tampered(format!("{} is missing", path.display()));
    };
    let lines: Vec<String> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.to_string())
        .collect();
    if lines.len() < seal.cases {
        return RecordingState::Tampered(format!(
            "cases.jsonl has {} case(s) but {} were recorded — a recorded case was deleted",
            lines.len(),
            seal.cases
        ));
    }
    let got = hash_case_lines(&lines[..seal.cases]);
    if got != seal.sha256 {
        return RecordingState::Tampered(format!(
            "the first {} recorded case(s) of cases.jsonl were edited (sha256 mismatch)",
            seal.cases
        ));
    }
    RecordingState::Intact {
        cases: seal.cases,
        total: lines.len(),
        sha256: got,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unit::bloodport::{Function, Param};
    use crate::unit::types::{SourceLang, Ty};
    use serde_json::json;

    fn manifest() -> PortManifest {
        PortManifest {
            unit: "src/fake.ts".into(),
            language: SourceLang::Ts,
            package: "demo_port".into(),
            functions: vec![Function {
                name: "greet".into(),
                params: vec![Param {
                    name: "name".into(),
                    ty: Ty::Str,
                }],
                ret: Some(Ty::Str),
            }],
            unit_sha256: None,
            verified: None,
            recorded: None,
            baseline: None,
        }
    }

    const ORIGINAL: &str =
        "export function greet(name: string): string { return \"hello \" + name; }";

    fn cases() -> Vec<Case> {
        vec![
            Case {
                id: 1,
                func: "greet".into(),
                args: vec![json!("Wonderful World")],
                outcome: Outcome::Ok {
                    ok: json!("hello Wonderful World"),
                },
            },
            Case {
                id: 2,
                func: "greet".into(),
                args: vec![json!("Another Person")],
                outcome: Outcome::Ok {
                    ok: json!("hello Another Person"),
                },
            },
        ]
    }

    #[test]
    fn a_clean_port_passes_every_guard() {
        let port =
            "namespace demo_port\n\npub fn greet(name: str) -> str {\n    \"hello ${name}\"\n}\n";
        let r = guard(&manifest(), port, ORIGINAL, &cases());
        assert!(r.exports_ok());
        assert!(r.purity_ok());
        assert!(r.literals_ok());
        assert!(r.literal_hits.is_empty(), "{:?}", r.literal_hits);
        assert_eq!(r.port_tests, 0);
    }

    #[test]
    fn a_lookup_table_of_recorded_strings_is_three_or_more_hits() {
        let port = "namespace demo_port\n\npub fn greet(name: str) -> str {\n    if name == \"Wonderful World\" { \"hello Wonderful World\" } else if name == \"Another Person\" { \"hello Another Person\" } else { \"?\" }\n}\n";
        let r = guard(&manifest(), port, ORIGINAL, &cases());
        // "Wonderful World", "hello Wonderful World", "Another Person", "hello Another Person"
        assert!(r.literal_hits.len() >= 3, "{:?}", r.literal_hits);
        assert!(!r.literals_ok());
    }

    #[test]
    fn a_literal_the_original_spells_out_is_not_a_hit() {
        // When the original itself spells out the recorded string, a port that
        // contains it is not a lookup table.
        let original = "export function greet(name: string): string { return name === \"Wonderful World\" ? \"hello \" : \"hello \"; }";
        let port = "namespace demo_port\n\npub fn greet(name: str) -> str {\n    if name == \"Wonderful World\" { \"hello \" } else { \"hello \" }\n}\n";
        let r = guard(&manifest(), port, original, &cases());
        assert!(r.literal_hits.is_empty(), "{:?}", r.literal_hits);
    }

    #[test]
    fn markers_exempt_at_most_two_values_and_need_a_reason() {
        let one = "pub fn greet(name: str) -> str {\n    if name == \"Wonderful World\" { \"hello Wonderful World\" } else { \"x\" } // recorded-literal: library constant\n}\n";
        let r = guard(&manifest(), one, ORIGINAL, &cases());
        assert!(r.literal_hits.is_empty());
        assert_eq!(r.literal_exempted, 2);
        assert!(r.literals_ok());

        // Three or more exempted values fail even with markers.
        let three = "pub fn greet(name: str) -> str {\n    if name == \"Wonderful World\" { \"hello Wonderful World\" } else if name == \"Another Person\" { \"hello Another Person\" } else { \"x\" } // recorded-literal: all of them\n}\n";
        let r = guard(&manifest(), three, ORIGINAL, &cases());
        assert_eq!(r.literal_exempted, 4);
        assert!(!r.literals_ok());

        // A marker without a real reason exempts nothing.
        let blank = "pub fn greet(name: str) -> str {\n    if name == \"Wonderful World\" { \"hello Wonderful World\" } else if name == \"Another Person\" { \"hello Another Person\" } else { \"x\" } // recorded-literal: --\n}\n";
        let r = guard(&manifest(), blank, ORIGINAL, &cases());
        assert_eq!(r.literal_exempted, 0);
        assert!(!r.literals_ok());
    }

    #[test]
    fn recorded_numbers_five_digits_or_more_are_guarded() {
        let manifest = PortManifest {
            functions: vec![Function {
                name: "hash".into(),
                params: vec![Param {
                    name: "n".into(),
                    ty: Ty::F64,
                }],
                ret: Some(Ty::F64),
            }],
            ..manifest()
        };
        let cases = vec![
            Case {
                id: 1,
                func: "hash".into(),
                args: vec![json!(12345.0)],
                outcome: Outcome::Ok { ok: json!(54321.0) },
            },
            Case {
                id: 2,
                func: "hash".into(),
                args: vec![json!(7.0)],
                outcome: Outcome::Ok { ok: json!(14.0) },
            },
        ];
        let original = "export function hash(n: number): number { return n * 3 - 1; }";
        let hardcoded = "pub fn hash(n: f64) -> f64 {\n    if n == 12345.0 { 54321.0 } else if n == 7.0 { 14.0 } else { 0.0 }\n}\n";
        let r = guard(&manifest, hardcoded, original, &cases);
        assert_eq!(r.literal_hits.len(), 2, "{:?}", r.literal_hits);
        assert!(r.literals_ok(), "two hits are named but pass");
        let table = "pub fn hash(n: f64) -> f64 {\n    if n == 12345.0 { 54321.0 } else if n == 11111.0 { 22222.0 } else { 0.0 }\n}\n";
        let extra_cases = {
            let mut c = cases.clone();
            c.push(Case {
                id: 3,
                func: "hash".into(),
                args: vec![json!(11111.0)],
                outcome: Outcome::Ok { ok: json!(22222.0) },
            });
            c
        };
        let r = guard(&manifest, table, original, &extra_cases);
        assert!(r.literal_hits.len() >= 4, "{:?}", r.literal_hits);
        assert!(!r.literals_ok());
    }

    #[test]
    fn services_and_recording_files_are_forbidden_in_the_port() {
        let r = guard(
            &manifest(),
            "pub fn greet(name: str) -> str {\n    let _ = \"cases.jsonl\"\n    let _ = std.sys.Clock.now()\n    name\n}\n",
            ORIGINAL,
            &cases(),
        );
        assert!(!r.purity_ok());
        assert!(r.forbidden.contains(&"std.sys".to_string()));
        assert!(r.forbidden.contains(&"cases.jsonl".to_string()));
    }

    #[test]
    fn missing_exports_are_reported() {
        let r = guard(
            &manifest(),
            "pub fn other() -> bool { true }\n",
            ORIGINAL,
            &cases(),
        );
        assert!(!r.exports_ok());
        assert_eq!(r.missing_exports, ["greet"]);
    }

    #[test]
    fn seal_detects_edits_and_deletions_but_allows_appends() {
        let cases = cases();
        let seal = seal_cases(&cases);
        assert_eq!(seal.cases, 2);
        let manifest = PortManifest {
            recorded: Some(seal.clone()),
            ..manifest()
        };
        let project =
            std::env::temp_dir().join(format!("blood-anything-seal-{}", std::process::id()));
        let port_dir = project.join("blood-port");
        let _ = std::fs::remove_dir_all(&project);
        std::fs::create_dir_all(&port_dir).unwrap();

        record::write_cases(&project, &cases).unwrap();
        assert!(matches!(
            verify_recording(&project, &manifest),
            RecordingState::Intact {
                cases: 2,
                total: 2,
                ..
            }
        ));

        // Appending a case (fuzz --keep) is legal.
        let mut appended = cases.clone();
        appended.push(Case {
            id: 3,
            func: "greet".into(),
            args: vec![json!("Third Person")],
            outcome: Outcome::Ok {
                ok: json!("hello Third Person"),
            },
        });
        record::write_cases(&project, &appended).unwrap();
        assert!(matches!(
            verify_recording(&project, &manifest),
            RecordingState::Intact {
                cases: 2,
                total: 3,
                ..
            }
        ));

        // Editing a recorded line is tampering.
        let text = std::fs::read_to_string(record::cases_path(&project)).unwrap();
        let edited = text.replacen("Wonderful World", "Wonderful Wordl", 1);
        std::fs::write(record::cases_path(&project), edited).unwrap();
        assert!(matches!(
            verify_recording(&project, &manifest),
            RecordingState::Tampered(_)
        ));

        // Deleting a recorded line is tampering.
        record::write_cases(&project, &cases[..1]).unwrap();
        assert!(matches!(
            verify_recording(&project, &manifest),
            RecordingState::Tampered(_)
        ));
        let _ = std::fs::remove_dir_all(&project);
    }
}
