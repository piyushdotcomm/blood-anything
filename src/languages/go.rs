//! Go source language: top-level `func Name(a T, ...) R {` with one result
//! (`string`, `float64`, `int`/`int64`, `bool`, slices of those) or none.
//!
//! The recorder is a generated `main.go` compiled with the unit (copied as
//! `package main` into the scratch folder) by `go build`, then run; it prints
//! one JSON line per call using Go's `encoding/json` (non-finite float results
//! are recorded as skipped, like Node/Python).

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use serde_json::Value;

use crate::toolchain::runner::{self, WslArg};
use crate::unit::bloodport::{Function, Param};
use crate::unit::types::Ty;

#[derive(Debug, Default)]
pub struct GoParse {
    pub functions: Vec<Function>,
    pub skipped: Vec<(String, String)>,
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn map_type(text: &str) -> Option<Ty> {
    let t = text.trim();
    match t {
        "string" => Some(Ty::Str),
        "float64" => Some(Ty::F64),
        "int" | "int64" => Some(Ty::I64),
        "bool" => Some(Ty::Bool),
        "[]string" => Some(Ty::vec(Ty::Str)),
        "[]float64" => Some(Ty::vec(Ty::F64)),
        "[]int" | "[]int64" => Some(Ty::vec(Ty::I64)),
        "[]bool" => Some(Ty::vec(Ty::Bool)),
        _ => None,
    }
}

/// Parse `func Name(params) result {` lines.
pub fn parse_functions(source: &str) -> GoParse {
    let mut out = GoParse::default();
    for raw in source.lines() {
        let line = raw.trim();
        let Some(rest) = line.strip_prefix("func ") else {
            continue;
        };
        let rest = rest.trim_start();
        if rest.starts_with('(') {
            continue; // methods
        }
        let Some(open) = rest.find('(') else {
            continue;
        };
        let name = rest[..open].trim().to_string();
        if name.is_empty() || !name.bytes().all(is_ident) {
            continue;
        }
        // Generics `func F[T any](...)` stay in Go.
        if name.contains('[') {
            out.skipped
                .push((name, "generic functions stay in Go".to_string()));
            continue;
        }
        let Some(close_rel) = rest[open..].find(')') else {
            continue;
        };
        let close = open + close_rel;
        let params_text = &rest[open + 1..close];
        let after = rest[close + 1..].trim();
        // Multiple results or named results: `(T, error)` / `(n int)` stay in Go.
        let ret_text: Option<String> = if after.is_empty() || !after.contains('{') {
            out.skipped.push((
                name,
                "multi-line or bodyless declarations stay in Go".to_string(),
            ));
            continue;
        } else {
            let before_brace = after.split('{').next().unwrap_or("").trim();
            if before_brace.is_empty() {
                None
            } else if before_brace.starts_with('(') {
                out.skipped.push((
                    name,
                    "multiple or named results stay in Go (return one value)".to_string(),
                ));
                continue;
            } else {
                Some(before_brace.to_string())
            }
        };

        // Parameters: Go allows `a, b float64` (shared type, groups).
        let mut params: Vec<Param> = Vec::new();
        let mut ok = true;
        let mut reason = String::new();
        if !params_text.trim().is_empty() {
            let mut parts: Vec<String> = Vec::new();
            let mut depth = 0i32;
            let mut current = String::new();
            for ch in params_text.chars() {
                match ch {
                    '[' | '(' => {
                        depth += 1;
                        current.push(ch);
                    }
                    ']' | ')' => {
                        depth -= 1;
                        current.push(ch);
                    }
                    ',' if depth == 0 => {
                        parts.push(std::mem::take(&mut current));
                    }
                    _ => current.push(ch),
                }
            }
            parts.push(current);
            let mut current_type: Option<String> = None;
            let mut reversed: Vec<(String, Ty)> = Vec::new();
            for part in parts.iter().rev() {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                let (pname, ptype) = match part.rsplit_once(char::is_whitespace) {
                    Some((n, t)) => {
                        current_type = Some(t.trim().to_string());
                        (n.trim().to_string(), t.trim().to_string())
                    }
                    None => match &current_type {
                        Some(t) => (part.to_string(), t.clone()),
                        None => {
                            ok = false;
                            reason = format!("unsupported parameter `{part}`");
                            break;
                        }
                    },
                };
                if pname.starts_with("...") {
                    ok = false;
                    reason = "variadic parameters stay in Go".to_string();
                    break;
                }
                if pname.is_empty() || !pname.bytes().all(is_ident) {
                    ok = false;
                    reason = format!("unsupported parameter `{part}`");
                    break;
                }
                match map_type(&ptype) {
                    Some(ty) => reversed.push((pname, ty)),
                    None => {
                        ok = false;
                        reason = format!(
                            "parameter `{pname}` has type `{ptype}` which stays in Go (use string, float64, int/int64, bool or slices of those)"
                        );
                        break;
                    }
                }
            }
            if !ok {
                out.skipped.push((name, reason));
                continue;
            }
            reversed.reverse();
            params = reversed
                .into_iter()
                .map(|(name, ty)| Param { name, ty })
                .collect();
        }
        if !ok {
            out.skipped.push((name, reason));
            continue;
        }

        let ret = match ret_text.as_deref() {
            None => None,
            Some(ty) => match map_type(ty) {
                Some(t) => Some(t),
                None => {
                    out.skipped.push((
                        name,
                        format!("return type `{ty}` stays in Go (use string, float64, int/int64, bool, slices of those, or no result)"),
                    ));
                    continue;
                }
            },
        };
        out.functions.push(Function { name, params, ret });
    }
    out
}

// ------------------------------------------------------------------ recorder

fn go_str_lit(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn arg_lit(ty: &Ty, value: &Value) -> Option<String> {
    match ty {
        Ty::Str => value.as_str().map(go_str_lit),
        Ty::F64 => value.as_f64().map(|x| {
            let s = format!("{x:?}");
            if s.contains('.') || s.contains('e') || s.contains('E') {
                s
            } else {
                format!("{s}.0")
            }
        }),
        Ty::I64 => value.as_i64().map(|n| format!("int64({n})")),
        Ty::Bool => value.as_bool().map(|b| b.to_string()),
        Ty::Vec { elem } => {
            let items = value.as_array()?;
            let elem_go = match elem.as_ref() {
                Ty::Str => "string",
                Ty::F64 => "float64",
                Ty::I64 => "int64",
                Ty::Bool => "bool",
                _ => return None,
            };
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                parts.push(arg_lit(elem, item)?);
            }
            Some(format!("[]{elem_go}{{{}}}", parts.join(", ")))
        }
        _ => None,
    }
}

const PRELUDE: &str = r#"package main

import (
	"encoding/json"
	"fmt"
	"math"
	"strconv"
)

func sjson(s string) string { b, _ := json.Marshal(s); return string(b) }
func fjson(v float64) string { if math.IsNaN(v) || math.IsInf(v, 0) { return "null" }; b, _ := json.Marshal(v); return string(b) }
func ijson(v int64) string { return strconv.FormatInt(v, 10) }
func bjson(v bool) string { if v { return "true" }; return "false" }
func sjarr(v []string) string { b, _ := json.Marshal(v); return string(b) }
func fjarr(v []float64) string { b, _ := json.Marshal(v); return string(b) }
func ijarr(v []int64) string { b, _ := json.Marshal(v); return string(b) }
func bjarr(v []bool) string { b, _ := json.Marshal(v); return string(b) }

func main() {
"#;

fn value_expr(ty: &Ty, expr: &str) -> Option<String> {
    match ty {
        Ty::Str => Some(format!("sjson({expr})")),
        Ty::F64 => Some(format!("fjson({expr})")),
        Ty::I64 => Some(format!("ijson(int64({expr}))")),
        Ty::Bool => Some(format!("bjson({expr})")),
        Ty::Vec { elem } => match elem.as_ref() {
            Ty::Str => Some(format!("sjarr({expr})")),
            Ty::F64 => Some(format!("fjarr({expr})")),
            Ty::I64 => Some(format!("ijarr({expr})")),
            Ty::Bool => Some(format!("bjarr({expr})")),
            _ => None,
        },
        _ => None,
    }
}

fn render_recorder(function: &Function, inputs: &[Vec<Value>]) -> Result<String> {
    let name = &function.name;
    let mut out = String::from(PRELUDE);
    for args in inputs {
        if args.len() != function.params.len() {
            bail!(
                "{name} takes {} argument(s), got {}",
                function.params.len(),
                args.len()
            );
        }
        let mut lits = Vec::new();
        for (param, value) in function.params.iter().zip(args) {
            let lit = arg_lit(&param.ty, value).ok_or_else(|| {
                anyhow::anyhow!(
                    "cannot express {value} as a Go literal for {}",
                    param.ty.blood()
                )
            })?;
            lits.push(lit);
        }
        let call = format!("{name}({})", lits.join(", "));
        let args_json = serde_json::to_string(args)?;
        out.push_str(&format!("\t{{\n\t\targs := {}\n", go_str_lit(&args_json)));
        match &function.ret {
            Some(Ty::F64) => {
                out.push_str(&format!("\t\tv := {call}\n"));
                out.push_str(&format!(
                    "\t\tif math.IsNaN(v) || math.IsInf(v, 0) {{\n\t\t\tfmt.Println(\"{{\\\"fn\\\":\\\"{name}\\\",\\\"args\\\":\" + args + \",\\\"outcome\\\":{{\\\"skipped\\\":\\\"non-finite result\\\"}}}}\")\n\t\t}} else {{\n\t\t\tfmt.Println(\"{{\\\"fn\\\":\\\"{name}\\\",\\\"args\\\":\" + args + \",\\\"outcome\\\":{{\\\"ok\\\":\" + fjson(v) + \"}}}}\")\n\t\t}}\n"
                ));
            }
            Some(ty) => {
                let expr = value_expr(ty, "v").ok_or_else(|| {
                    anyhow::anyhow!(
                        "return type {} cannot be serialised by the Go recorder",
                        ty.blood()
                    )
                })?;
                out.push_str(&format!("\t\tv := {call}\n"));
                out.push_str(&format!(
                    "\t\tfmt.Println(\"{{\\\"fn\\\":\\\"{name}\\\",\\\"args\\\":\" + args + \",\\\"outcome\\\":{{\\\"ok\\\":\" + {expr} + \"}}}}\")\n"
                ));
            }
            None => {
                out.push_str(&format!("\t\t{call}\n"));
                out.push_str(&format!(
                    "\t\tfmt.Println(\"{{\\\"fn\\\":\\\"{name}\\\",\\\"args\\\":\" + args + \",\\\"outcome\\\":{{\\\"ok\\\":null}}}}\")\n"
                ));
            }
        }
        out.push_str("\t}\n");
    }
    out.push_str("}\n");
    Ok(out)
}

fn rewrite_package_to_main(source: &str) -> String {
    let mut done = false;
    let mut out = String::new();
    for line in source.lines() {
        if !done && line.trim_start().starts_with("package ") {
            out.push_str("package main\n");
            done = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Build and run the generated Go recorder for one function; returns JSON lines.
pub fn run(
    project: &Path,
    root: &Path,
    unit_abs: &Path,
    function: &Function,
    inputs: &[Vec<Value>],
    tag: &str,
) -> Result<String> {
    let work = project
        .join(".blood-anything")
        .join("record")
        .join(format!("{tag}-go-{}", function.name));
    fs::create_dir_all(&work)?;
    let unit_source = fs::read_to_string(unit_abs)?;
    fs::write(work.join("unit.go"), rewrite_package_to_main(&unit_source))?;
    let src = render_recorder(function, inputs)?;
    fs::write(work.join("recorder.go"), src)?;

    if cfg!(windows) {
        let distro = runner::wsl_distro_name(root).ok_or_else(|| {
            anyhow::anyhow!("recording Go needs Go: no WSL distro found on Windows")
        })?;
        let build = runner::wsl_exec(
            &distro,
            "go",
            &[
                WslArg::Plain("build"),
                WslArg::Plain("-o"),
                WslArg::Path(&work.join("recorder_bin")),
                WslArg::Path(&work.join("recorder.go")),
                WslArg::Path(&work.join("unit.go")),
            ],
        )?;
        if !build.status.success() {
            bail!(
                "compiling the Go recorder for {} failed:\n{}",
                function.name,
                String::from_utf8_lossy(&build.stderr).trim()
            );
        }
        let run_out = runner::wsl_exec(
            &distro,
            &runner::win_to_wsl_path(&work.join("recorder_bin"))?,
            &[],
        )?;
        if !run_out.status.success() {
            bail!(
                "the Go recorder for {} exited with {:?}:\n{}",
                function.name,
                run_out.status.code(),
                String::from_utf8_lossy(&run_out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&run_out.stdout).into_owned())
    } else {
        let bin = work.join("recorder_bin");
        let build = Command::new("go")
            .args(["build", "-o"])
            .arg(&bin)
            .arg(work.join("recorder.go"))
            .arg(work.join("unit.go"))
            .current_dir(&work)
            .output()
            .map_err(|e| anyhow::anyhow!("`go` is not runnable: {e}"))?;
        if !build.status.success() {
            bail!(
                "compiling the Go recorder for {} failed:\n{}",
                function.name,
                String::from_utf8_lossy(&build.stderr).trim()
            );
        }
        let run_out = Command::new(&bin)
            .current_dir(project)
            .output()
            .map_err(|e| {
                anyhow::anyhow!("running the Go recorder for {} failed: {e}", function.name)
            })?;
        if !run_out.status.success() {
            bail!(
                "the Go recorder for {} exited with {:?}:\n{}",
                function.name,
                run_out.status.code(),
                String::from_utf8_lossy(&run_out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&run_out.stdout).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SRC: &str = r#"
package textkit

import "strings"

func Twice(n float64) float64 { return n * 2.0 }

func Clamp(n, lo, hi float64) float64 {
	if n < lo { return lo }
	if n > hi { return hi }
	return n
}

func Slugify(text string) string {
	return strings.ToLower(text)
}

func DoubleAll(xs []float64) []float64 { return xs }

func FirstOrNone(xs []int64) (int64, bool) { return 0, false }

func Unsupported(x int32) int32 { return x }

func (t TextKit) Method(n int) int { return n }
"#;

    #[test]
    fn parses_go_functions_including_grouped_params() {
        let r = parse_functions(SRC);
        let names: Vec<&str> = r.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Twice", "Clamp", "Slugify", "DoubleAll"]);
        let by = |n: &str| r.functions.iter().find(|f| f.name == n).unwrap();
        assert_eq!(by("Twice").params[0].ty, Ty::F64);
        let clamp = &by("Clamp");
        assert_eq!(clamp.params.len(), 3);
        assert_eq!(clamp.params[0].name, "n");
        assert_eq!(clamp.params[1].name, "lo");
        assert_eq!(clamp.params[2].ty, Ty::F64);
        assert_eq!(by("Slugify").ret, Some(Ty::Str));
        assert_eq!(by("DoubleAll").params[0].ty, Ty::vec(Ty::F64));
        let skipped: Vec<&str> = r.skipped.iter().map(|(n, _)| n.as_str()).collect();
        assert!(skipped.contains(&"FirstOrNone"), "{skipped:?}");
        assert!(skipped.contains(&"Unsupported"), "{skipped:?}");
    }

    #[test]
    fn builds_go_literals_and_recorder() {
        assert_eq!(arg_lit(&Ty::Str, &json!("a\"b")).unwrap(), "\"a\\\"b\"");
        assert_eq!(arg_lit(&Ty::F64, &json!(2.0)).unwrap(), "2.0");
        assert_eq!(arg_lit(&Ty::I64, &json!(-5)).unwrap(), "int64(-5)");
        assert_eq!(
            arg_lit(&Ty::vec(Ty::Str), &json!(["a", "b"])).unwrap(),
            "[]string{\"a\", \"b\"}"
        );
        let function = Function {
            name: "Twice".into(),
            params: vec![Param {
                name: "n".into(),
                ty: Ty::F64,
            }],
            ret: Some(Ty::F64),
        };
        let src = render_recorder(&function, &[vec![json!(2.0)]]).unwrap();
        assert!(src.contains("v := Twice(2.0)"));
        assert!(src.contains("fjson(v)"));
        assert!(src.contains("math.IsNaN(v)"));
    }
}
