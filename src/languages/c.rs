//! C source language: plain top-level functions over `const char *`,
//! `double`, `int` / `long long` / `int64_t` and `bool`.
//!
//! The recorder is a generated C file that `#include`s a copy of the unit,
//! calls each function with literal arguments and prints one JSON line per
//! call (`gcc`/`clang` compiles it; C has no exceptions, so every recorded
//! outcome is a return value).

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use serde_json::Value;

use crate::unit::bloodport::{Function, Param};
use crate::unit::types::Ty;

#[derive(Debug, Default)]
pub struct CParse {
    pub functions: Vec<Function>,
    pub skipped: Vec<(String, String)>,
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn map_type(text: &str, is_param: bool) -> Option<Ty> {
    let _ = is_param;
    let t = text.trim();
    let t = t.strip_prefix("const ").unwrap_or(t).trim();
    match t {
        "char *" | "char*" if is_param || true => {
            if t == "char *" || t == "char*" {
                Some(Ty::Str)
            } else {
                None
            }
        }
        "double" => Some(Ty::F64),
        "int" | "long long" | "int64_t" | "int32_t" => Some(Ty::I64),
        "bool" | "_Bool" => Some(Ty::Bool),
        _ => None,
    }
}

fn ret_map(text: &str) -> Option<Option<Ty>> {
    let t = text.trim();
    let t = t.strip_prefix("const ").unwrap_or(t).trim();
    // Returns `const char *` (string) are handled through the same map.
    if let Some(ty) = map_type(t, false) {
        return Some(Some(ty));
    }
    if t == "void" {
        return Some(None);
    }
    None
}

fn split_top_level(text: &str, sep: u8) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    for (i, b) in text.bytes().enumerate() {
        match b {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            _ if depth == 0 && b == sep => {
                parts.push(text[start..i].to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].to_string());
    parts
}

fn is_type_start(line: &str) -> bool {
    let t = line.trim_start();
    let t = t.strip_prefix("const ").unwrap_or(t).trim_start();
    [
        "double ",
        "int ",
        "long long ",
        "int64_t ",
        "int32_t ",
        "bool ",
        "_Bool ",
        "void ",
        "char ",
        "char *",
        "float ",
        "short ",
        "unsigned ",
        "size_t ",
        "struct ",
        "enum ",
        "union ",
    ]
    .iter()
    .any(|p| t.starts_with(p))
}

/// Parse top-level function definitions written as
/// `<ret> <name>(<params>) {` on one line.
pub fn parse_functions(source: &str) -> CParse {
    let mut out = CParse::default();
    // Strip block comments and line comments for the declaration scan.
    let mut cleaned = String::new();
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    cleaned.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            cleaned.push(bytes[i] as char);
            i += 1;
        }
    }
    for line in cleaned.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || !is_type_start(line) {
            continue;
        }
        // Must contain `(`, `)` and a `{` after the parameters.
        let Some(open) = line.find('(') else {
            continue;
        };
        let Some(close_rel) = line[open..].find(')') else {
            continue;
        };
        let close = open + close_rel;
        let rest = line[close + 1..].trim_start();
        if !rest.starts_with('{') {
            continue;
        }
        let head = line[..open].trim();
        // Split `<ret> <name>`: the name is the last identifier; anything before
        // it is the return type (possibly `const char *`).
        let name_start = head
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_ascii_alphanumeric() || *c == '_')
            .last()
            .map(|(i, _)| i)
            .unwrap_or(head.len());
        let name = head[name_start..].trim().to_string();
        let ret_text = head[..name_start].trim().to_string();
        if name.is_empty() || !name.bytes().all(is_ident) {
            continue;
        }
        let Some(ret) = ret_map(&ret_text) else {
            out.skipped.push((
                name,
                format!("return type `{ret_text}` stays in C (use void, double, int, long long, bool or char *)"),
            ));
            continue;
        };
        let params_text = &line[open + 1..close];
        if params_text.trim() == "void" || params_text.trim().is_empty() {
            out.functions.push(Function {
                name,
                params: vec![],
                ret,
            });
            continue;
        }
        let mut params = Vec::new();
        let mut ok = true;
        let mut reason = String::new();
        for raw in split_top_level(params_text, b',') {
            let raw = raw.trim();
            if raw.is_empty() {
                continue;
            }
            // `const char *name` -> ("const char *", "name").
            let name_start = raw
                .char_indices()
                .rev()
                .take_while(|(_, c)| c.is_ascii_alphanumeric() || *c == '_')
                .last()
                .map(|(i, _)| i)
                .unwrap_or(raw.len());
            let pname = raw[name_start..].trim();
            let ptype = raw[..name_start].trim();
            if pname.is_empty() || !pname.bytes().all(is_ident) {
                ok = false;
                reason = format!("unsupported parameter `{raw}`");
                break;
            }
            match map_type(ptype, true) {
                Some(ty) => params.push(Param {
                    name: pname.to_string(),
                    ty,
                }),
                None => {
                    ok = false;
                    reason = format!(
                        "parameter `{pname}` has type `{ptype}` which stays in C (use const char *, double, int/long long, bool)"
                    );
                    break;
                }
            }
        }
        if !ok {
            out.skipped.push((name, reason));
            continue;
        }
        out.functions.push(Function { name, params, ret });
    }
    out
}

