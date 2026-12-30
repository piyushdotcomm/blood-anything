//! The Blood side of the loop: the generated package, the stub the agent
//! fills in, the replay tests generated from recorded cases, `diff` and `gate`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::toolchain::runner::Runner;
use crate::unit::record::{self, Case, Outcome};
use crate::unit::types::{Field, SourceLang, Ty, Variant, lit_str};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub ty: Ty,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Function {
    pub name: String,
    pub params: Vec<Param>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ret: Option<Ty>,
}

/// Written by `gate` when every check passed, so a project knows what its
/// port was last proven against.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Verified {
    pub blood_version: String,
    pub cases: usize,
    pub at: u64,
    /// Known differences waived (exact recorded waivers) when the gate passed.
    #[serde(default)]
    pub waived: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortManifest {
    pub unit: String,
    /// Source language the unit is written in.
    #[serde(default)]
    pub language: SourceLang,
    pub package: String,
    pub functions: Vec<Function>,
    /// SHA-256 of the unit file when it was last recorded; `diff` warns and
    /// `gate` fails when the original has changed since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_sha256: Option<String>,
    /// Set by a passing `gate`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<Verified>,
    /// Seal over the recorded lines of `cases.jsonl` (set by `record`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorded: Option<crate::unit::checks::RecordingSeal>,
    /// Port test/assert counts after the last passing `gate`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<crate::unit::checks::Baseline>,
}

pub const STUB_MARKER: &str = "TODO(bridge)";

