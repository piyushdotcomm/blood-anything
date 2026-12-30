//! Ruby source language: top-level `def name(args)` typed by YARD tags in the
//! comment block directly above it (`@param name [String]`, `@return [String]`).
//!
//! The recorder is a small generated Ruby script loaded with `ruby` (inside
//! WSL on Windows): it loads the unit, calls each function with the JSON
//! arguments, and records return values or `e.message` for exceptions.

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use serde_json::Value;

use crate::toolchain::runner::{self, WslArg};
use crate::unit::bloodport::{Function, Param};
use crate::unit::types::Ty;

#[derive(Debug, Default)]
pub struct RubyParse {
    pub functions: Vec<Function>,
    pub skipped: Vec<(String, String)>,
}

fn map_type(text: &str) -> Option<Ty> {
    let t = text.trim();
    // Union with nil -> Option<T>.
    if let Some((a, b)) = t.split_once(',') {
        let (a, b) = (a.trim(), b.trim());
        if b == "nil" {
            return map_type(a).map(Ty::opt);
        }
        if a == "nil" {
            return map_type(b).map(Ty::opt);
        }
        return None;
    }
    match t {
        "String" => Some(Ty::Str),
        "Integer" => Some(Ty::I64),
        "Float" => Some(Ty::F64),
        "Boolean" | "TrueClass" | "FalseClass" => Some(Ty::Bool),
        _ => {
            if let Some(inner) = t.strip_prefix("Array<").and_then(|r| r.strip_suffix('>')) {
                match inner.trim() {
                    "String" => Some(Ty::vec(Ty::Str)),
                    "Integer" => Some(Ty::vec(Ty::I64)),
                    "Float" => Some(Ty::vec(Ty::F64)),
                    "Boolean" => Some(Ty::vec(Ty::Bool)),
                    _ => None,
                }
            } else {
                None
            }
        }
    }
}

struct Yard {
    params: Vec<(String, Option<String>)>,
    ret: Option<String>,
    ret_nil: bool,
}

fn parse_yard_block(block: &[String]) -> Yard {
    let mut yard = Yard {
        params: Vec::new(),
        ret: None,
        ret_nil: false,
    };
    for line in block {
        let text = line.trim().trim_start_matches('#').trim();
        if let Some(rest) = text.strip_prefix("@param") {
            // `@param name [Type]` or `@param [Type] name`
            let rest = rest.trim();
            if let Some(stripped) = rest.strip_prefix('[')
                && let Some((ty, after)) = stripped.split_once(']')
            {
                let name = after.split_whitespace().next().unwrap_or("").to_string();
                if !name.is_empty() {
                    yard.params.push((name, Some(ty.trim().to_string())));
                }
            } else if let Some((name, after)) = rest.split_once(char::is_whitespace) {
                let after = after.trim();
                if let Some(stripped) = after.strip_prefix('[')
                    && let Some((ty, _)) = stripped.split_once(']')
                {
                    yard.params
                        .push((name.trim().to_string(), Some(ty.trim().to_string())));
                    continue;
                }
                yard.params.push((name.trim().to_string(), None));
            }
        } else if let Some(rest) = text.strip_prefix("@return") {
            let rest = rest.trim();
            if let Some(stripped) = rest.strip_prefix('[')
                && let Some((ty, _)) = stripped.split_once(']')
            {
                let ty = ty.trim();
                if ty == "nil" || ty == "void" {
                    yard.ret_nil = true;
                } else {
                    yard.ret = Some(ty.to_string());
                }
            }
        }
    }
    yard
}

fn map_param(yard: &Yard, name: &str) -> Option<Ty> {
    if name == "nil" {
        return None;
    }
    yard.params
        .iter()
        .find(|(n, _)| n == name)
        .and_then(|(_, ty)| ty.as_deref())
        .and_then(map_type)
}

/// Parse top-level `def`s with YARD type comments into `Function`s.
pub fn parse_functions(source: &str) -> RubyParse {
    let mut out = RubyParse::default();
    let mut comment: Vec<String> = Vec::new();
    for raw in source.lines() {
        let line = raw.trim_end();
        if line.trim_start().starts_with('#') {
            comment.push(line.to_string());
            continue;
        }
        let is_top_def = line.starts_with("def ");
        if is_top_def {
            let rest = line["def ".len()..].trim_start();
            let name_end = rest
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_' || *c == '?' || *c == '!'))
                .map(|(i, _)| i)
                .unwrap_or(rest.len());
            let name = rest[..name_end].to_string();
            let after = rest[name_end..].trim_start();
            let (params_text, ok_sig) = if let Some(stripped) = after.strip_prefix('(') {
                match stripped.split_once(')') {
                    Some((inside, _)) => (inside.to_string(), true),
                    None => (String::new(), false),
                }
            } else if after.starts_with('=') || after.is_empty() {
                (String::new(), true)
            } else {
                // `def name a, b` without parentheses
                let before_eq = after.split('=').next().unwrap_or("").trim();
                (before_eq.to_string(), true)
            };
            let yard = parse_yard_block(&comment);
            comment.clear();
            if !ok_sig || name.is_empty() {
                continue;
            }
            if name.ends_with('?') || name.ends_with('!') || name == "initialize" {
                continue;
            }
            let mut pnames: Vec<String> = Vec::new();
            let mut special = false;
            for part in params_text.split(',') {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                if part.starts_with('*') || part.starts_with('&') || part.contains(':') {
                    special = true;
                    break;
                }
                let pname = part.split('=').next().unwrap_or("").trim().to_string();
                if pname.is_empty()
                    || !pname
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    special = true;
                    break;
                }
                pnames.push(pname);
            }
            if special {
                out.skipped.push((
                    name,
                    "varargs/keyword/block parameters stay in Ruby".to_string(),
                ));
                continue;
            }
            let mut params = Vec::new();
            let mut ok = true;
            let mut reason = String::new();
            for pname in &pnames {
                match map_param(&yard, pname) {
                    Some(ty) => params.push(Param {
                        name: pname.clone(),
                        ty,
                    }),
                    None => {
                        ok = false;
                        reason = match yard.params.iter().find(|(n, _)| n == pname) {
                            Some((_, Some(t))) => format!(
                                "parameter `{pname}` has YARD type `{t}` which stays in Ruby (use String, Integer, Float, Boolean, Array<...>, or T, nil)"
                            ),
                            _ => format!("parameter `{pname}` has no YARD @param type"),
                        };
                        break;
                    }
                }
            }
            if !ok {
                out.skipped.push((name, reason));
                continue;
            }
            let ret = if yard.ret_nil {
                None
            } else {
                match yard.ret.as_deref().and_then(map_type) {
                    Some(t) => Some(t),
                    None => {
                        let why = match yard.ret.as_deref() {
                            Some(t) => format!(
                                "@return type `{t}` stays in Ruby (use String, Integer, Float, Boolean, Array<...>, or nil)"
                            ),
                            None => "no YARD @return type".to_string(),
                        };
                        out.skipped.push((name, why));
                        continue;
                    }
                }
            };
            out.functions.push(Function { name, params, ret });
            continue;
        }
        if !line.trim().is_empty() {
            comment.clear();
        }
    }
    out
}