fn c_str_lit(s: &str) -> String {
    let mut out = String::from("\"");
    for b in s.bytes() {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            other => out.push_str(&format!("\\{:03o}", other)),
        }
    }
    out.push('"');
    out
}

fn arg_lit(ty: &Ty, value: &Value) -> Option<String> {
    match ty {
        Ty::Str => value.as_str().map(c_str_lit),
        Ty::F64 => value.as_f64().map(|x| {
            let s = format!("{x:?}");
            if s.contains('.') || s.contains('e') || s.contains('E') {
                s
            } else {
                format!("{s}.0")
            }
        }),
        Ty::I64 => value.as_i64().map(|n| format!("{n}LL")),
        Ty::Bool => value
            .as_bool()
            .map(|b| if b { "true" } else { "false" }.to_string()),
        _ => None,
    }
}

const PRELUDE: &str = r#"#include <stdio.h>
#include <string.h>
#include <math.h>
#include "unit_src.c"

static void jstr(const char *s) {
    putchar('"');
    for (const unsigned char *p = (const unsigned char *)s; *p; p++) {
        unsigned char c = *p;
        if (c == '\\') fputs("\\\\", stdout);
        else if (c == '"') fputs("\\\"", stdout);
        else if (c == '\n') fputs("\\n", stdout);
        else if (c == '\r') fputs("\\r", stdout);
        else if (c == '\t') fputs("\\t", stdout);
        else if (c < 0x20) printf("\\u%04x", (unsigned) c);
        else putchar(c);
    }
    putchar('"');
}
static void jf64(double v) {
    if (v == (double)(long long)v && fabs(v) < 1e15) printf("%.1f", v);
    else printf("%.17g", v);
}
"#;

fn render_recorder(function: &Function, inputs: &[Vec<Value>]) -> Result<String> {
    let name = &function.name;
    let mut out = String::from(PRELUDE);
    out.push_str("\nint main(void) {\n");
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
                    "cannot express {value} as a C literal for {}",
                    param.ty.blood()
                )
            })?;
            lits.push(lit);
        }
        let call = format!("{name}({})", lits.join(", "));
        let args_json = serde_json::to_string(args)?;
        out.push_str(&format!(
            "    {{\n        const char *args = {};\n",
            c_str_lit(&args_json)
        ));
        out.push_str(&format!(
            "        fputs(\"{{\\\"fn\\\":\\\"{name}\\\",\\\"args\\\":\", stdout); fputs(args, stdout);\n"
        ));
        match &function.ret {
            Some(Ty::Str) => {
                out.push_str(&format!("        const char *v = {call};\n"));
                out.push_str("        fputs(\",\\\"outcome\\\":{\\\"ok\\\":\", stdout); jstr(v); fputs(\"}}\\n\", stdout);\n");
            }
            Some(Ty::F64) => {
                out.push_str(&format!("        double v = {call};\n"));
                out.push_str("        fputs(\",\\\"outcome\\\":{\\\"ok\\\":\", stdout); jf64(v); fputs(\"}}\\n\", stdout);\n");
            }
            Some(Ty::I64) => {
                out.push_str(&format!("        long long v = (long long)({call});\n"));
                out.push_str("        printf(\",\\\"outcome\\\":{\\\"ok\\\":%lld}}\\n\", v);\n");
            }
            Some(Ty::Bool) => {
                out.push_str(&format!("        bool v = {call};\n"));
                out.push_str("        fputs(\",\\\"outcome\\\":{\\\"ok\\\":\", stdout); fputs(v ? \"true\" : \"false\", stdout); fputs(\"}}\\n\", stdout);\n");
            }
            None => {
                out.push_str(&format!("        {call};\n"));
                out.push_str(
                    "        fputs(\",\\\"outcome\\\":{\\\"ok\\\":null}}\\n\", stdout);\n",
                );
            }
            Some(other) => bail!("unsupported C return type {}", other.blood()),
        }
        out.push_str("    }\n");
    }
    out.push_str("    return 0;\n}\n");
    Ok(out)
}

