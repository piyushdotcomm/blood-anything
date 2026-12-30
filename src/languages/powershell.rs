//! PowerShell source language: top-level `function Name { param([type]$x) }`
//! with typed parameters and a `# @return [type]` annotation in the comment
//! block directly above the function.
//!
//! The recorder is a small generated `recorder.ps1` run by `pwsh` (inside WSL
//! on Windows): it dot-sources the unit, calls each function with splatted
//! JSON arguments and records returns or `Exception.Message` for throws.

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use serde_json::Value;

use crate::toolchain::runner::{self, WslArg};
use crate::unit::bloodport::{Function, Param};
use crate::unit::types::Ty;

#[derive(Debug, Default)]
pub struct PwshParse {
    pub functions: Vec<Function>,
    pub skipped: Vec<(String, String)>,
}

fn map_type(text: &str) -> Option<Ty> {
    let t = text.trim();
    let t = t
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(t);
    let t = t.trim().to_ascii_lowercase();
    match t.as_str() {
        "double" => Some(Ty::F64),
        "int" | "int32" | "int64" | "long" => Some(Ty::I64),
        "string" => Some(Ty::Str),
        "bool" | "boolean" => Some(Ty::Bool),
        "double[]" => Some(Ty::vec(Ty::F64)),
        "int[]" | "int32[]" | "int64[]" | "long[]" => Some(Ty::vec(Ty::I64)),
        "string[]" => Some(Ty::vec(Ty::Str)),
        "bool[]" | "boolean[]" => Some(Ty::vec(Ty::Bool)),
        _ => None,
    }
}

/// Parse the `# @return [type]` annotation from a comment block.
fn return_type_from_comments(block: &[String]) -> Option<Option<String>> {
    for line in block {
        let text = line.trim().trim_start_matches('#').trim();
        if let Some(rest) = text.strip_prefix("@return") {
            let rest = rest.trim();
            let bare = rest
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(rest)
                .trim();
            if bare.eq_ignore_ascii_case("void") {
                return Some(None);
            }
            if let Some(stripped) = rest.strip_prefix('[')
                && let Some(close) = stripped.rfind(']')
            {
                return Some(Some(stripped[..close].trim().to_string()));
            }
            return Some(Some(
                rest.split_whitespace().next().unwrap_or("").to_string(),
            ));
        }
    }
    None
}

fn matching_paren(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (i, ch) in text[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parse top-level PowerShell functions into `Function`s.
pub fn parse_functions(source: &str) -> PwshParse {
    let mut out = PwshParse::default();
    let lines: Vec<&str> = source.lines().collect();
    let mut comment: Vec<String> = Vec::new();
    let mut idx = 0usize;
    while idx < lines.len() {
        let line = lines[idx].trim_end();
        idx += 1;
        if line.starts_with('#') {
            comment.push(line.to_string());
            continue;
        }
        if !line.starts_with("function ") {
            if !line.trim().is_empty() {
                comment.clear();
            }
            continue;
        }
        let rest = line["function ".len()..].trim_start();
        let name_end = rest
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_' || *c == '-'))
            .map(|(i, _)| i)
            .unwrap_or(rest.len());
        let name = rest[..name_end].to_string();
        let comments = std::mem::take(&mut comment);
        let ret = match return_type_from_comments(&comments) {
            None => {
                out.skipped
                    .push((name, "no `# @return [type]` annotation".to_string()));
                continue;
            }
            Some(None) => None,
            Some(Some(text)) => match map_type(&text) {
                Some(t) => Some(t),
                None => {
                    out.skipped.push((
                        name,
                        format!("return type `[{text}]` stays in PowerShell (use [double], [int64], [string], [bool], arrays of those or [void])"),
                    ));
                    continue;
                }
            },
        };
        let after_name = rest[name_end..].trim_start();
        // `function F([double]$x)` has parameters inline; otherwise find the
        // `param(...)` block in the lines immediately following the header.
        let params_text: Option<String> = if after_name.starts_with('(') {
            matching_paren(after_name, 0).map(|close| after_name[1..close].to_string())
        } else {
            let mut found = None;
            let mut j = idx;
            while j < lines.len() && !lines[j].trim_start().starts_with("function ") {
                if let Some(pos) = lines[j].find("param(") {
                    let tail = &lines[j][pos + "param".len()..];
                    if let Some(close) = matching_paren(tail, 0) {
                        found = Some(tail[1..close].to_string());
                    }
                    break;
                }
                j += 1;
            }
            found
        };
        let Some(params_text) = params_text else {
            out.skipped.push((name, "no param(...) block".to_string()));
            continue;
        };
        match parse_params(&params_text) {
            Ok(params) => out.functions.push(Function { name, params, ret }),
            Err(why) => out.skipped.push((name, why)),
        }
    }
    out
}

fn parse_params(params_text: &str) -> Result<Vec<Param>, String> {
    let mut params = Vec::new();
    for part in params_text.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if part.contains('=') {
            return Err(format!(
                "parameter `{part}` has a default value; defaults stay in PowerShell"
            ));
        }
        if part.contains("Validate") || part.contains("[switch]") || part.contains("[Parameter") {
            return Err(format!(
                "parameter `{part}` uses attributes/switches that stay in PowerShell"
            ));
        }
        let Some(stripped) = part.strip_prefix('[') else {
            return Err(format!("parameter `{part}` has no [type] declaration"));
        };
        let Some(dollar) = stripped.find('$') else {
            return Err(format!("parameter `{part}` has no $name"));
        };
        let ty_raw = stripped[..dollar].trim();
        let ty = ty_raw.strip_suffix(']').unwrap_or(ty_raw).trim();
        let pname = stripped[dollar + 1..].trim();
        if ty.is_empty()
            || pname.is_empty()
            || !pname
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(format!("unsupported parameter `{part}`"));
        }
        match map_type(ty) {
            Some(t) => params.push(Param {
                name: pname.to_string(),
                ty: t,
            }),
            None => {
                return Err(format!(
                    "parameter `{pname}` has type `[{ty}]` which stays in PowerShell (use [double], [int64], [string], [bool] or arrays)"
                ));
            }
        }
    }
    Ok(params)
}