// ------------------------------------------------------------------ recorder

pub const RECORDER_RB: &str = r#"# GENERATED by blood-anything record. Runs the original Ruby unit and writes one
# JSON line per call: { "fn", "args", "outcome": { "ok": value } | { "throw": message } }.
require "json"

unit_path, inputs_path, out_path, fn_name = ARGV[0..3]
load unit_path
inputs = JSON.parse(File.read(inputs_path, encoding: "UTF-8"))
lines = []
inputs.each do |args|
  begin
    value = send(fn_name.to_sym, *args)
    if value.is_a?(Float) && !value.finite?
      lines << JSON.generate({"fn" => fn_name, "args" => args, "outcome" => {"skipped" => "non-finite result"}})
    else
      lines << JSON.generate({"fn" => fn_name, "args" => args, "outcome" => {"ok" => value}})
    end
  rescue Exception => e
    lines << JSON.generate({"fn" => fn_name, "args" => args, "outcome" => {"throw" => e.message}})
  end
end
File.write(out_path, lines.join("\n") + "\n", encoding: "UTF-8")
"#;

/// Run the generated Ruby recorder for one function; returns JSON lines.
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
    let recorder = work.join("recorder.rb");
    fs::write(&recorder, RECORDER_RB)?;
    let inputs_path = work.join(format!("{tag}-rb-inputs-{}.json", function.name));
    let out_path = work.join(format!("{tag}-rb-out-{}.jsonl", function.name));
    fs::write(&inputs_path, serde_json::to_vec(inputs)?)?;
    let _ = fs::remove_file(&out_path);

    let output = if cfg!(windows) {
        let distro = runner::wsl_distro_name(root).ok_or_else(|| {
            anyhow::anyhow!("recording Ruby needs ruby3: no WSL distro found on Windows")
        })?;
        runner::wsl_exec(
            &distro,
            "ruby",
            &[
                WslArg::Path(&recorder),
                WslArg::Path(unit_abs),
                WslArg::Path(&inputs_path),
                WslArg::Path(&out_path),
                WslArg::Plain(&function.name),
            ],
        )?
    } else {
        Command::new("ruby")
            .arg(&recorder)
            .arg(unit_abs)
            .arg(&inputs_path)
            .arg(&out_path)
            .arg(&function.name)
            .current_dir(project)
            .output()
            .map_err(|e| anyhow::anyhow!("`ruby` is not runnable: {e}"))?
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
# @param text [String]
# @return [String]
def slugify(text)
  text
end

# @param n [Float]
# @param lo [Float]
# @param hi [Float]
# @return [Float]
def clamp(n, lo, hi)
  n
end

# @param xs [Array<Integer>]
# @return [Array<Integer>, nil]
def maybe(xs)
  xs
end

# @param x [String]
# @return [Integer]
def untyped_ok(x)
  x.length
end

# @param x
# @return [String]
def missing_type(x)
  x
end

def no_yard(a, b)
end

# @param a [String]
# @param *rest
# @return [String]
def varargs(a, *rest)
end
"#;

    #[test]
    fn parses_yard_typed_ruby_methods() {
        let r = parse_functions(SRC);
        let names: Vec<&str> = r.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["slugify", "clamp", "maybe", "untyped_ok"]);
        let by = |n: &str| r.functions.iter().find(|f| f.name == n).unwrap();
        assert_eq!(by("slugify").params[0].ty, Ty::Str);
        assert_eq!(by("slugify").ret, Some(Ty::Str));
        assert_eq!(by("clamp").params.len(), 3);
        assert_eq!(by("clamp").params[2].ty, Ty::F64);
        assert_eq!(by("maybe").params[0].ty, Ty::vec(Ty::I64));
        assert_eq!(by("maybe").ret, Some(Ty::opt(Ty::vec(Ty::I64))));
        let skipped: Vec<&str> = r.skipped.iter().map(|(n, _)| n.as_str()).collect();
        assert!(skipped.contains(&"missing_type"), "{skipped:?}");
        assert!(skipped.contains(&"no_yard"), "{skipped:?}");
        assert!(skipped.contains(&"varargs"), "{skipped:?}");
    }
}
