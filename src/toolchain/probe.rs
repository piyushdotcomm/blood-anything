//! Dialect probe: compile a corpus of small Blood programs with a freshly
//! installed compiler and record which language constructs it still accepts.
//!
//! Blood is pre-alpha and breaks syntax and stdlib signatures between
//! releases (several releases a day). Rather than trusting hand-written
//! templates, every `update` re-learns the dialect from the compiler itself:
//! one tiny package per construct, `blood --json check`, one manifest per
//! version under `<root>/dialect/v<version>.json`. The code generator reads
//! that manifest, and a probe that newly fails is reported as drift.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::toolchain::runner::Runner;

pub const PACKAGE: &str = "Package {\n    name: \"probe\"\n    version: \"0.1.0\"\n}\n";

/// One construct the code generator relies on. Keep each program small enough
/// that a failure points at the construct, not at a pile of unrelated syntax.
pub const CORPUS: &[(&str, &str)] = &[
    (
        "fn_and_test",
        r#"namespace probe

pub fn add(a: u64, b: u64) -> u64 { a + b }

test "probe adds" {
    assert add(2, 3) == 5
}
"#,
    ),
    (
        "struct_defaults_methods",
        r#"namespace probe

pub struct Line { sku: str, qty: u64 = 1 }

pub fn Line.total(l: Line) -> u64 { l.qty * 3u64 }

test "probe struct" {
    let l = Line { sku: "a" }
    assert l.total() == 3
}
"#,
    ),
    (
        "enum_match",
        r#"namespace probe

@derive(Copy, Eq, Show)
pub enum Status { Open, Paid { at: u64 } }

pub fn amount(s: Status) -> u64 {
    match s {
        .Open => 0u64,
        .Paid { at } => at,
    }
}

test "probe enum" {
    assert amount(.Paid { at: 7 }) == 7
    assert amount(.Open) == 0
}
"#,
    ),
    (
        "option_patterns",
        r#"namespace probe

pub fn value_or_zero(x: Option<u64>) -> u64 {
    if x is .Some(v) { v } else { 0 }
}

pub fn unwrap_or_zero(x: Option<u64>) -> u64 {
    let .Some(v) = x else { return 0 }
    v
}

test "probe option" {
    assert value_or_zero(.Some(4)) == 4
    assert value_or_zero(.None) == 0
    assert unwrap_or_zero(.Some(9)) == 9
}
"#,
    ),
    (
        "fails_and_catch",
        r#"namespace probe

@derive(Copy, Show)
pub struct TooBig { n: u64 }

pub fn checked(n: u64) -> u64 fails { TooBig } {
    if n > 100 { fail TooBig { n } } else { n }
}

pub fn with_default(n: u64) -> u64 {
    checked(n) ?? 7
}

pub fn clamped(n: u64) -> u64 {
    let a = try { checked(n)? } catch { TooBig { .. } => 100 }
    a
}

test "probe fails" {
    assert with_default(50) == 50
    assert with_default(500) == 7
    assert clamped(500) == 100
}
"#,
    ),
    (
        "needs_and_provide",
        r#"namespace probe

pub fn page_size() -> u64 needs { std.sys.Fs } {
    let text = std.sys.Fs.read_text("page_size.txt") ?? ""
    std.num.parse_u64(text.trim()) ?? 25
}

test "probe needs and provide" {
    provide { std.sys.MemFs } {
        std.sys.write_text("page_size.txt", "50\n")?
        assert page_size() == 50
    }
}
"#,
    ),
    (
        "provide_clock_fixed",
        r#"namespace probe

test "probe fixed clock" {
    provide { std.sys.Clock.Fixed } { assert std.sys.Clock.now() == 0 }
}
"#,
    ),
    (
        "string_interpolation",
        r#"namespace probe

pub fn greet(name: str, n: u64) -> str {
    "hello $name, next ${n + 1u64}"
}

test "probe interpolation" {
    assert greet("ada", 1) == "hello ada, next 2"
}
"#,
    ),
    (
        "loops_and_closures",
        r#"namespace probe

pub fn odd_sum(n: u64) -> u64 {
    let xs: Vec<u64> = Vec.filled(n, 1u64)
    let total: u64 = 0
    for x in (xs.filter { x => x % 2u64 == 1u64 }) { total += x }
    total
}

test "probe loops and closures" {
    assert odd_sum(4) == 4
}
"#,
    ),
    (
        "stateful_loop",
        r#"namespace probe

pub fn sum_to(n: u64) -> u64 {
    loop (i: u64 = 0, acc: u64 = 0) {
        if i > n { break acc }
        continue(i + 1, acc + i)
    }
}

test "probe stateful loop" {
    assert sum_to(10) == 55
}
"#,
    ),
    (
        "refinement_type",
        r#"namespace probe

pub type Percent = u64 where self <= 100

pub fn half(p: Percent) -> u64 { p / 2 }

test "probe refinement" {
    let p: Percent = 50
    assert half(p) == 25
}
"#,
    ),
    (
        "derives_eq_show",
        r#"namespace probe

@derive(Eq, Show)
pub struct User { id: i64, name: str }

test "probe derives" {
    let u = User { id: 1i64, name: "ada" }
    assert u == User { id: 1i64, name: "ada" }
}
"#,
    ),
    (
        "view_slice",
        r#"namespace probe

pub fn tail_len(s: str) -> u64 {
    let tail: view str = s[1..s.len()]
    tail.len()
}

test "probe views" {
    assert tail_len("abc") == 2
}
"#,
    ),
    (
        "tuple_match_guards",
        r#"namespace probe

pub fn diff(a: Option<u64>, b: Option<u64>) -> u64 {
    match (a, b) {
        (.Some(x), .Some(y)) if x > y => x - y,
        (.Some(x), .Some(y)) => y - x,
        _ => 0,
    }
}

test "probe tuple match" {
    assert diff(.Some(5), .Some(2)) == 3
    assert diff(.Some(2), .Some(5)) == 3
    assert diff(.None, .Some(5)) == 0
}
"#,
    ),
    (
        "property_test",
        r#"namespace probe

pub fn page_count(rows: u64) -> u64 { rows / 25 }

test "probe pages hold rows" (seed: u64, mut random: std.Tape) {
    let _ = seed
    let rows = random.pick(1000)
    assert page_count(rows) * 25 >= rows
}
"#,
    ),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConstructResult {
    pub name: String,
    pub ok: bool,
    /// The leading lines of each diagnostic, or the raw output when the
    /// compiler did not answer with JSON.
    pub diagnostics: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DialectManifest {
    pub version: String,
    pub commit: String,
    pub compiler: String,
    pub checked_at: String,
    pub passed: usize,
    pub total: usize,
    pub constructs: Vec<ConstructResult>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn first_lines(text: &str, max_lines: usize, max_chars: usize) -> String {
    let joined: Vec<&str> = text.lines().take(max_lines).collect();
    let mut s = joined.join(" | ");
    if s.chars().count() > max_chars {
        s = s.chars().take(max_chars).collect::<String>() + "...";
    }
    s
}

fn check_construct(
    runner: &Runner,
    root: &Path,
    work_dir: &Path,
    name: &str,
    source: &str,
) -> Result<ConstructResult> {
    let dir = work_dir.join(name);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("package.blood"), PACKAGE)?;
    fs::write(dir.join("main.blood"), source)?;

    let out = runner.run_blood(root, &dir, &["--json", "check"])?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    match serde_json::from_str::<serde_json::Value>(&stdout) {
        Ok(json) => {
            let ok = json.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            let diagnostics = json
                .get("diagnostics")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|d| d.as_str())
                        .map(|d| first_lines(d, 4, 240))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            Ok(ConstructResult {
                name: name.to_string(),
                ok,
                diagnostics,
            })
        }
        Err(_) => Ok(ConstructResult {
            name: name.to_string(),
            ok: false,
            diagnostics: vec![format!(
                "compiler did not return JSON (exit {:?}): {}",
                out.status.code(),
                first_lines(
                    if stderr.trim().is_empty() {
                        &stdout
                    } else {
                        &stderr
                    },
                    3,
                    240
                )
            )],
        }),
    }
}

/// Path of the dialect manifest for a version.
pub fn manifest_path(root: &Path, version: &str) -> std::path::PathBuf {
    root.join("dialect").join(format!("v{version}.json"))
}

pub fn load_manifest(root: &Path, version: &str) -> Option<DialectManifest> {
    let bytes = fs::read(manifest_path(root, version)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Run the probe corpus against the current toolchain and write its manifest.
pub fn run(root: &Path, runner: &Runner, version: &str, commit: &str) -> Result<DialectManifest> {
    let work_dir = root.join("probe-work");
    let mut constructs = Vec::with_capacity(CORPUS.len());
    for (name, source) in CORPUS {
        constructs.push(check_construct(runner, root, &work_dir, name, source)?);
    }
    let passed = constructs.iter().filter(|c| c.ok).count();
    let manifest = DialectManifest {
        version: version.to_string(),
        commit: commit.to_string(),
        compiler: runner.version_line(root)?,
        checked_at: format!("{}", now_unix()),
        passed,
        total: constructs.len(),
        constructs,
    };
    let path = manifest_path(root, version);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, serde_json::to_vec_pretty(&manifest)?)?;
    Ok(manifest)
}

/// Constructs whose result differs from an earlier manifest (newly broken or
/// newly fixed). Empty when there is no earlier manifest to compare against.
pub fn drift(previous: &DialectManifest, current: &DialectManifest) -> Vec<(String, bool, bool)> {
    let mut changes = Vec::new();
    for c in &current.constructs {
        if let Some(old) = previous.constructs.iter().find(|p| p.name == c.name)
            && old.ok != c.ok
        {
            changes.push((c.name.clone(), old.ok, c.ok));
        }
    }
    changes
}