// ------------------------------------------------------------------ recorder

pub const RECORDER_PS1: &str = r#"param(
    [string]$UnitPath,
    [string]$InputsPath,
    [string]$OutPath,
    [string]$FnName
)
$ErrorActionPreference = 'Stop'
. $UnitPath
$raw = [System.IO.File]::ReadAllText($InputsPath, [System.Text.Encoding]::UTF8)
$inputs = ConvertFrom-Json -InputObject $raw -NoEnumerate
$lines = [System.Collections.Generic.List[string]]::new()
foreach ($argList in $inputs) {
    $argsArray = @($argList)
    try {
        $result = & $FnName @argsArray
        $outcome = [ordered]@{ ok = $result }
    } catch {
        $outcome = [ordered]@{ throw = $_.Exception.Message }
    }
    $line = [ordered]@{ fn = $FnName; args = $argList; outcome = $outcome } | ConvertTo-Json -Compress -Depth 8
    $lines.Add($line)
}
[System.IO.File]::WriteAllLines($OutPath, $lines, [System.Text.UTF8Encoding]::new($false))
"#;

/// Run the PowerShell recorder for one function; returns JSON lines.
pub fn run(
    project: &Path,
    root: &Path,
    unit_abs: &Path,
    function: &Function,
    inputs: &[Vec<Value>],
    tag: &str,
) -> Result<String> {
    let work = project.join(".blood-anything").join("record");
    fs::create_dir_all(&work)?;
    let recorder = work.join("recorder.ps1");
    fs::write(&recorder, RECORDER_PS1)?;
    let inputs_path = work.join(format!("{tag}-ps-inputs-{}.json", function.name));
    let out_path = work.join(format!("{tag}-ps-out-{}.jsonl", function.name));
    fs::write(&inputs_path, serde_json::to_vec(inputs)?)?;
    let _ = fs::remove_file(&out_path);

    let output = if cfg!(windows) {
        let distro = runner::wsl_distro_name(root).ok_or_else(|| {
            anyhow::anyhow!("recording PowerShell needs pwsh 7: no WSL distro found on Windows")
        })?;
        runner::wsl_exec(
            &distro,
            "pwsh",
            &[
                WslArg::Plain("-NoProfile"),
                WslArg::Plain("-NonInteractive"),
                WslArg::Plain("-File"),
                WslArg::Path(&recorder),
                WslArg::Plain("-UnitPath"),
                WslArg::Path(unit_abs),
                WslArg::Plain("-InputsPath"),
                WslArg::Path(&inputs_path),
                WslArg::Plain("-OutPath"),
                WslArg::Path(&out_path),
                WslArg::Plain("-FnName"),
                WslArg::Plain(&function.name),
            ],
        )?
    } else {
        Command::new("pwsh")
            .args(["-NoProfile", "-NonInteractive", "-File"])
            .arg(&recorder)
            .arg("-UnitPath")
            .arg(unit_abs)
            .arg("-InputsPath")
            .arg(&inputs_path)
            .arg("-OutPath")
            .arg(&out_path)
            .arg("-FnName")
            .arg(&function.name)
            .current_dir(project)
            .output()
            .map_err(|e| anyhow::anyhow!("`pwsh` is not runnable: {e}"))?
    };
    if !output.status.success() {
        bail!(
            "recording {} failed:\n{}",
            function.name,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(fs::read_to_string(&out_path).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
# @return [double]
function Twice {
    param([double]$n)
    return $n * 2.0
}

# @return [string]
function Slugify {
    param([string]$text)
    return $text
}

# @return [int64]
function CountWords {
    param([string]$text)
    return 1
}

# @return [double[]]
function DoubleAll {
    param([double[]]$xs)
    return ,$xs
}

# @return [void]
function Noop {
    param()
}

function NoAnnotation {
    param([double]$n)
    return $n
}

# @return [hashtable]
function BadReturn {
    param([double]$n)
    return @{}
}

# @return [double]
function Inline([double]$a, [double]$b) {
    return $a + $b
}
"#;

    #[test]
    fn parses_powershell_functions_and_reports_the_rest() {
        let r = parse_functions(SRC);
        let names: Vec<&str> = r.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Twice",
                "Slugify",
                "CountWords",
                "DoubleAll",
                "Noop",
                "Inline"
            ]
        );
        let by = |n: &str| r.functions.iter().find(|f| f.name == n).unwrap();
        assert_eq!(by("Twice").params[0].ty, Ty::F64);
        assert_eq!(by("Slugify").ret, Some(Ty::Str));
        assert_eq!(by("CountWords").ret, Some(Ty::I64));
        assert_eq!(by("DoubleAll").params[0].ty, Ty::vec(Ty::F64));
        assert_eq!(by("Noop").ret, None);
        assert_eq!(by("Inline").params.len(), 2);
        let skipped: Vec<&str> = r.skipped.iter().map(|(n, _)| n.as_str()).collect();
        assert!(skipped.contains(&"NoAnnotation"), "{skipped:?}");
        assert!(skipped.contains(&"BadReturn"), "{skipped:?}");
    }
}