pub fn read_manifest(project: &Path) -> Result<PortManifest> {
    let path = record::port_dir(project).join("port.json");
    let bytes = fs::read(&path).map_err(|_| {
        anyhow!(
            "no Blood port at {} (run `blood-anything record <file.ts>` first)",
            path.display()
        )
    })?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn write_manifest(project: &Path, manifest: &PortManifest) -> Result<()> {
    let path = record::port_dir(project).join("port.json");
    fs::write(path, serde_json::to_vec_pretty(manifest)?)?;
    Ok(())
}

/// `package.blood`, optionally pinned to a Blood compiler version.
pub fn package_text(manifest: &PortManifest, toolchain: Option<&str>) -> String {
    match toolchain {
        Some(version) => format!(
            "Package {{\n    name: \"{}\"\n    version: \"0.1.0\"\n    toolchain: \"{version}\"\n}}\n",
            manifest.package
        ),
        None => format!(
            "Package {{\n    name: \"{}\"\n    version: \"0.1.0\"\n}}\n",
            manifest.package
        ),
    }
}

pub fn write_package(dir: &Path, manifest: &PortManifest, toolchain: Option<&str>) -> Result<()> {
    fs::write(dir.join("package.blood"), package_text(manifest, toolchain))?;
    Ok(())
}

/// The `toolchain:` pin in `blood-port/package.blood`, if any.
pub fn read_pin(port_dir: &Path) -> Option<String> {
    let text = fs::read_to_string(port_dir.join("package.blood")).ok()?;
    let idx = text.find("toolchain:")?;
    let rest = text[idx + "toolchain:".len()..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Versions a port can be pinned to, as (pinned, installed). `None` when the
/// port has no pin (older scaffolds).
pub fn pin_mismatch(port_dir: &Path, installed: &str) -> Option<(String, String)> {
    match read_pin(port_dir) {
        Some(pin) if pin != installed => Some((pin, installed.to_string())),
        _ => None,
    }
}

fn signature(function: &Function, fallible: bool) -> String {
    let params = function
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty.blood()))
        .collect::<Vec<_>>()
        .join(", ");
    let ret = match &function.ret {
        Some(ty) => format!(" -> {}", ty.blood()),
        None => String::new(),
    };
    let fails = if fallible { " fails { PortFault }" } else { "" };
    format!("pub fn {}({params}){ret}{fails}", function.name)
}

fn collect_named(
    ty: &Ty,
    structs: &mut BTreeMap<String, Vec<Field>>,
    enums: &mut BTreeMap<String, Vec<Variant>>,
) {
    match ty {
        Ty::Vec { elem } | Ty::Option { elem } => collect_named(elem, structs, enums),
        Ty::Struct { name, fields } => {
            structs
                .entry(name.clone())
                .or_insert_with(|| fields.clone());
            for field in fields {
                collect_named(&field.ty, structs, enums);
            }
        }
        Ty::Enum { name, variants } => {
            enums
                .entry(name.clone())
                .or_insert_with(|| variants.clone());
        }
        _ => {}
    }
}

fn is_copy(ty: &Ty) -> bool {
    match ty {
        Ty::Str | Ty::Vec { .. } => false,
        Ty::F64 | Ty::I64 | Ty::Bool => true,
        Ty::Option { elem } => is_copy(elem),
        Ty::Struct { fields, .. } => fields.iter().all(|f| is_copy(&f.ty)),
        Ty::Enum { .. } => true,
    }
}

/// Struct and enum definitions the recorded signatures need, in Blood source.
fn type_definitions(manifest: &PortManifest) -> String {
    let mut structs = BTreeMap::new();
    let mut enums = BTreeMap::new();
    for function in &manifest.functions {
        for param in &function.params {
            collect_named(&param.ty, &mut structs, &mut enums);
        }
        if let Some(ret) = &function.ret {
            collect_named(ret, &mut structs, &mut enums);
        }
    }
    let mut out = String::new();
    for (name, fields) in &structs {
        let parts: Vec<String> = fields
            .iter()
            .map(|f| format!("{}: {}", f.name, f.ty.blood()))
            .collect();
        // All-copy structs get `Copy` too, so `blood lint` has no advice to give.
        let derives = if fields.iter().all(|f| is_copy(&f.ty)) {
            "Copy, Eq, Show"
        } else {
            "Eq, Show"
        };
        out.push_str(&format!(
            "@derive({derives})\npub struct {name} {{ {} }}\n",
            parts.join(", ")
        ));
    }
    for (name, variants) in &enums {
        let parts: Vec<&str> = variants.iter().map(|v| v.name.as_str()).collect();
        out.push_str(&format!(
            "@derive(Copy, Eq, Show)\npub enum {name} {{ {} }}\n",
            parts.join(", ")
        ));
    }
    out
}

/// The starting `src/port.blood`: generated record/enum types, one stub per
/// function, each marked so `gate` refuses to pass until the agent replaces it.
pub fn port_stub(manifest: &PortManifest, throwing: &[String]) -> String {
    let mut out = String::new();
    out.push_str(&format!("namespace {}\n\n", manifest.package));
    out.push_str("// Created by `blood-anything record`. This file is yours to edit.\n");
    out.push_str("// src/replay.blood is generated from cases.jsonl; do not edit it.\n");
    out.push_str(&format!("// Unit: {}\n", manifest.unit));
    let types = type_definitions(manifest);
    if !types.is_empty() {
        out.push_str("\n// Types generated from the recorded signatures.\n");
        out.push_str(&types);
    }
    out.push_str("\n// The failure every port reports; only present when a recorded call threw.\n");
    out.push_str("pub struct PortFault { message: str }\n");
    for function in &manifest.functions {
        let fallible = throwing.iter().any(|n| n == &function.name);
        out.push('\n');
        out.push_str(&format!("{} {{\n", signature(function, fallible)));
        out.push_str(&format!(
            "    // {STUB_MARKER}: port {} from {}\n",
            function.name, manifest.unit
        ));
        if fallible {
            out.push_str("    fail PortFault { message: \"not ported\" }\n");
        } else {
            match &function.ret {
                Some(ty) => out.push_str(&format!("    {}\n", ty.default_lit())),
                None => out.push_str("    let _ = 0u64\n"),
            }
        }
        out.push_str("}\n");
    }
    out
}

fn args_literal(function: &Function, args: &[Value]) -> Result<String> {
    if args.len() != function.params.len() {
        bail!(
            "{} recorded with {} arguments but declares {} parameters",
            function.name,
            args.len(),
            function.params.len()
        );
    }
    let mut parts = Vec::new();
    for (param, value) in function.params.iter().zip(args) {
        parts.push(param.ty.lit(value)?);
    }
    Ok(format!("{}({})", function.name, parts.join(", ")))
}

/// The functions with at least one recorded throwing call, in manifest order.
pub fn throwing_functions(manifest: &PortManifest, cases: &[Case]) -> Vec<String> {
    manifest
        .functions
        .iter()
        .filter(|f| {
            cases
                .iter()
                .any(|c| c.func == f.name && matches!(c.outcome, Outcome::Throw { .. }))
        })
        .map(|f| f.name.clone())
        .collect()
}

/// Render `src/replay.blood`: one Blood `test` per recorded case.
pub fn render_replay(manifest: &PortManifest, cases: &[Case]) -> Result<String> {
    let throwing = throwing_functions(manifest, cases);
    let mut out = String::new();
    out.push_str(
        "// GENERATED by `blood-anything` from cases.jsonl. Do not edit; edit src/port.blood instead.\n",
    );
    out.push_str(&format!("namespace {}\n", manifest.package));

    for case in cases {
        if matches!(case.outcome, Outcome::Skipped { .. }) {
            continue;
        }
        let function = manifest
            .functions
            .iter()
            .find(|f| f.name == case.func)
            .ok_or_else(|| anyhow!("case {} names unknown function {}", case.id, case.func))?;
        let fallible = throwing.iter().any(|n| n == &function.name);
        let call = args_literal(function, &case.args)?;
        let name = format!("case_{:04}", case.id);
        out.push('\n');
        match &case.outcome {
            Outcome::Ok { ok } => {
                let expected = match &function.ret {
                    Some(ty) => Some(ty.lit(ok)?),
                    None => None,
                };
                let show = match &expected {
                    Some(e) => format!("{call} -> {e}"),
                    None => format!("{call} -> ()"),
                };
                out.push_str(&format!(
                    "// {}\n",
                    show.chars().take(140).collect::<String>()
                ));
                out.push_str(&format!("test \"{name}\" {{\n"));
                match expected {
                    Some(expected) if fallible => {
                        out.push_str(&format!("    let got = {call}?\n"));
                        out.push_str(&format!("    assert got == {expected}\n"));
                    }
                    Some(expected) => {
                        out.push_str(&format!("    let got = {call}\n"));
                        out.push_str(&format!("    assert got == {expected}\n"));
                    }
                    None if fallible => {
                        out.push_str(&format!("    let _ = {call}?\n"));
                    }
                    None => {
                        out.push_str(&format!("    let _ = {call}\n"));
                        // A void call leaves nothing to compare; the check that
                        // it returned without trapping is the assertion, and
                        // `blood lint` wants a visible one in every test.
                        out.push_str("    assert true\n");
                    }
                }
                out.push_str("}\n");
            }
            Outcome::Throw { throw } => {
                if !fallible {
                    bail!(
                        "internal: {} has a throwing case but is not marked fallible",
                        function.name
                    );
                }
                let message = lit_str(throw);
                out.push_str(&format!(
                    "// {} throws \"{}\"\n",
                    call,
                    throw
                        .chars()
                        .take(120)
                        .collect::<String>()
                        .replace('\n', " ")
                ));
                out.push_str(&format!("test \"{name}\" {{\n"));
                out.push_str(&format!(
                    "    let threw: bool = try {{ let _ = {call}?; false }} catch {{ PortFault {{ message }} => message == {message} }}\n"
                ));
                out.push_str("    assert threw\n");
                out.push_str("}\n");
            }
            Outcome::Skipped { .. } => {}
        }
    }
    Ok(out)
}

/// Regenerate `blood-port/src/replay.blood` from the recorded cases.
pub fn write_replay(project: &Path, manifest: &PortManifest, cases: &[Case]) -> Result<()> {
    let text = render_replay(manifest, cases)?;
    fs::write(
        record::port_dir(project).join("src").join("replay.blood"),
        text,
    )?;
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
struct Observation {
    #[serde(default)]
    stop: Option<String>,
    #[serde(default)]
    detail: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Choice {
    name: String,
    #[serde(default)]
    observation: Option<Observation>,
}

#[derive(Debug, Clone, Deserialize)]
struct BloodTestJson {
    #[serde(default)]
    passed: u64,
    #[serde(default)]
    failed: u64,
    #[serde(default)]
    picked: u64,
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(Debug, Clone, Deserialize)]
struct BloodCheckJson {
    #[serde(default)]
    ok: Option<bool>,
    #[serde(default)]
    diagnostics: Vec<String>,
}

pub struct CheckResult {
    pub ok: bool,
    pub diagnostics: Vec<String>,
}

fn short(text: &str, max_chars: usize) -> String {
    let flat = text.trim().replace('\n', " | ");
    if flat.chars().count() > max_chars {
        flat.chars().take(max_chars).collect::<String>() + "..."
    } else {
        flat
    }
}

/// `blood --json check` in the port directory.
pub fn run_check(runner: &Runner, root: &Path, port_dir: &Path) -> Result<CheckResult> {
    let out = runner.run_blood(root, port_dir, &["--json", "check"])?;
    if let Ok(parsed) = serde_json::from_slice::<BloodCheckJson>(&out.stdout) {
        let ok = parsed.ok.unwrap_or(false);
        return Ok(CheckResult {
            ok,
            diagnostics: parsed.diagnostics,
        });
    }
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(CheckResult {
        ok: false,
        diagnostics: vec![short(&text, 400)],
    })
}

fn version_tuple(v: &str) -> (u64, u64, u64) {
    let mut parts = v.trim_start_matches('v').split('.');
    let mut next = || {
        parts
            .next()
            .and_then(|p| p.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    (next(), next(), next())
}

fn installed_version(root: &Path) -> Result<String> {
    Ok(crate::toolchain::current_toolchain(root)?.version)
}

/// Refuse to run Blood on a port whose `toolchain:` pin is not the installed compiler.
fn require_matching_pin(port_dir: &Path, installed: &str) -> Result<()> {
    if let Some((pin, inst)) = pin_mismatch(port_dir, installed) {
        if version_tuple(&pin) < version_tuple(&inst) {
            bail!(
                "blood-port is pinned to Blood v{pin}, installed is v{inst}; run `blood-anything migrate` to carry the port forward (blood rewrite --to {inst}) and re-run the cases"
            );
        }
        bail!(
            "blood-port is pinned to Blood v{pin}, newer than the installed v{inst}; run `blood-anything update` first"
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceStatus {
    /// The unit file is byte-identical to what was recorded.
    Fresh,
    /// The unit file changed after recording; cases may be stale.
    Drifted,
    Missing,
    /// Manifests written before hashes existed.
    Unhashed,
}

/// Has the original unit changed since `record`?
pub fn source_status(project: &Path, manifest: &PortManifest) -> Result<SourceStatus> {
    let Some(recorded) = &manifest.unit_sha256 else {
        return Ok(SourceStatus::Unhashed);
    };
    let path = project.join(&manifest.unit);
    if !path.is_file() {
        return Ok(SourceStatus::Missing);
    }
    let current = crate::toolchain::sha256_hex(&path)?;
    Ok(if &current == recorded {
        SourceStatus::Fresh
    } else {
        SourceStatus::Drifted
    })
}

// ------------------------------------------------------------------ waivers

/// One known difference the project accepts on purpose. It names a recorded
/// case (`func` + exact `args`) and a digest of the port's failure detail at
/// the moment it was waived, so it can never hide a *different* wrong answer:
/// fix the port and the waiver holds nothing; change the wrong output and the
/// waiver no longer matches and the case fails again. Waivers never apply to
/// the held-out fresh inputs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Waiver {
    pub func: String,
    pub args: Vec<Value>,
    /// First 16 hex chars of SHA-256 over the normalised failure detail.
    pub port_diff: String,
    pub reason: String,
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WaiverFile {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub waivers: Vec<Waiver>,
}

pub fn waivers_path(project: &Path) -> std::path::PathBuf {
    record::port_dir(project).join("waivers.json")
}

/// Read `blood-port/waivers.json`; a missing file is an empty list.
pub fn read_waivers(project: &Path) -> Result<Vec<Waiver>> {
    let path = waivers_path(project);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path)?;
    let file: WaiverFile = serde_json::from_str(&text)
        .with_context(|| format!("{} is not a valid waivers file", path.display()))?;
    let mut seen = std::collections::BTreeSet::new();
    for w in &file.waivers {
        if w.reason.trim().is_empty() {
            bail!(
                "{}: waiver for {}({}) has no reason; a waiver only holds with a written reason",
                path.display(),
                w.func,
                short(&serde_json::to_string(&w.args)?, 60)
            );
        }
        let key = waiver_key(&w.func, &w.args);
        if !seen.insert(key) {
            bail!(
                "{}: duplicate waiver for {}({})",
                path.display(),
                w.func,
                short(&serde_json::to_string(&w.args)?, 60)
            );
        }
    }
    Ok(file.waivers)
}

pub fn write_waivers(project: &Path, waivers: &[Waiver]) -> Result<()> {
    let path = waivers_path(project);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = WaiverFile {
        version: 1,
        waivers: waivers.to_vec(),
    };
    let mut text = serde_json::to_string_pretty(&file)?;
    text.push('\n');
    fs::write(&path, text)?;
    Ok(())
}

fn waiver_key(func: &str, args: &[Value]) -> String {
    format!(
        "{func}\u{1f}{}",
        serde_json::to_string(args).unwrap_or_default()
    )
}

/// The failure detail without the unstable `blood failure: ... (src/replay.blood:NN)`
/// banner, so a waiver survives unrelated cases shifting line numbers.
fn normalize_failure_detail(detail: &str) -> String {
    let kept: Vec<&str> = detail
        .lines()
        .map(str::trim_end)
        .filter(|l| !(l.starts_with("blood failure:") && l.contains("src/replay.blood")))
        .collect();
    let text = kept.join("\n");
    let trimmed = text.trim();
    if trimmed.is_empty() {
        detail.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn failure_digest(detail: &str) -> String {
    let normalized = normalize_failure_detail(detail);
    crate::toolchain::sha256_str(&normalized)[..16].to_string()
}

/// One recorded case that did not match (waived or not).
#[derive(Debug, Clone)]
pub struct Mismatch {
    pub case_id: u64,
    pub func: String,
    pub args: Vec<Value>,
    pub name: String,
    pub call: String,
    pub detail: String,
    pub digest: String,
    /// The waiver that covers this exact difference, if any.
    pub waived: Option<Waiver>,
    /// A waiver recorded for the same case whose known difference no longer
    /// matches the port's current output.
    pub waiver_mismatch: Option<Waiver>,
    /// False when no waiver can cover it (`blood test` did not run the case).
    pub waivable: bool,
}

/// The full result of replaying the recorded cases.
#[derive(Debug, Default)]
pub struct ReplayOutcome {
    pub expected: usize,
    pub matched: usize,
    pub waived: usize,
    /// Waivers that hold nothing right now (their case passes or is gone).
    pub stale: Vec<(Waiver, String)>,
    /// Every case that did not match, waived or not, in recording order.
    pub mismatches: Vec<Mismatch>,
    /// Set when replay could not even run (check failed, unreadable test JSON).
    pub fatal: Option<String>,
    pub waivers_loaded: usize,
}

impl ReplayOutcome {
    pub fn failures(&self) -> impl Iterator<Item = &Mismatch> {
        self.mismatches.iter().filter(|m| m.waived.is_none())
    }

    pub fn failure_count(&self) -> usize {
        self.failures().count()
    }

    /// True when every recorded case matches, or mismatches one another only
    /// through exact recorded waivers.
    pub fn ok(&self) -> bool {
        self.fatal.is_none() && self.expected > 0 && self.failure_count() == 0
    }
}

fn print_replay(report: &ReplayOutcome) {
    for m in &report.mismatches {
        if let Some(w) = &m.waived {
            println!("  WAIVED {}: {} — {}", m.name, m.call, short(&w.reason, 90));
            continue;
        }
        println!("  FAIL {}: {}", m.name, m.call);
        for line in m.detail.lines().take(4) {
            println!("         {}", short(line, 200));
        }
        if let Some(w) = &m.waiver_mismatch {
            println!(
                "         a waiver is recorded for this case, but the port's difference changed:"
            );
            println!(
                "         known diff was `{}`; this output is different. Fix it or re-waive.",
                short(&w.reason, 80)
            );
        }
    }
    if report.waived > 0 {
        println!(
            "blood cases: {}/{} match, {} waived known diff(s)",
            report.matched, report.expected, report.waived
        );
    } else {
        println!("blood cases: {}/{} match", report.matched, report.expected);
    }
    for (w, why) in &report.stale {
        println!(
            "  note: waiver for {}({}) holds nothing ({}); remove it with `blood-anything unwaive --stale`",
            w.func,
            short(&serde_json::to_string(&w.args).unwrap_or_default(), 60),
            why
        );
    }
}

/// Replay every recorded case against the Blood port and classify mismatches
/// against the waivers file. Prints nothing; callers print.
pub fn evaluate_replay(runner: &Runner, root: &Path, project: &Path) -> Result<ReplayOutcome> {
    let manifest = read_manifest(project)?;
    let cases = record::read_cases(project)?;
    let dir = record::port_dir(project);
    let installed = installed_version(root)?;
    require_matching_pin(&dir, &installed)?;

    let mut report = ReplayOutcome::default();
    if expected_cases(&cases) == 0 {
        bail!("no recorded cases to replay");
    }
    if let crate::unit::checks::RecordingState::Tampered(why) =
        crate::unit::checks::verify_recording(project, &manifest)
    {
        report.fatal = Some(format!(
            "recording check failed: {why}\nre-run `blood-anything record {}` to refresh the recording",
            manifest.unit
        ));
        return Ok(report);
    }
    match source_status(project, &manifest)? {
        SourceStatus::Drifted => println!(
            "note: {} changed since the last record; run `blood-anything record` to refresh the cases",
            manifest.unit
        ),
        SourceStatus::Missing => {
            println!(
                "note: {} is missing; re-run `blood-anything record`",
                manifest.unit
            )
        }
        _ => {}
    }
    write_replay(project, &manifest, &cases)?;

    let check = run_check(runner, root, &dir)?;
    if !check.ok {
        let mut text = String::from("blood check failed:");
        for d in check.diagnostics.iter().take(6) {
            text.push_str(&format!("\n  {}", short(d, 300)));
        }
        if check.diagnostics.len() > 6 {
            text.push_str(&format!(
                "\n  ... and {} more diagnostic(s)",
                check.diagnostics.len() - 6
            ));
        }
        report.fatal = Some(text);
        return Ok(report);
    }

    let out = runner.run_blood(root, &dir, &["--json", "test"])?;
    let json: BloodTestJson = match serde_json::from_slice(&out.stdout) {
        Ok(j) => j,
        Err(_) => {
            report.fatal = Some(format!(
                "could not read `blood --json test`:\n{}{}",
                short(&String::from_utf8_lossy(&out.stdout), 500),
                short(&String::from_utf8_lossy(&out.stderr), 500)
            ));
            return Ok(report);
        }
    };

    let prefix = format!("{}.", manifest.package);
    let results: Vec<(String, Option<Observation>)> = json
        .choices
        .iter()
        .map(|c| {
            (
                c.name.strip_prefix(&prefix).unwrap_or(&c.name).to_string(),
                c.observation.clone(),
            )
        })
        .collect();

    let waivers = read_waivers(project)?;
    report.waivers_loaded = waivers.len();
    let by_key: BTreeMap<String, &Waiver> = waivers
        .iter()
        .map(|w| (waiver_key(&w.func, &w.args), w))
        .collect();
    let mut used: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    for case in &cases {
        if matches!(case.outcome, Outcome::Skipped { .. }) {
            continue;
        }
        report.expected += 1;
        let name = format!("case_{:04}", case.id);
        let key = waiver_key(&case.func, &case.args);
        let call = manifest
            .functions
            .iter()
            .find(|f| f.name == case.func)
            .and_then(|f| args_literal(f, &case.args).ok())
            .unwrap_or_else(|| case.func.clone());
        let Some((_, obs)) = results.iter().find(|(n, _)| n == &name) else {
            report.mismatches.push(Mismatch {
                case_id: case.id,
                func: case.func.clone(),
                args: case.args.clone(),
                name: name.clone(),
                call,
                detail: "`blood test` did not run this case".to_string(),
                digest: String::new(),
                waived: None,
                waiver_mismatch: None,
                waivable: false,
            });
            continue;
        };
        let stop = obs.as_ref().and_then(|o| o.stop.as_deref()).unwrap_or("");
        if stop == "Complete" {
            report.matched += 1;
            if let Some(w) = by_key.get(&key) {
                used.insert(key.clone());
                report
                    .stale
                    .push(((*w).clone(), "its recorded case passes now".to_string()));
            }
            continue;
        }
        let detail = obs
            .as_ref()
            .and_then(|o| o.detail.clone())
            .unwrap_or_else(|| "no detail".to_string());
        let digest = failure_digest(&detail);
        match by_key.get(&key) {
            Some(w) if w.port_diff == digest => {
                used.insert(key.clone());
                report.waived += 1;
                report.mismatches.push(Mismatch {
                    case_id: case.id,
                    func: case.func.clone(),
                    args: case.args.clone(),
                    name: name.clone(),
                    call,
                    detail,
                    digest,
                    waived: Some((*w).clone()),
                    waiver_mismatch: None,
                    waivable: true,
                });
            }
            Some(w) => {
                used.insert(key.clone());
                report.mismatches.push(Mismatch {
                    case_id: case.id,
                    func: case.func.clone(),
                    args: case.args.clone(),
                    name: name.clone(),
                    call,
                    detail,
                    digest,
                    waived: None,
                    waiver_mismatch: Some((*w).clone()),
                    waivable: true,
                });
            }
            None => report.mismatches.push(Mismatch {
                case_id: case.id,
                func: case.func.clone(),
                args: case.args.clone(),
                name: name.clone(),
                call,
                detail,
                digest,
                waived: None,
                waiver_mismatch: None,
                waivable: true,
            }),
        }
    }
    // Waivers whose case no longer exists (or is skipped) hold nothing.
    for w in &waivers {
        let key = waiver_key(&w.func, &w.args);
        if !used.contains(&key) {
            report
                .stale
                .push((w.clone(), "no matching recorded case".to_string()));
        }
    }
    let _ = (json.passed, json.failed, json.picked);
    Ok(report)
}

pub fn expected_cases(cases: &[Case]) -> usize {
    cases
        .iter()
        .filter(|c| !matches!(c.outcome, Outcome::Skipped { .. }))
        .count()
}

/// Replay every recorded case against the Blood port. With `strict`, even an
/// exactly waived known difference fails. Returns true when the replay passes.
pub fn diff_with(runner: &Runner, root: &Path, project: &Path, strict: bool) -> Result<bool> {
    let report = evaluate_replay(runner, root, project)?;
    if let Some(fatal) = &report.fatal {
        println!("{fatal}");
        return Ok(false);
    }
    print_replay(&report);
    if strict && report.waived > 0 {
        println!(
            "diff failed (--strict): {} known diff(s) are waived; fix them or drop --strict",
            report.waived
        );
        return Ok(false);
    }
    Ok(report.ok())
}

pub fn diff(runner: &Runner, root: &Path, project: &Path) -> Result<bool> {
    diff_with(runner, root, project, false)
}

fn parse_case_selector(text: &str) -> Option<u64> {
    let t = text.trim();
    if let Ok(n) = t.parse::<u64>() {
        return Some(n);
    }
    let t = t
        .strip_prefix("case_")
        .or_else(|| t.strip_prefix("case-"))?;
    t.parse::<u64>().ok()
}

/// `blood-anything waive`: turn currently failing recorded cases into exact
/// known-diff waivers. Returns the number of waivers written.
pub fn waive(
    runner: &Runner,
    root: &Path,
    project: &Path,
    selectors: &[String],
    func_filter: Option<&str>,
    all: bool,
    reason: &str,
) -> Result<usize> {
    let reason = reason.trim();
    if reason.chars().count() < 8 {
        bail!(
            "--reason must say why this difference is known and acceptable (at least 8 characters)"
        );
    }
    if selectors.is_empty() && func_filter.is_none() && !all {
        bail!(
            "name the failing case(s) to waive (`waive case_0012 --reason ...`), or use --fn <name> or --all"
        );
    }
    if all && (!selectors.is_empty() || func_filter.is_some()) {
        bail!("--all waives every failing case; do not combine it with case names or --fn");
    }
    let report = evaluate_replay(runner, root, project)?;
    if let Some(fatal) = &report.fatal {
        bail!("cannot waive: {fatal}");
    }
    print_replay(&report);
    let failing: Vec<&Mismatch> = report
        .mismatches
        .iter()
        .filter(|m| m.waived.is_none())
        .collect();
    if failing.is_empty() {
        bail!("nothing to waive: every recorded case already matches or is waived");
    }

    let mut selected: Vec<&Mismatch> = Vec::new();
    if all {
        selected = failing.clone();
    } else if let Some(func) = func_filter {
        if !selectors.is_empty() {
            bail!("pass either case names or --fn <name>, not both");
        }
        selected = failing.iter().copied().filter(|m| m.func == func).collect();
        if selected.is_empty() {
            let known = report
                .mismatches
                .iter()
                .any(|m| m.func == func && m.waived.is_some());
            if known {
                bail!("every failing case of `{func}` is already waived");
            }
            bail!("no failing case of function `{func}`");
        }
    } else {
        let mut ids = Vec::new();
        for s in selectors {
            let Some(id) = parse_case_selector(s) else {
                bail!("`{s}` is not a case name (use case_0012 or 12)");
            };
            ids.push(id);
        }
        for id in ids {
            let Some(m) = failing.iter().copied().find(|m| m.case_id == id) else {
                let waived_already = report
                    .mismatches
                    .iter()
                    .any(|m| m.case_id == id && m.waived.is_some());
                if waived_already {
                    bail!("case_{id:04} is already waived for exactly this difference");
                }
                bail!("case_{id:04} is not a failing recorded case");
            };
            if !selected.iter().any(|m| m.case_id == id) {
                selected.push(m);
            }
        }
    }
    for m in &selected {
        if !m.waivable {
            bail!("{}: {} cannot be waived", m.name, m.call);
        }
    }

    let mut waivers = read_waivers(project)?;
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    for m in &selected {
        let entry = Waiver {
            func: m.func.clone(),
            args: m.args.clone(),
            port_diff: m.digest.clone(),
            reason: reason.to_string(),
            at,
            case: Some(m.case_id),
        };
        let key = waiver_key(&entry.func, &entry.args);
        waivers.retain(|w| waiver_key(&w.func, &w.args) != key);
        waivers.push(entry);
        println!("waived {}: {} — {}", m.name, m.call, short(reason, 90));
    }
    waivers.sort_by(|a, b| {
        a.func.cmp(&b.func).then_with(|| {
            serde_json::to_string(&a.args)
                .unwrap_or_default()
                .cmp(&serde_json::to_string(&b.args).unwrap_or_default())
        })
    });
    write_waivers(project, &waivers)?;
    println!(
        "{} known diff(s) recorded in blood-port/waivers.json; diff and gate still show them as WAIVED",
        selected.len()
    );
    Ok(selected.len())
}

/// `blood-anything unwaive`: remove waivers by case, all at once, or only the
/// ones that hold nothing right now. Returns the number removed.
pub fn unwaive(
    runner: &Runner,
    root: &Path,
    project: &Path,
    selectors: &[String],
    all: bool,
    stale: bool,
) -> Result<usize> {
    let modes = usize::from(!selectors.is_empty()) + usize::from(all) + usize::from(stale);
    if modes == 0 {
        bail!("name case(s) to unwaive, or use --all or --stale");
    }
    if modes > 1 {
        bail!("pass either case names, --all or --stale, not several at once");
    }
    let waivers = read_waivers(project)?;
    if waivers.is_empty() {
        println!("no waivers recorded");
        return Ok(0);
    }
    let cases = record::read_cases(project)?;
    let (remove, why): (Vec<Waiver>, String) = if all {
        (waivers.clone(), "all".to_string())
    } else if stale {
        let report = evaluate_replay(runner, root, project)?;
        if let Some(fatal) = &report.fatal {
            bail!("cannot check stale waivers: {fatal}");
        }
        (
            report.stale.iter().map(|(w, _)| w.clone()).collect(),
            "holding nothing".to_string(),
        )
    } else {
        let mut ids = Vec::new();
        for s in selectors {
            let Some(id) = parse_case_selector(s) else {
                bail!("`{s}` is not a case name (use case_0012 or 12)");
            };
            ids.push(id);
        }
        let mut chosen = Vec::new();
        let mut missing = Vec::new();
        for id in ids {
            let Some(case) = cases.iter().find(|c| c.id == id) else {
                missing.push(format!("case_{id:04} does not exist"));
                continue;
            };
            let key = waiver_key(&case.func, &case.args);
            match waivers.iter().find(|w| waiver_key(&w.func, &w.args) == key) {
                Some(w) => chosen.push(w.clone()),
                None => missing.push(format!("case_{id:04} has no waiver")),
            }
        }
        if !missing.is_empty() {
            bail!("{}", missing.join("; "));
        }
        (chosen, "selected".to_string())
    };
    if remove.is_empty() {
        println!("no waivers removed ({why})");
        return Ok(0);
    }
    let keys: std::collections::BTreeSet<String> = remove
        .iter()
        .map(|w| waiver_key(&w.func, &w.args))
        .collect();
    let kept: Vec<Waiver> = waivers
        .iter()
        .filter(|w| !keys.contains(&waiver_key(&w.func, &w.args)))
        .cloned()
        .collect();
    for w in &remove {
        println!(
            "removed waiver for {}({}) — {}",
            w.func,
            short(&serde_json::to_string(&w.args).unwrap_or_default(), 60),
            short(&w.reason, 80)
        );
    }
    if kept.is_empty() {
        let _ = fs::remove_file(waivers_path(project));
    } else {
        write_waivers(project, &kept)?;
    }
    println!("{} waiver(s) removed", remove.len());
    Ok(remove.len())
}

/// Options for the held-out step of `gate`.
#[derive(Debug, Clone)]
pub struct GateOptions {
    /// Seed for the fresh held-out inputs; `None` draws one from the clock and
    /// prints it so the run can be replayed.
    pub held_out_seed: Option<u64>,
    /// Total fresh held-out inputs across all functions; 0 disables the step.
    pub held_out_cases: usize,
    /// Refuse waived known differences: every recorded case must match.
    pub strict_waivers: bool,
}

/// The outcome of running fresh inputs (held-out gate step or `fuzz`).
pub struct FreshReport {
    pub seed: u64,
    pub expected: usize,
    pub matched: usize,
    pub skipped: usize,
    /// (test name, call text, failure detail) for every mismatching fresh input.
    pub failures: Vec<(String, String, String)>,
    /// The fresh cases that were rendered, in order (`fuzz --keep` appends the
    /// failing ones to cases.jsonl).
    pub cases: Vec<Case>,
}

/// Deletes a generated test file when the run ends, pass or fail.
struct RemoveOnDrop(std::path::PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn render_fresh_tests(
    manifest: &PortManifest,
    cases: &[Case],
    throwing: &[String],
    prefix: &str,
) -> Result<String> {
    let mut out = String::new();
    out.push_str(&format!(
        "// GENERATED by `blood-anything` for the {prefix} check; removed after the run.\nnamespace {}\n",
        manifest.package
    ));
    for case in cases {
        let function = manifest
            .functions
            .iter()
            .find(|f| f.name == case.func)
            .ok_or_else(|| anyhow!("fresh case names unknown function {}", case.func))?;
        let fallible = throwing.iter().any(|n| n == &function.name);
        let call = args_literal(function, &case.args)?;
        let name = format!("{prefix}_{:04}", case.id);
        out.push_str(&format!("\ntest \"{name}\" {{\n"));
        match &case.outcome {
            Outcome::Ok { ok } => match &function.ret {
                Some(ty) => {
                    let expected = ty.lit(ok)?;
                    let q = if fallible { "?" } else { "" };
                    out.push_str(&format!(
                        "    let got = {call}{q}\n    assert got == {expected}\n"
                    ));
                }
                None if fallible => out.push_str(&format!("    let _ = {call}?\n")),
                None => out.push_str(&format!("    let _ = {call}\n    assert true\n")),
            },
            Outcome::Throw { throw } => {
                let message = lit_str(throw);
                out.push_str(&format!(
                    "    let threw: bool = try {{ let _ = {call}?; false }} catch {{ PortFault {{ message }} => message == {message} }}\n    assert threw\n"
                ));
            }
            Outcome::Skipped { .. } => {}
        }
        out.push_str("}\n");
    }
    Ok(out)
}

/// Generate fresh inputs for every function (random + perturbations of
/// recorded arguments), record what the original does with them, run them
/// against the Blood port, and remove the generated tests again.
///
/// Outcomes that would change the port's contract are skipped: a throw for a
/// function with no recorded throws, or a value that violates the declared
/// return type. `per_fn` is the number of fresh inputs attempted per function.
#[allow(clippy::too_many_arguments)]
pub fn run_fresh(
    runner: &Runner,
    root: &Path,
    project: &Path,
    manifest: &PortManifest,
    recorded: &[Case],
    seed: u64,
    per_fn: usize,
    prefix: &str,
    file_name: &str,
) -> Result<FreshReport> {
    let dir = record::port_dir(project);
    let unit_abs = project.join(&manifest.unit);
    let throwing = throwing_functions(manifest, recorded);
    let mut fresh: Vec<Case> = Vec::new();
    let mut skipped = 0usize;

    for function in &manifest.functions {
        let recorded_args: Vec<Vec<Value>> = recorded
            .iter()
            .filter(|c| c.func == function.name && !matches!(c.outcome, Outcome::Skipped { .. }))
            .map(|c| c.args.clone())
            .collect();
        let inputs = crate::unit::fresh::fresh_inputs(function, &recorded_args, seed, per_fn);
        if inputs.is_empty() {
            continue;
        }
        let calls = record::run_recorder(
            project,
            root,
            manifest.language,
            &unit_abs,
            function,
            &inputs,
            prefix,
        )?;
        let fallible = throwing.iter().any(|n| n == &function.name);
        for call in calls {
            match call.outcome {
                Outcome::Skipped { .. } => skipped += 1,
                Outcome::Throw { .. } if !fallible => skipped += 1,
                outcome => {
                    let id = fresh.len() as u64 + 1;
                    fresh.push(Case {
                        id,
                        func: function.name.clone(),
                        args: call.args,
                        outcome,
                    });
                }
            }
        }
    }

    let expected = fresh.len();
    let mut report = FreshReport {
        seed,
        expected,
        matched: 0,
        skipped,
        failures: Vec::new(),
        cases: fresh.clone(),
    };
    if expected == 0 {
        return Ok(report);
    }

    let text = render_fresh_tests(manifest, &fresh, &throwing, prefix)?;
    let path = dir.join("src").join(file_name);
    fs::write(&path, text)?;
    let cleanup = RemoveOnDrop(path);

    let out = runner.run_blood(root, &dir, &["--json", "test"])?;
    let json: BloodTestJson = match serde_json::from_slice(&out.stdout) {
        Ok(j) => j,
        Err(_) => {
            drop(cleanup);
            bail!(
                "could not read `blood --json test` during the {prefix} run:\n{}{}",
                short(&String::from_utf8_lossy(&out.stdout), 400),
                short(&String::from_utf8_lossy(&out.stderr), 400)
            );
        }
    };
    let prefix_pkg = format!("{}.", manifest.package);
    let results: Vec<(String, Option<Observation>)> = json
        .choices
        .iter()
        .map(|c| {
            (
                c.name
                    .strip_prefix(&prefix_pkg)
                    .unwrap_or(&c.name)
                    .to_string(),
                c.observation.clone(),
            )
        })
        .collect();

    for case in &fresh {
        let name = format!("{prefix}_{:04}", case.id);
        let obs = results
            .iter()
            .find(|(n, _)| n == &name)
            .and_then(|(_, o)| o.clone());
        let stop = obs.as_ref().and_then(|o| o.stop.as_deref()).unwrap_or("");
        if stop == "Complete" {
            report.matched += 1;
        } else {
            let detail = obs
                .as_ref()
                .and_then(|o| o.detail.clone())
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(|| "not run by `blood test` (check the port compiles)".to_string());
            let function = manifest
                .functions
                .iter()
                .find(|f| f.name == case.func)
                .expect("fresh case names a manifest function");
            let call = args_literal(function, &case.args).unwrap_or_else(|_| case.func.clone());
            report.failures.push((name, call, detail));
        }
    }
    drop(cleanup);
    Ok(report)
}

/// The definition of done: same pinned compiler, original unchanged, stubs
/// replaced, check clean, lint clean, every recorded case matches, and fresh
/// held-out inputs (never recorded) match too.
pub fn gate(runner: &Runner, root: &Path, project: &Path, opts: &GateOptions) -> Result<bool> {
    let dir = record::port_dir(project);
    let installed = installed_version(root)?;
    require_matching_pin(&dir, &installed)?;
    let port_path = dir.join("src").join("port.blood");
    let port = fs::read_to_string(&port_path)
        .with_context(|| format!("missing {}", port_path.display()))?;
    let stubs = port.matches(STUB_MARKER).count();

    // Regenerate replay.blood first so check and lint judge exactly what diff runs.
    let mut manifest = read_manifest(project)?;
    let cases = record::read_cases(project)?;
    write_replay(project, &manifest, &cases)?;
    let source = source_status(project, &manifest)?;
    let source_ok = matches!(source, SourceStatus::Fresh | SourceStatus::Unhashed);

    // Static guards on the port and the recording (cheat guards against
    // shortcutting the port).
    let recording = crate::unit::checks::verify_recording(project, &manifest);
    let recording_ok = !matches!(recording, crate::unit::checks::RecordingState::Tampered(_));
    let original_text = fs::read_to_string(project.join(&manifest.unit)).unwrap_or_default();
    let guard = crate::unit::checks::guard(&manifest, &port, &original_text, &cases);
    let exports_ok = guard.exports_ok();
    let purity_ok = guard.purity_ok();
    let literals_ok = guard.literals_ok();
    let baseline_ok = match &manifest.baseline {
        Some(b) => guard.port_tests >= b.port_tests && guard.port_asserts >= b.port_asserts,
        None => true,
    };

    let check = run_check(runner, root, &dir)?;
    let lint_out = runner.run_blood(root, &dir, &["lint"])?;
    let lint_ok = lint_out.status.success();
    let replay = evaluate_replay(runner, root, project)?;
    if let Some(fatal) = &replay.fatal {
        println!("{fatal}");
    } else {
        print_replay(&replay);
    }
    let replayed = replay.ok();
    let strict_ok = !opts.strict_waivers || replay.waived == 0;

    // Held-out step: only when everything recorded is clean, so fresh inputs
    // cannot mask a recorded failure. The seed is never saved; it is printed
    // so the run can be replayed with --held-out-seed.
    let pre_ok = stubs == 0
        && source_ok
        && recording_ok
        && exports_ok
        && purity_ok
        && literals_ok
        && baseline_ok
        && check.ok
        && lint_ok
        && replayed
        && strict_ok;
    let mut held: Option<FreshReport> = None;
    let mut held_note: Option<String> = None;
    if opts.held_out_cases == 0 {
        held_note = Some("disabled (--held-out-cases 0)".to_string());
    } else if !pre_ok {
        held_note = Some("skipped: the recorded checks must pass first".to_string());
    } else {
        let seed = opts.held_out_seed.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1)
                & 0xffff_ffff
        });
        let count = manifest.functions.len().max(1);
        let per_fn = (opts.held_out_cases / count).clamp(2, 8);
        held = Some(run_fresh(
            runner,
            root,
            project,
            &manifest,
            &cases,
            seed,
            per_fn,
            "heldout",
            "heldout.blood",
        )?);
    }
    let held_ok = match (&held, &held_note) {
        (Some(report), _) => report.failures.is_empty(),
        (None, Some(_)) => true,
        (None, None) => false,
    };

    println!();
    println!("gate:");
    println!(
        "  [{}] source: {}",
        if source_ok { "ok" } else { "FAIL" },
        match source {
            SourceStatus::Fresh => format!("{} matches the recording", manifest.unit),
            SourceStatus::Unhashed =>
                "no recorded hash yet (re-run `blood-anything record` to enable drift detection)"
                    .to_string(),
            SourceStatus::Drifted => format!(
                "{} changed since the last record; re-run `blood-anything record` to refresh the cases",
                manifest.unit
            ),
            SourceStatus::Missing => format!(
                "{} is missing; re-run `blood-anything record`",
                manifest.unit
            ),
        }
    );
    println!(
        "  [{}] recording: {}",
        if recording_ok { "ok" } else { "FAIL" },
        match &recording {
            crate::unit::checks::RecordingState::Intact {
                cases,
                total,
                sha256,
            } => {
                if total > cases {
                    format!(
                        "{cases} recorded cases intact ({total} lines, {} appended; sha256 {})",
                        total - cases,
                        &sha256[..12]
                    )
                } else {
                    format!("{cases} recorded cases intact (sha256 {})", &sha256[..12])
                }
            }
            crate::unit::checks::RecordingState::Unsealed =>
                "no seal yet (re-run `blood-anything record` to seal cases.jsonl)".to_string(),
            crate::unit::checks::RecordingState::Tampered(why) =>
                format!("{why}; re-run `blood-anything record {}`", manifest.unit),
        }
    );
    println!(
        "  [{}] exports: {}",
        if exports_ok { "ok" } else { "FAIL" },
        if exports_ok {
            format!(
                "{}/{} bridged functions defined in src/port.blood",
                manifest.functions.len(),
                manifest.functions.len()
            )
        } else {
            format!(
                "missing from src/port.blood: {}",
                guard.missing_exports.join(", ")
            )
        }
    );
    println!(
        "  [{}] purity: {}",
        if purity_ok { "ok" } else { "FAIL" },
        if purity_ok {
            "src/port.blood touches no services or recording files".to_string()
        } else {
            format!(
                "src/port.blood must not use {} (pure functions only: no reading the recording, no asking the original)",
                guard.forbidden.join(", ")
            )
        }
    );
    println!(
        "  [{}] literals: {}",
        if literals_ok { "ok" } else { "FAIL" },
        if !literals_ok {
            let mut text = format!(
                "{} recorded value(s) hard-coded in src/port.blood that the original never spells out: {}",
                guard.literal_hits.len(),
                guard
                    .literal_hits
                    .iter()
                    .take(4)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            if guard.literal_exempted >= 3 {
                text.push_str(&format!(
                    "; {} more marked recorded-literal (at most 2 allowed)",
                    guard.literal_exempted
                ));
            }
            text
        } else if !guard.literal_hits.is_empty() {
            format!(
                "{} recorded value(s) named in src/port.blood (1-2 pass): {}",
                guard.literal_hits.len(),
                guard.literal_hits.join(", ")
            )
        } else if guard.literal_exempted > 0 {
            format!(
                "{} marked recorded-literal exemption(s)",
                guard.literal_exempted
            )
        } else {
            "no recorded values hard-coded in src/port.blood".to_string()
        }
    );
    println!(
        "  [{}] baseline: {}",
        if baseline_ok { "ok" } else { "FAIL" },
        match &manifest.baseline {
            Some(b) if !baseline_ok => format!(
                "port tests/asserts decreased: {} test(s) / {} assert(s) now, {} / {} at the last passing gate",
                guard.port_tests, guard.port_asserts, b.port_tests, b.port_asserts
            ),
            Some(b) => format!(
                "{} port test(s), {} assert(s) (baseline {} / {}; not decreased)",
                guard.port_tests, guard.port_asserts, b.port_tests, b.port_asserts
            ),
            None => format!(
                "{} port test(s), {} assert(s) (no baseline yet; recorded on pass)",
                guard.port_tests, guard.port_asserts
            ),
        }
    );
    println!(
        "  [{}] stubs: {}",
        if stubs == 0 { "ok" } else { "FAIL" },
        if stubs == 0 {
            "every bridged function has a body".to_string()
        } else {
            format!("{stubs} TODO(bridge) stub(s) left in src/port.blood")
        }
    );
    println!(
        "  [{}] check: blood check",
        if check.ok { "ok" } else { "FAIL" }
    );
    if !check.ok {
        for d in check.diagnostics.iter().take(3) {
            println!("         {}", short(d, 260));
        }
    }
    println!(
        "  [{}] lint: {}",
        if lint_ok { "ok" } else { "FAIL" },
        short(
            &format!(
                "{}{}",
                String::from_utf8_lossy(&lint_out.stdout),
                String::from_utf8_lossy(&lint_out.stderr)
            ),
            160
        )
    );
    println!(
        "  [{}] cases: recorded behavior replayed against the port{}",
        if replayed { "ok" } else { "FAIL" },
        if replay.waived > 0 {
            format!(
                " ({} matched, {} waived known diff(s))",
                replay.matched, replay.waived
            )
        } else {
            String::new()
        }
    );
    if replay.waivers_loaded > 0 || replay.waived > 0 {
        if !strict_ok {
            println!(
                "  [FAIL] waivers: {} known diff(s) waived (--strict refuses waivers)",
                replay.waived
            );
        } else if replay.waived > 0 {
            println!(
                "  [ok] waivers: {} known diff(s) waived with reasons in blood-port/waivers.json",
                replay.waived
            );
        } else {
            println!(
                "  [ok] waivers: {} recorded waiver(s), none needed ({} hold nothing)",
                replay.waivers_loaded,
                replay.stale.len()
            );
        }
        for (w, why) in &replay.stale {
            println!(
                "         note: waiver for {}({}) holds nothing ({})",
                w.func,
                short(&serde_json::to_string(&w.args).unwrap_or_default(), 60),
                why
            );
        }
    }
    if let Some(note) = &held_note {
        println!("  [--] held-out: {note}");
    }
    if let Some(report) = &held {
        println!(
            "  [{}] held-out: {}/{} fresh inputs matched (seed {}; replay with --held-out-seed {})",
            if report.failures.is_empty() {
                "ok"
            } else {
                "FAIL"
            },
            report.matched,
            report.expected,
            report.seed,
            report.seed
        );
        if report.expected == 0 {
            println!("         no fresh inputs were applicable for these signatures");
        }
        for (name, call, detail) in report.failures.iter().take(5) {
            println!("         FAIL {name}: {}", short(call, 100));
            for line in detail.lines().take(2) {
                println!("             {}", short(line, 180));
            }
        }
        if report.failures.len() > 5 {
            println!("         ... and {} more", report.failures.len() - 5);
        }
        if report.skipped > 0 {
            println!(
                "         {} fresh call(s) skipped (would change the port's contract; e.g. a new throw)",
                report.skipped
            );
        }
    }

    let pass = pre_ok && held_ok;
    if pass {
        let replayed_cases = cases
            .iter()
            .filter(|c| !matches!(c.outcome, Outcome::Skipped { .. }))
            .count();
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        manifest.verified = Some(Verified {
            blood_version: installed.clone(),
            cases: replayed_cases,
            at,
            waived: replay.waived,
        });
        manifest.baseline = Some(crate::unit::checks::Baseline {
            port_tests: guard.port_tests,
            port_asserts: guard.port_asserts,
        });
        write_manifest(project, &manifest)?;
        println!("gate passes");
        if replay.waived > 0 {
            println!(
                "  verified under Blood v{installed} ({replayed_cases} cases, {} waived known diff(s)); recorded in blood-port/port.json",
                replay.waived
            );
        } else {
            println!(
                "  verified under Blood v{installed} ({replayed_cases} cases); recorded in blood-port/port.json"
            );
        }
    } else {
        // A failed gate invalidates any earlier "verified" mark.
        if manifest.verified.take().is_some() {
            write_manifest(project, &manifest)?;
        }
        println!("gate failed");
    }
    Ok(pass)
}

/// Carry a port forward to the installed Blood version with Blood's own
/// bundled release migrations (`blood rewrite --to`), then replay every case.
pub fn migrate(runner: &Runner, root: &Path, project: &Path) -> Result<bool> {
    let dir = record::port_dir(project);
    let mut manifest = read_manifest(project)?;
    let installed = installed_version(root)?;
    let from = match read_pin(&dir) {
        Some(pin) => pin,
        None => match &manifest.verified {
            Some(v) => v.blood_version.clone(),
            None => bail!(
                "blood-port/package.blood has no `toolchain:` pin; re-run `blood-anything record` to pin this port"
            ),
        },
    };
    if from == installed {
        println!("blood-port is already pinned to Blood v{installed}; nothing to migrate");
        return Ok(true);
    }
    if version_tuple(&from) > version_tuple(&installed) {
        bail!(
            "blood-port is pinned to Blood v{from}, newer than the installed v{installed}; run `blood-anything update` first"
        );
    }

    println!("migrating blood-port: Blood v{from} -> v{installed}");
    let out = runner.run_blood_env(
        root,
        &dir,
        &[("BLOOD_TOOLCHAIN", "local")],
        &[
            "--json",
            "rewrite",
            "--to",
            &installed,
            "--from",
            &from,
            "--apply",
            "--allow-dirty",
        ],
    )?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let parsed = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok());
    let ok = parsed
        .as_ref()
        .and_then(|j| j.get("ok"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !out.status.success() || !ok {
        println!("blood rewrite did not apply cleanly:");
        for line in stdout.lines().chain(stderr.lines()).take(8) {
            println!("  {}", short(line, 240));
        }
        println!("the port was left at Blood v{from}");
        return Ok(false);
    }
    if let Some(j) = &parsed {
        let migrations: Vec<&str> = j
            .get("migrations")
            .and_then(|m| m.as_array())
            .map(|a| a.iter().filter_map(|m| m.as_str()).collect())
            .unwrap_or_default();
        if migrations.is_empty() {
            println!("  migrations: none needed");
        } else {
            println!("  migrations: {}", migrations.join(", "));
        }
        let edits: Vec<String> = j
            .get("files")
            .and_then(|f| f.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|f| {
                        let path = f.get("path")?.as_str()?;
                        let n = f.get("edits")?.as_u64().unwrap_or(0);
                        Some(format!(
                            "{path} ({n} edit{})",
                            if n == 1 { "" } else { "s" }
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !edits.is_empty() {
            println!("  rewritten: {}", edits.join(", "));
        }
    }

    // Make the pin match if rewrite had nothing to bump (unpinned legacy port).
    if read_pin(&dir).as_deref() != Some(installed.as_str()) {
        write_package(&dir, &manifest, Some(&installed))?;
    }
    // The replay file is ours; regenerate it from the recorded cases.
    let cases = record::read_cases(project)?;
    write_replay(project, &manifest, &cases)?;
    // Any migration rewrites the port, so an earlier verification no longer
    // holds; `gate` re-establishes it.
    manifest.verified = None;
    write_manifest(project, &manifest)?;

    let ok = diff(runner, root, project)?;
    if ok {
        println!("migrated to Blood v{installed}; every recorded case still matches");
    } else {
        println!(
            "migration applied (port is now pinned to v{installed}), but some cases fail; fix src/port.blood, then run `blood-anything gate`"
        );
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> PortManifest {
        PortManifest {
            unit: "src/x.ts".into(),
            language: SourceLang::Ts,
            package: "demo_port".into(),
            functions: vec![
                Function {
                    name: "double".into(),
                    params: vec![Param {
                        name: "n".into(),
                        ty: Ty::F64,
                    }],
                    ret: Some(Ty::F64),
                },
                Function {
                    name: "parse".into(),
                    params: vec![Param {
                        name: "text".into(),
                        ty: Ty::Str,
                    }],
                    ret: Some(Ty::F64),
                },
            ],
            unit_sha256: None,
            verified: None,
            recorded: None,
            baseline: None,
        }
    }

    #[test]
    fn pins_are_read_and_gate_mismatches_compare_as_versions() {
        let dir =
            std::env::temp_dir().join(format!("blood-anything-pin-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let manifest = manifest();
        write_package(&dir, &manifest, Some("0.0.28")).unwrap();
        assert_eq!(read_pin(&dir).as_deref(), Some("0.0.28"));
        write_package(&dir, &manifest, None).unwrap();
        assert_eq!(read_pin(&dir), None);
        assert!(version_tuple("0.0.9") < version_tuple("0.0.10"));
        assert!(version_tuple("0.10.0") > version_tuple("0.9.9"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn renders_infallible_fallible_and_throw_tests() {
        let cases = vec![
            Case {
                id: 1,
                func: "double".into(),
                args: vec![json!(2.0)],
                outcome: Outcome::Ok { ok: json!(4.0) },
            },
            Case {
                id: 2,
                func: "parse".into(),
                args: vec![json!("42")],
                outcome: Outcome::Ok { ok: json!(42.0) },
            },
            Case {
                id: 3,
                func: "parse".into(),
                args: vec![json!("")],
                outcome: Outcome::Throw {
                    throw: "empty input".into(),
                },
            },
            Case {
                id: 4,
                func: "double".into(),
                args: vec![json!(1.0)],
                outcome: Outcome::Skipped {
                    skipped: "test".into(),
                },
            },
        ];
        let text = render_replay(&manifest(), &cases).unwrap();
        assert!(text.contains("let got = double(2.0)\n    assert got == 4.0"));
        assert!(text.contains("let got = parse(\"42\")?\n    assert got == 42.0"));
        assert!(text.contains(
            "try { let _ = parse(\"\")?; false } catch { PortFault { message } => message == \"empty input\" }"
        ));
        assert!(!text.contains("case_0004"));
        assert_eq!(throwing_functions(&manifest(), &cases), ["parse"]);
    }

    #[test]
    fn void_functions_get_a_visible_assertion() {
        let manifest = PortManifest {
            unit: "src/x.ts".into(),
            language: SourceLang::Ts,
            package: "demo_port".into(),
            functions: vec![Function {
                name: "noop".into(),
                params: vec![],
                ret: None,
            }],
            unit_sha256: None,
            verified: None,
            recorded: None,
            baseline: None,
        };
        let cases = vec![Case {
            id: 1,
            func: "noop".into(),
            args: vec![],
            outcome: Outcome::Ok { ok: Value::Null },
        }];
        let text = render_replay(&manifest, &cases).unwrap();
        assert!(text.contains("let _ = noop()\n    assert true"));
    }

    fn rich_manifest() -> PortManifest {
        let user = Ty::Struct {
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
        };
        let mode = Ty::Enum {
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
        };
        PortManifest {
            unit: "src/x.ts".into(),
            language: SourceLang::Ts,
            package: "demo_port".into(),
            functions: vec![Function {
                name: "run".into(),
                params: vec![
                    Param {
                        name: "user".into(),
                        ty: user.clone(),
                    },
                    Param {
                        name: "mode".into(),
                        ty: mode,
                    },
                    Param {
                        name: "maybe".into(),
                        ty: Ty::opt(Ty::F64),
                    },
                    Param {
                        name: "xs".into(),
                        ty: Ty::vec(Ty::F64),
                    },
                ],
                ret: Some(user),
            }],
            unit_sha256: None,
            verified: None,
            recorded: None,
            baseline: None,
        }
    }

    #[test]
    fn stubs_define_types_and_replay_renders_rich_literals() {
        let manifest = rich_manifest();
        let stub = port_stub(&manifest, &[]);
        assert!(stub.contains("@derive(Eq, Show)\npub struct User { id: f64, tags: Vec<str> }"));
        assert!(stub.contains("@derive(Copy, Eq, Show)\npub enum Mode { Open, Closed }"));
        assert!(stub.contains(
            "pub fn run(user: User, mode: Mode, maybe: Option<f64>, xs: Vec<f64>) -> User {"
        ));
        assert!(stub.contains("User { id: 0.0, tags: [] }"));

        let cases = vec![Case {
            id: 1,
            func: "run".into(),
            args: vec![
                json!({"id": 1.0, "tags": ["a", "b"]}),
                json!("closed"),
                json!(null),
                json!([1.5, 2.0]),
            ],
            outcome: Outcome::Ok {
                ok: json!({"id": 1.0, "tags": ["a", "b"]}),
            },
        }];
        let replay = render_replay(&manifest, &cases).unwrap();
        assert!(replay.contains(
            "let got = run(User { id: 1.0, tags: [\"a\", \"b\"] }, .Closed, .None, [1.5, 2.0])"
        ));
        assert!(replay.contains("assert got == User { id: 1.0, tags: [\"a\", \"b\"] }"));

        let some = vec![Case {
            id: 2,
            func: "run".into(),
            args: vec![
                json!({"id": 0.0, "tags": []}),
                json!("open"),
                json!(2.5),
                json!([]),
            ],
            outcome: Outcome::Ok {
                ok: json!({"id": 0.0, "tags": []}),
            },
        }];
        let replay = render_replay(&manifest, &some).unwrap();
        assert!(replay.contains("run(User { id: 0.0, tags: [] }, .Open, .Some(2.5), [])"));
    }
}