/// Compile and run the generated C recorder for one function; returns JSON lines.
pub fn run(
    project: &Path,
    unit_abs: &Path,
    function: &Function,
    inputs: &[Vec<Value>],
    tag: &str,
) -> Result<String> {
    let work = project.join(".blood-anything").join("record");
    fs::create_dir_all(&work)?;
    fs::copy(unit_abs, work.join("unit_src.c"))?;
    let src = render_recorder(function, inputs)?;
    let rec_c = work.join(format!("{tag}-{}.c", function.name));
    fs::write(&rec_c, src)?;
    let exe = work.join(format!("{tag}-{}", function.name));
    let compiler = ["gcc", "clang", "cc"]
        .into_iter()
        .find(|c| {
            Command::new(c)
                .arg("--version")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        })
        .ok_or_else(|| anyhow::anyhow!("no C compiler found on PATH (tried gcc, clang, cc)"))?;
    let build = Command::new(compiler)
        .arg(&rec_c)
        .arg("-o")
        .arg(&exe)
        .arg("-lm")
        .current_dir(&work)
        .output()
        .map_err(|e| anyhow::anyhow!("running {compiler}: {e}"))?;
    if !build.status.success() {
        bail!(
            "compiling the C recorder for {} failed:\n{}",
            function.name,
            String::from_utf8_lossy(&build.stderr).trim()
        );
    }
    let run_out = Command::new(&exe)
        .current_dir(project)
        .output()
        .map_err(|e| anyhow::anyhow!("running the C recorder for {} failed: {e}", function.name))?;
    if !run_out.status.success() {
        bail!(
            "the C recorder for {} exited with {:?}:\n{}",
            function.name,
            run_out.status.code(),
            String::from_utf8_lossy(&run_out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&run_out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SRC: &str = r#"
#include <stdbool.h>
#include <string.h>

double twice(double n) { return n * 2.0; }

double clamp(double n, double lo, double hi) {
    if (n < lo) return lo;
    if (n > hi) return hi;
    return n;
}

bool is_blank(const char *text) {
    return text[0] == '\0';
}

long long text_length(const char *text) {
    return (long long)strlen(text);
}

int helper(int a, int b) { return a + b; }

void noop(void) {}

struct pair *unsupported(struct pair *p) { return p; }
"#;

    #[test]
    fn parses_c_functions_and_reports_the_rest() {
        let r = parse_functions(SRC);
        let names: Vec<&str> = r.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "twice",
                "clamp",
                "is_blank",
                "text_length",
                "helper",
                "noop"
            ]
        );
        let by = |n: &str| r.functions.iter().find(|f| f.name == n).unwrap();
        assert_eq!(by("twice").params[0].ty, Ty::F64);
        assert_eq!(by("twice").ret, Some(Ty::F64));
        assert_eq!(by("is_blank").params[0].ty, Ty::Str);
        assert_eq!(by("is_blank").ret, Some(Ty::Bool));
        assert_eq!(by("text_length").ret, Some(Ty::I64));
        assert_eq!(by("noop").ret, None);
        assert_eq!(r.skipped.len(), 1);
        assert_eq!(r.skipped[0].0, "unsupported");
    }

    #[test]
    fn builds_c_literals_and_recorder_source() {
        assert_eq!(arg_lit(&Ty::Str, &json!("a\"b")).unwrap(), "\"a\\\"b\"");
        assert_eq!(arg_lit(&Ty::F64, &json!(2.0)).unwrap(), "2.0");
        assert_eq!(arg_lit(&Ty::I64, &json!(7)).unwrap(), "7LL");
        assert_eq!(arg_lit(&Ty::Bool, &json!(true)).unwrap(), "true");
        let function = Function {
            name: "twice".into(),
            params: vec![Param {
                name: "n".into(),
                ty: Ty::F64,
            }],
            ret: Some(Ty::F64),
        };
        let src = render_recorder(&function, &[vec![json!(2.0)]]).unwrap();
        assert!(src.contains("double v = twice(2.0);"));
        assert!(src.contains("jf64(v)"));
    }
}
