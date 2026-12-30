//! Recording: run the original unit's functions on generated inputs and store
//! what each call returned or threw. The language plugin supplies signatures
//! and the runtime; everything else (inputs, cases, manifest, Blood stubs) is
//! shared.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::languages::python;
use crate::languages::ts;
use crate::toolchain::runner;
use crate::unit::bloodport::{self, PortManifest};
use crate::unit::types::{self, SourceLang};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Outcome {
    Skipped { skipped: String },
    Ok { ok: Value },
    Throw { throw: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Case {
    pub id: u64,
    #[serde(rename = "fn")]
    pub func: String,
    pub args: Vec<Value>,
    pub outcome: Outcome,
}

#[derive(Debug, Default)]
pub struct RecordSummary {
    pub cases: usize,
    pub threw: usize,
    pub skipped: usize,
    pub per_fn: Vec<(String, usize)>,
}

pub fn port_dir(project: &Path) -> PathBuf {
    project.join("blood-port")
}

pub fn cases_path(project: &Path) -> PathBuf {
    port_dir(project).join("cases.jsonl")
}

pub fn read_cases(project: &Path) -> Result<Vec<Case>> {
    let path = cases_path(project);
    let text = fs::read_to_string(&path).with_context(|| {
        format!(
            "no recordings yet at {} (run `blood-anything record <file>` first)",
            path.display()
        )
    })?;
    let mut cases = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let case: Case = serde_json::from_str(line)
            .with_context(|| format!("{}:{} is not a recorded case", path.display(), i + 1))?;
        cases.push(case);
    }
    Ok(cases)
}

pub fn write_cases(project: &Path, cases: &[Case]) -> Result<()> {
    let path = cases_path(project);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = String::new();
    for case in cases {
        out.push_str(&serde_json::to_string(case)?);
        out.push('\n');
    }
    fs::write(&path, out)?;
    Ok(())
}

/// Is `node` on PATH? Returns its version line.
pub fn node_version() -> Result<String> {
    let out = Command::new("node")
        .arg("--version")
        .output()
        .context("`node` is not on PATH; install Node.js 22.12 or newer to record TypeScript/JavaScript units")?;
    if !out.status.success() {
        bail!(
            "node --version failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[derive(Debug, Clone)]
pub struct RecordedCall {
    pub args: Vec<Value>,
    pub outcome: Outcome,
}

/// Run the source language's recorder for one function on `inputs` and return
/// the calls with outcomes validated against the declared return type. `tag`
/// keeps temporary file names apart (`record` vs held-out/fuzz runs).
pub fn run_recorder(
    project: &Path,
    root: &Path,
    lang: SourceLang,
    unit_abs: &Path,
    function: &crate::unit::bloodport::Function,
    inputs: &[Vec<Value>],
    tag: &str,
) -> Result<Vec<RecordedCall>> {
    let work = project.join(".blood-anything").join("record");
    fs::create_dir_all(&work)?;
    let inputs_path = work.join(format!("{tag}-inputs-{}.json", function.name));
    let out_path = work.join(format!("{tag}-out-{}.jsonl", function.name));
    fs::write(&inputs_path, serde_json::to_vec(inputs)?)?;
    let _ = fs::remove_file(&out_path);

    let text: String = match lang {
        SourceLang::Ts => {
            let _ = node_version()?;
            let recorder = work.join("recorder.mjs");
            fs::write(&recorder, ts::RECORDER_JS)?;
            let output = Command::new("node")
                .arg(&recorder)
                .arg(unit_abs)
                .arg(&function.name)
                .arg(&inputs_path)
                .arg(&out_path)
                .current_dir(project)
                .output()
                .context("running node recorder")?;
            if !output.status.success() {
                bail!(
                    "recording {} failed:\n{}",
                    function.name,
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            fs::read_to_string(&out_path)
                .with_context(|| format!("recorder produced no output for {}", function.name))?
        }
        SourceLang::Python => {
            let host = runner::python_host(root).ok_or_else(|| {
                anyhow!(
                    "recording Python needs python3: on Windows install a WSL distro (Ubuntu); on Linux/macOS have python3 on PATH"
                )
            })?;
            let recorder = work.join("recorder.py");
            fs::write(&recorder, python::RECORDER_PY)?;
            let output = host
                .run(
                    &recorder,
                    &[unit_abs, &inputs_path, &out_path],
                    &[function.name.as_str()],
                )
                .context("running the Python recorder")?;
            if !output.status.success() {
                bail!(
                    "recording {} failed:\n{}",
                    function.name,
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            fs::read_to_string(&out_path)
                .with_context(|| format!("recorder produced no output for {}", function.name))?
        }
        SourceLang::Rust => crate::languages::rust::run(project, unit_abs, function, inputs, tag)?,
        SourceLang::Java => crate::languages::java::run(project, unit_abs, function, inputs, tag)?,
        SourceLang::C => crate::languages::c::run(project, unit_abs, function, inputs, tag)?,
        SourceLang::Go => {
            crate::languages::go::run(project, root, unit_abs, function, inputs, tag)?
        }
        SourceLang::Ruby => {
            crate::languages::ruby::run(project, root, unit_abs, function, inputs, tag)?
        }
        SourceLang::Php => {
            crate::languages::php::run(project, root, unit_abs, function, inputs, tag)?
        }
        SourceLang::Csharp => {
            crate::languages::csharp::run(project, unit_abs, function, inputs, tag)?
        }
        SourceLang::Kotlin => {
            crate::languages::kotlin::run(project, root, unit_abs, function, inputs, tag)?
        }
        SourceLang::Powershell => {
            crate::languages::powershell::run(project, root, unit_abs, function, inputs, tag)?
        }
        SourceLang::Swift => {
            crate::languages::swift::run(project, root, unit_abs, function, inputs, tag)?
        }
    };
    let mut calls = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        #[derive(Deserialize)]
        struct Raw {
            args: Vec<Value>,
            outcome: Outcome,
        }
        let raw: Raw = serde_json::from_str(line).with_context(|| {
            format!(
                "recorder wrote an unexpected line for {}: {line}",
                function.name
            )
        })?;
        let outcome = match raw.outcome {
            Outcome::Ok { ok } => match &function.ret {
                Some(ty) if ty.matches(&ok) => Outcome::Ok { ok },
                None if ok.is_null() => Outcome::Ok { ok },
                Some(ty) => Outcome::Skipped {
                    skipped: format!("returned {ok} where {} was declared", ty.blood()),
                },
                None => Outcome::Skipped {
                    skipped: format!("returned a value ({ok}) where void was declared"),
                },
            },
            other => other,
        };
        calls.push(RecordedCall {
            args: raw.args,
            outcome,
        });
    }
    let _ = fs::remove_file(&inputs_path);
    let _ = fs::remove_file(&out_path);
    Ok(calls)
}

/// Record `unit` (relative to `project`) into `blood-port/cases.jsonl`.
/// Returns the manifest written to `blood-port/port.json`.
pub fn record(
    project: &Path,
    unit: &Path,
    only: &[String],
    root: &Path,
    inputs_file: Option<&Path>,
    test_command: Option<&[String]>,
) -> Result<(PortManifest, RecordSummary)> {
    let unit_abs = if unit.is_absolute() {
        unit.to_path_buf()
    } else {
        project.join(unit)
    };
    let unit_abs = unit_abs
        .canonicalize()
        .with_context(|| format!("cannot find unit {}", unit.display()))?;
    let lang = SourceLang::from_extension(&unit_abs).ok_or_else(|| {
        anyhow!(
            "unsupported source file `{}`: {} (supported: .ts, .js, .mjs, .cjs, .py, .rs, .java, .c, .go, .rb, .php, .cs, .kt, .ps1, .swift)",
            unit.display(),
            SourceLang::Ts.label()
        )
    })?;
    let source = fs::read_to_string(&unit_abs)?;

    let py_host = if lang == SourceLang::Python {
        Some(runner::python_host(root).ok_or_else(|| {
            anyhow!(
                "recording Python needs python3: on Windows install a WSL distro (Ubuntu); on Linux/macOS have python3 on PATH"
            )
        })?)
    } else {
        None
    };

    let (functions, skipped) = match lang {
        SourceLang::Ts => {
            let parsed = ts::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
        SourceLang::Python => {
            python::parse_functions(project, &unit_abs, py_host.as_ref().unwrap())?
        }
        SourceLang::Rust => {
            let parsed = crate::languages::rust::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
        SourceLang::Java => {
            let parsed = crate::languages::java::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
        SourceLang::C => {
            let parsed = crate::languages::c::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
        SourceLang::Go => {
            let parsed = crate::languages::go::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
        SourceLang::Ruby => {
            let parsed = crate::languages::ruby::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
        SourceLang::Php => {
            let parsed = crate::languages::php::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
        SourceLang::Csharp => {
            let parsed = crate::languages::csharp::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
        SourceLang::Kotlin => {
            let parsed = crate::languages::kotlin::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
        SourceLang::Powershell => {
            let parsed = crate::languages::powershell::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
        SourceLang::Swift => {
            let parsed = crate::languages::swift::parse_functions(&source);
            (parsed.functions, parsed.skipped)
        }
    };
    let functions: Vec<_> = functions
        .into_iter()
        .filter(|f| only.is_empty() || only.iter().any(|name| name == &f.name))
        .collect();
    for (name, reason) in &skipped {
        if only.is_empty() || only.iter().any(|n| n == name) {
            println!("  stays in {}: {name} ({reason})", lang.label());
        }
    }
    if let Some(missing) = only
        .iter()
        .find(|n| !functions.iter().any(|f| &f.name == *n))
    {
        bail!(
            "no supported exported function named `{missing}` in {}",
            unit.display()
        );
    }
    if functions.is_empty() {
        bail!(
            "no bridgeable functions in {} (supported types: str/string, number/int/float, bool, lists, records, options, string-literal unions)",
            unit.display()
        );
    }

    if lang == SourceLang::Ts {
        let _ = node_version()?;
    }
    // Extra inputs from --inputs FILE: a JSON array (or single object) of
    // { "fn": "<function>", "args": [...] } rows, merged with generated inputs.
    let mut extra: std::collections::HashMap<String, Vec<Vec<Value>>> =
        std::collections::HashMap::new();
    if let Some(path) = inputs_file {
        let text = fs::read_to_string(path)
            .with_context(|| format!("reading inputs file {}", path.display()))?;
        let value: Value = serde_json::from_str(&text)
            .with_context(|| format!("{} is not valid JSON", path.display()))?;
        let rows: Vec<Value> = match value {
            Value::Array(rows) => rows,
            object @ Value::Object(_) => vec![object],
            _ => bail!(
                "{} must be a JSON array of {{\"fn\", \"args\"}} rows or one such object",
                path.display()
            ),
        };
        for (i, row) in rows.iter().enumerate() {
            let object = row
                .as_object()
                .ok_or_else(|| anyhow!("{} row {}: expected an object", path.display(), i + 1))?;
            let function = object.get("fn").and_then(|v| v.as_str()).ok_or_else(|| {
                anyhow!(
                    "{} row {}: missing string field `fn`",
                    path.display(),
                    i + 1
                )
            })?;
            let args = object
                .get("args")
                .and_then(|v| v.as_array())
                .ok_or_else(|| {
                    anyhow!(
                        "{} row {}: missing array field `args`",
                        path.display(),
                        i + 1
                    )
                })?;
            extra
                .entry(function.to_string())
                .or_default()
                .push(args.clone());
        }
    }

    // from-tests: run the original's own test command with a Python import
    // hook that wraps the unit's public functions and logs their calls.
    if let Some(command) = test_command {
        if lang != SourceLang::Python {
            bail!(
                "record --from-tests supports Python units for now; for other languages pass `--inputs rows.json` or use `blood-anything fuzz`"
            );
        }
        let command = command
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        if command.is_empty() {
            bail!(
                "--from-tests needs a test command after `--` (for example: `--from-tests -- python3 -m unittest discover -s tests`)"
            );
        }
        let host = py_host
            .as_ref()
            .ok_or_else(|| anyhow!("recording Python needs python3"))?;
        let hook_dir = project
            .join(".blood-anything")
            .join("record")
            .join("py-hook");
        fs::create_dir_all(&hook_dir)?;
        fs::write(hook_dir.join("sitecustomize.py"), python::SITE_CUSTOMIZE_PY)?;
        let capture = project
            .join(".blood-anything")
            .join("record")
            .join("from-tests.jsonl");
        let _ = fs::remove_file(&capture);
        let project_abs = project
            .canonicalize()
            .unwrap_or_else(|_| project.to_path_buf());
        let status_out = match host {
            runner::PythonHost::Wsl { distro } => {
                let script = "set -e\ncd \"$1\"; shift\nexport PYTHONPATH=\"$1${PYTHONPATH:+:$PYTHONPATH}\"; shift\nexport BLOOD_ANYTHING_CAPTURE=\"$1\"; shift\nexport BLOOD_ANYTHING_UNIT=\"$1\"; shift\nexec \"$@\"\n";
                let mut args: Vec<runner::WslArg> = vec![
                    runner::WslArg::Path(&project_abs),
                    runner::WslArg::Path(&hook_dir),
                    runner::WslArg::Path(&capture),
                    runner::WslArg::Path(&unit_abs),
                ];
                for part in &command {
                    args.push(runner::WslArg::Plain(part.as_str()));
                }
                runner::wsl_bash_args(distro, script, &args)?
            }
            runner::PythonHost::Native => {
                let mut path_value = std::ffi::OsString::from(&hook_dir);
                path_value.push(if cfg!(windows) { ";" } else { ":" });
                if let Some(existing) = std::env::var_os("PYTHONPATH") {
                    path_value.push(existing);
                }
                Command::new(&command[0])
                    .args(&command[1..])
                    .current_dir(&project_abs)
                    .env("PYTHONPATH", path_value)
                    .env("BLOOD_ANYTHING_CAPTURE", &capture)
                    .env("BLOOD_ANYTHING_UNIT", &unit_abs)
                    .output()
                    .context("running the test command")?
            }
        };
        if !status_out.status.success() {
            bail!(
                "the test command exited with {:?}; fix the tests first:\n{}",
                status_out.status.code(),
                String::from_utf8_lossy(&status_out.stderr).trim()
            );
        }
        let text = fs::read_to_string(&capture).unwrap_or_default();
        let mut kept = 0usize;
        let mut dropped = 0usize;
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let Ok(row) = serde_json::from_str::<Value>(line) else {
                dropped += 1;
                continue;
            };
            let Some(fname) = row.get("fn").and_then(|v| v.as_str()) else {
                dropped += 1;
                continue;
            };
            let Some(args) = row.get("args").and_then(|v| v.as_array()) else {
                dropped += 1;
                continue;
            };
            let Some(function) = functions.iter().find(|f| f.name == fname) else {
                dropped += 1;
                continue;
            };
            let valid = args.len() == function.params.len()
                && args
                    .iter()
                    .zip(&function.params)
                    .all(|(value, param)| param.ty.matches(value));
            if !valid {
                dropped += 1;
                continue;
            }
            extra
                .entry(fname.to_string())
                .or_default()
                .push(args.clone());
            kept += 1;
        }
        if kept == 0 && dropped == 0 {
            bail!(
                "the test command ran but never imported {} (no calls were captured)",
                unit.display()
            );
        }
        println!("  captured {kept} call(s) from the test command ({dropped} skipped)");
    }

    let mut cases: Vec<Case> = Vec::new();
    let mut summary = RecordSummary::default();
    let mut next_id: u64 = 1;

    for function in &functions {
        let param_tys: Vec<types::Ty> = function.params.iter().map(|p| p.ty.clone()).collect();
        let mut inputs = types::generate_inputs(&param_tys);
        if let Some(rows) = extra.remove(&function.name) {
            let mut seen: std::collections::HashSet<String> = inputs
                .iter()
                .map(|a| serde_json::to_string(a).unwrap_or_default())
                .collect();
            for (i, row) in rows.iter().enumerate() {
                if row.len() != function.params.len() {
                    bail!(
                        "inputs row {} for {} has {} argument(s), expected {}",
                        i + 1,
                        function.name,
                        row.len(),
                        function.params.len()
                    );
                }
                for (value, param) in row.iter().zip(&function.params) {
                    if !param.ty.matches(value) {
                        bail!(
                            "inputs row {}: value {value} for `{}` of {} does not match type {}",
                            i + 1,
                            param.name,
                            function.name,
                            param.ty.blood()
                        );
                    }
                }
                let key = serde_json::to_string(row).unwrap_or_default();
                if seen.insert(key) {
                    inputs.push(row.clone());
                }
            }
        }
        let calls = run_recorder(project, root, lang, &unit_abs, function, &inputs, "record")?;
        let mut fn_cases = 0usize;
        for call in calls {
            if let Outcome::Skipped { skipped } = &call.outcome {
                println!("  skipped a case of {}: {skipped}", function.name);
                summary.skipped += 1;
                continue;
            }
            let threw = matches!(call.outcome, Outcome::Throw { .. });
            cases.push(Case {
                id: next_id,
                func: function.name.clone(),
                args: call.args,
                outcome: call.outcome,
            });
            next_id += 1;
            fn_cases += 1;
            summary.cases += 1;
            if threw {
                summary.threw += 1;
            }
        }
        summary.per_fn.push((function.name.clone(), fn_cases));
    }
    if !extra.is_empty() {
        let mut names: Vec<&String> = extra.keys().collect();
        names.sort();
        bail!(
            "inputs file names function(s) not in this unit: {}",
            names
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    let project_name = project
        .canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "unit".to_string());
    let package = package_name(&project_name);
    let unit_rel = unit_abs
        .strip_prefix(
            project
                .canonicalize()
                .unwrap_or_else(|_| project.to_path_buf()),
        )
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| unit.to_string_lossy().replace('\\', "/"));

    let installed_version = crate::toolchain::current_toolchain(root)
        .ok()
        .map(|tc| tc.version);
    let unit_sha256 = crate::toolchain::sha256_hex(&unit_abs)?;
    let mut manifest = PortManifest {
        unit: unit_rel,
        language: lang,
        package,
        functions,
        unit_sha256: Some(unit_sha256),
        verified: None,
        recorded: None,
        baseline: None,
    };

    let dir = port_dir(project);
    fs::create_dir_all(dir.join("src"))?;
    // Keep an existing pin: re-recording does not silently carry a port to a
    // newer compiler; `blood-anything migrate` does that. An unpinned legacy
    // scaffold gets pinned to the installed compiler.
    match bloodport::read_pin(&dir) {
        Some(pin) => {
            if let Some(installed) = &installed_version
                && &pin != installed
            {
                println!(
                    "  note: this port is pinned to Blood v{pin}, installed is v{installed}; run `blood-anything migrate`"
                );
            }
        }
        None => bloodport::write_package(&dir, &manifest, installed_version.as_deref())?,
    }
    write_cases(project, &cases)?;

    let port = dir.join("src").join("port.blood");
    if !port.exists() {
        let throwing: Vec<String> = cases
            .iter()
            .filter(|c| matches!(c.outcome, Outcome::Throw { .. }))
            .map(|c| c.func.clone())
            .collect();
        fs::write(&port, bloodport::port_stub(&manifest, &throwing))?;
    }
    // Seal the recorded lines so later edits or deletions of cases.jsonl fail
    // the recording check (appended lines from `fuzz --keep` stay legal).
    manifest.recorded = Some(crate::unit::checks::seal_cases(&cases));
    bloodport::write_manifest(project, &manifest)?;
    bloodport::write_replay(project, &manifest, &cases)?;

    Ok((manifest, summary))
}

/// `my slug-app` -> `my_slug_app_port`.
pub fn package_name(project: &str) -> String {
    let mut name: String = project
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    while name.contains("__") {
        name = name.replace("__", "_");
    }
    let name = name.trim_matches('_').to_string();
    let mut name = if name.is_empty() {
        "unit".to_string()
    } else {
        name
    };
    if name
        .chars()
        .next()
        .map(|c| c.is_ascii_digit())
        .unwrap_or(false)
    {
        name.insert_str(0, "p_");
    }
    format!("{name}_port")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_are_valid_blood_identifiers() {
        assert_eq!(package_name("My Slug-App!"), "my_slug_app_port");
        assert_eq!(package_name("123abc"), "p_123abc_port");
        assert_eq!(package_name("---"), "unit_port");
        assert_eq!(package_name("textkit"), "textkit_port");
    }

    #[test]
    fn source_language_comes_from_the_extension() {
        assert_eq!(
            SourceLang::from_extension(Path::new("src/textkit.ts")),
            Some(SourceLang::Ts)
        );
        assert_eq!(
            SourceLang::from_extension(Path::new("src/textkit.py")),
            Some(SourceLang::Python)
        );
        assert_eq!(
            SourceLang::from_extension(Path::new("src/textkit.rs")),
            Some(SourceLang::Rust)
        );
        assert_eq!(
            SourceLang::from_extension(Path::new("src/textkit.go")),
            Some(SourceLang::Go)
        );
        assert_eq!(
            SourceLang::from_extension(Path::new("src/textkit.rb")),
            Some(SourceLang::Ruby)
        );
        assert_eq!(
            SourceLang::from_extension(Path::new("src/textkit.php")),
            Some(SourceLang::Php)
        );
        assert_eq!(
            SourceLang::from_extension(Path::new("src/TextKit.cs")),
            Some(SourceLang::Csharp)
        );
        assert_eq!(SourceLang::from_extension(Path::new("src/notes.txt")), None);
    }
}
