//! Rust source language: plain top-level `pub fn`s over `&str` / `String`,
//! `f64`, `i64`, `bool`, `Vec<...>` and `Option<...>`.
//!
//! The recorder is generated Rust source compiled with `rustc`: it calls the
//! original functions with literal arguments, prints one JSON line per call,
//! and catches panics as exceptions (recorded as `throw` with the panic
//! message; the Blood port then declares `fails { PortFault }` and `fail`s
//! with the same message).

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use serde_json::Value;

use crate::unit::bloodport::{Function, Param};
use crate::unit::types::Ty;

#[derive(Debug, Default)]
pub struct RustParse {
    pub functions: Vec<Function>,
    pub skipped: Vec<(String, String)>,
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn find_word(bytes: &[u8], from: usize, word: &str) -> Option<usize> {
    let w = word.as_bytes();
    let mut i = from;
    while i + w.len() <= bytes.len() {
        if &bytes[i..i + w.len()] == w {
            let before_ok = i == 0 || !is_ident(bytes[i - 1]);
            let after_ok = i + w.len() == bytes.len() || !is_ident(bytes[i + w.len()]);
            if before_ok && after_ok {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn skip_string(bytes: &[u8], mut i: usize) -> usize {
    let quote = bytes[i];
    if quote == b'r' {
        // raw string r#"..."#
        let mut hashes = 0;
        let mut j = i + 1;
        while j < bytes.len() && bytes[j] == b'#' {
            hashes += 1;
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'"' {
            j += 1;
            while j < bytes.len() {
                if bytes[j] == b'"' {
                    let mut k = j + 1;
                    let mut seen = 0;
                    while k < bytes.len() && bytes[k] == b'#' && seen < hashes {
                        k += 1;
                        seen += 1;
                    }
                    if seen == hashes {
                        return k;
                    }
                }
                j += 1;
            }
            return j;
        }
    }
    i += 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    i
}

/// Closing bracket for the one at `open`, skipping strings and comments.
fn matching_close(bytes: &[u8], open: usize, o: u8, c: u8) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            i = skip_string(bytes, i);
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == o {
            depth += 1;
        } else if b == c {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn split_top_level(text: &str, sep: u8) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut stack: Vec<u8> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            i = skip_string(bytes, i);
            continue;
        }
        match b {
            b'(' | b'[' | b'{' | b'<' => stack.push(b),
            b')' | b']' | b'}' | b'>' => {
                let opens = match b {
                    b')' => b'(',
                    b']' => b'[',
                    b'}' => b'{',
                    _ => b'<',
                };
                if stack.last() == Some(&opens) {
                    stack.pop();
                }
            }
            _ if stack.is_empty() && b == sep => {
                parts.push(text[start..i].to_string());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(text[start..].to_string());
    parts
}

fn collection_elem(text: &str, prefix: &str) -> Option<String> {
    let rest = text.strip_prefix(prefix)?.trim_start();
    let rest = rest.strip_prefix('<')?.trim_end().strip_suffix('>')?;
    Some(rest.trim().to_string())
}

fn scalar(inner: &str, allow_string: bool) -> Option<Ty> {
    match inner.trim() {
        "f64" => Some(Ty::F64),
        "i64" => Some(Ty::I64),
        "bool" => Some(Ty::Bool),
        "String" if allow_string => Some(Ty::Str),
        _ => None,
    }
}

/// `&str` for parameters (borrowed), `String`/`&str` for returns.
fn map_type(text: &str, is_param: bool) -> Option<Ty> {
    let text = text.trim();
    if is_param {
        if text == "&str" {
            return Some(Ty::Str);
        }
    } else if matches!(text, "String" | "&str" | "&'static str") {
        return Some(Ty::Str);
    }
    if let Some(inner) = collection_elem(text, "Vec") {
        let elem = scalar(&inner, true)?;
        return Some(Ty::vec(elem));
    }
    if let Some(inner) = collection_elem(text, "Option") {
        let elem = scalar(&inner, true)?;
        return Some(Ty::opt(elem));
    }
    scalar(text, false)
}

/// Parse `pub fn` declarations of a Rust unit into `Function`s.
pub fn parse_functions(source: &str) -> RustParse {
    let mut out = RustParse::default();
    let bytes = source.as_bytes();
    let mut search = 0usize;
    while let Some(pos) = find_word(bytes, search, "pub fn") {
        search = pos + 1;
        let name_start = skip_ws(bytes, pos + "pub fn".len());
        let mut name_end = name_start;
        while name_end < bytes.len() && is_ident(bytes[name_end]) {
            name_end += 1;
        }
        let name = source[name_start..name_end].to_string();
        if name.is_empty() {
            continue;
        }
        let after_name = skip_ws(bytes, name_end);
        if after_name < bytes.len() && bytes[after_name] == b'<' {
            out.skipped
                .push((name, "generic functions stay in Rust".to_string()));
            continue;
        }
        if after_name >= bytes.len() || bytes[after_name] != b'(' {
            continue;
        }
        let Some(close) = matching_close(bytes, after_name, b'(', b')') else {
            continue;
        };
        let params_text = &source[after_name + 1..close];

        // Signature tail up to the body `{`.
        let mut i = skip_ws(bytes, close + 1);
        let mut ret_text: Option<String> = None;
        if source[i..].starts_with("->") {
            i = skip_ws(bytes, i + 2);
            let start = i;
            let mut stack: Vec<u8> = Vec::new();
            while i < bytes.len() {
                let b = bytes[i];
                match b {
                    b'(' | b'[' | b'<' => stack.push(b),
                    b')' | b']' | b'>' => {
                        let opens = match b {
                            b')' => b'(',
                            b']' => b'[',
                            _ => b'<',
                        };
                        if stack.last() == Some(&opens) {
                            stack.pop();
                        }
                    }
                    b'{' if stack.is_empty() => break,
                    b';' if stack.is_empty() => break,
                    _ => {}
                }
                i += 1;
            }
            ret_text = Some(source[start..i].trim().to_string());
        }
        // Anything between the signature and `{` that is not `{` is `where` or similar.
        let tail = skip_ws(bytes, i);
        if i >= bytes.len() || bytes[i] != b'{' {
            // `where` clause or bodyless declaration: leave it in Rust.
            if find_word(&bytes[close..i.min(bytes.len())], 0, "where").is_some()
                || tail >= bytes.len()
                || bytes.get(tail) != Some(&b'{')
            {
                out.skipped.push((
                    name,
                    "where clauses and bodyless declarations stay in Rust".to_string(),
                ));
            }
            continue;
        }
        let _ = tail;

        let mut params = Vec::new();
        let mut ok = true;
        let mut reason = String::new();
        if !params_text.trim().is_empty() {
            for raw in split_top_level(params_text, b',') {
                let raw = raw.trim();
                if raw.is_empty() {
                    continue;
                }
                let raw = raw.strip_prefix("mut ").unwrap_or(raw).trim();
                let Some((pname, pty)) = raw.split_once(':') else {
                    ok = false;
                    reason = format!("unsupported parameter `{raw}`");
                    break;
                };
                let pname = pname.trim();
                if pname.is_empty() || !pname.bytes().all(is_ident) || pname == "self" {
                    ok = false;
                    reason = format!("unsupported parameter `{raw}`");
                    break;
                }
                match map_type(pty, true) {
                    Some(ty) => params.push(Param {
                        name: pname.to_string(),
                        ty,
                    }),
                    None => {
                        ok = false;
                        reason = format!(
                            "parameter `{pname}` has type `{}` which stays in Rust (use &str, f64, i64, bool, Vec<...>, Option<...>)",
                            pty.trim()
                        );
                        break;
                    }
                }
            }
        }
        if !ok {
            out.skipped.push((name, reason));
            continue;
        }

        let ret = match ret_text.as_deref() {
            None | Some("()") => None,
            Some(ty) => match map_type(ty, false) {
                Some(t) => Some(t),
                None => {
                    out.skipped.push((
                        name,
                        format!("return type `{ty}` stays in Rust (use String, &str, f64, i64, bool, Vec<...>, Option<...>)"),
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

fn rust_str_lit(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn arg_lit(ty: &Ty, value: &Value) -> Option<String> {
    match ty {
        Ty::Str => value.as_str().map(rust_str_lit),
        Ty::F64 => value.as_f64().map(|x| {
            let s = format!("{x:?}");
            if s.contains('.') || s.contains('e') || s.contains('E') {
                s
            } else {
                format!("{s}.0")
            }
        }),
        Ty::I64 => value.as_i64().map(|n| format!("{n}i64")),
        Ty::Bool => value.as_bool().map(|b| b.to_string()),
        Ty::Vec { elem } => {
            let items = value.as_array()?;
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                parts.push(arg_lit(elem, item)?);
            }
            Some(format!("vec![{}]", parts.join(", ")))
        }
        Ty::Option { elem } => {
            if value.is_null() {
                Some("None".to_string())
            } else {
                arg_lit(elem, value).map(|inner| format!("Some({inner})"))
            }
        }
        _ => None,
    }
}

/// A Rust expression turning `expr` (a Rust value of type `ty`) into JSON text.
fn value_expr(ty: &Ty, expr: &str) -> Option<String> {
    match ty {
        Ty::Str => Some(format!("jstr(&{expr})")),
        Ty::F64 => Some(format!("jf64({expr})")),
        Ty::I64 => Some(format!("{expr}.to_string()")),
        Ty::Bool => Some(format!(
            "if {expr} {{ \"true\".to_string() }} else {{ \"false\".to_string() }}"
        )),
        Ty::Vec { elem } => match elem.as_ref() {
            Ty::Str => Some(format!("jstrvec(&{expr})")),
            Ty::F64 => Some(format!("jf64vec(&{expr})")),
            Ty::I64 => Some(format!("ji64vec(&{expr})")),
            Ty::Bool => Some(format!("jboolvec(&{expr})")),
            _ => None,
        },
        Ty::Option { elem } => match elem.as_ref() {
            Ty::Str => Some(format!("jopt(&{expr}, |x| jstr(x))")),
            Ty::F64 => Some(format!("jopt(&{expr}, |x| jf64(*x))")),
            Ty::I64 => Some(format!("jopt(&{expr}, |x| x.to_string())")),
            Ty::Bool => Some(format!("jopt(&{expr}, |x| x.to_string())")),
            _ => None,
        },
        _ => None,
    }
}

const PRELUDE: &str = r#"#![allow(dead_code, unused_variables, unused_mut)]
#[path = "unit.rs"]
mod unit;
use std::panic;

fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}
fn jstr<T: AsRef<str> + ?Sized>(v: &T) -> String { format!("\"{}\"", esc(v.as_ref())) }
fn jf64(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{:.1}", v)
    } else {
        let s = format!("{}", v);
        if s.contains('.') || s.contains('e') || s.contains('E') { s } else { format!("{}.0", s) }
    }
}
fn jstrvec<T: AsRef<str>>(v: &[T]) -> String {
    format!("[{}]", v.iter().map(|x| jstr(x.as_ref())).collect::<Vec<_>>().join(","))
}
fn jf64vec(v: &[f64]) -> String {
    format!("[{}]", v.iter().map(|x| jf64(*x)).collect::<Vec<_>>().join(","))
}
fn ji64vec(v: &[i64]) -> String {
    format!("[{}]", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))
}
fn jboolvec(v: &[bool]) -> String {
    format!("[{}]", v.iter().map(|x| if *x { "true" } else { "false" }).collect::<Vec<_>>().join(","))
}
fn jopt<T, F: Fn(&T) -> String>(v: &Option<T>, f: F) -> String {
    match v { Some(x) => f(x), None => "null".to_string() }
}
fn panic_message(e: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = e.downcast_ref::<&str>() { s.to_string() }
    else if let Some(s) = e.downcast_ref::<String>() { s.clone() }
    else { "panic".to_string() }
}
"#;

fn render_recorder(function: &Function, inputs: &[Vec<Value>]) -> Result<String> {
    let name = &function.name;
    let mut out = String::from(PRELUDE);
    out.push_str("\nfn main() {\n    panic::set_hook(Box::new(|_| {}));\n");
    for (i, args) in inputs.iter().enumerate() {
        if args.len() != function.params.len() {
            bail!(
                "{} takes {} argument(s), got {}",
                name,
                function.params.len(),
                args.len()
            );
        }
        let mut lits = Vec::new();
        for (param, value) in function.params.iter().zip(args) {
            let lit = arg_lit(&param.ty, value).ok_or_else(|| {
                anyhow::anyhow!(
                    "cannot express {value} as a Rust literal for {}",
                    param.ty.blood()
                )
            })?;
            lits.push(lit);
        }
        let args_json = serde_json::to_string(args)?;
        let call = format!("unit::{name}({})", lits.join(", "));
        let ok_pattern = "{{\"fn\":\"NAME\",\"args\":ARGS,\"outcome\":{{\"ok\":VALUE}}}}"
            .replace("NAME", name)
            .replace("ARGS", "{}")
            .replace("VALUE", "{}");
        let throw_pattern = "{{\"fn\":\"NAME\",\"args\":ARGS,\"outcome\":{{\"throw\":\"{}\"}}}}"
            .replace("NAME", name)
            .replace("ARGS", "{}");
        out.push_str(&format!(
            "    {{\n        let args: &str = {};\n",
            rust_str_lit(&args_json)
        ));
        match &function.ret {
            Some(ty) => {
                let expr = value_expr(ty, "v").ok_or_else(|| {
                    anyhow::anyhow!(
                        "return type {} cannot be serialised by the Rust recorder",
                        ty.blood()
                    )
                })?;
                out.push_str(&format!(
                    "        match panic::catch_unwind(|| {call}) {{\n            Ok(v) => println!(\"{{}}\", format!({}, args, {expr})),\n",
                    rust_str_lit(&ok_pattern)
                ));
            }
            None => {
                out.push_str(&format!(
                    "        match panic::catch_unwind(|| {call}) {{\n            Ok(_) => println!(\"{{}}\", format!({}, args)),\n",
                    rust_str_lit(&ok_pattern)
                ));
            }
        }
        out.push_str(&format!(
            "            Err(e) => {{\n                let msg = panic_message(&e);\n                println!(\"{{}}\", format!({}, args, esc(&msg)));\n            }}\n        }}\n    }}\n",
            rust_str_lit(&throw_pattern)
        ));
        let _ = i;
    }
    out.push_str("}\n");
    Ok(out)
}

/// Build and run the generated Rust recorder for one function; returns JSON lines.
pub fn run(
    project: &Path,
    unit_abs: &Path,
    function: &Function,
    inputs: &[Vec<Value>],
    tag: &str,
) -> Result<String> {
    let work = project.join(".blood-anything").join("record");
    fs::create_dir_all(&work)?;
    fs::copy(unit_abs, work.join("unit.rs"))?;
    let src = render_recorder(function, inputs)?;
    let rec_rs = work.join(format!("{tag}-{}.rs", function.name));
    fs::write(&rec_rs, src)?;
    let exe_name = if cfg!(windows) {
        format!("{tag}-{}.exe", function.name)
    } else {
        format!("{tag}-{}", function.name)
    };
    let exe = work.join(exe_name);
    let build = Command::new("rustc")
        .args(["--edition", "2021", "-A", "warnings"])
        .arg(&rec_rs)
        .arg("-o")
        .arg(&exe)
        .current_dir(&work)
        .output()
        .map_err(|e| anyhow::anyhow!("`rustc` is not runnable: {e}"))?;
    if !build.status.success() {
        bail!(
            "compiling the Rust recorder for {} failed:\n{}",
            function.name,
            String::from_utf8_lossy(&build.stderr).trim()
        );
    }
    let run_out = Command::new(&exe)
        .current_dir(project)
        .output()
        .map_err(|e| {
            anyhow::anyhow!(
                "running the Rust recorder for {} failed: {e}",
                function.name
            )
        })?;
    if !run_out.status.success() {
        bail!(
            "the Rust recorder for {} exited with {:?}:\n{}",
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
pub fn double(n: f64) -> f64 { n * 2.0 }

pub fn slugify(text: &str) -> String {
    text.trim().to_lowercase()
}

pub fn count_words(text: &str) -> i64 {
    text.split(' ').count() as i64
}

pub fn first_or_none(xs: Vec<i64>) -> Option<i64> {
    xs.first().copied()
}

pub fn double_all(xs: Vec<f64>) -> Vec<f64> {
    xs.iter().map(|x| x * 2.0).collect()
}

pub fn owned(text: String) -> String {
    text
}

pub fn generic<T>(x: T) -> T {
    x
}

pub fn takes_u32(n: u32) -> u32 {
    n
}
"#;

    #[test]
    fn parses_supported_rust_functions_and_reports_the_rest() {
        let r = parse_functions(SRC);
        let names: Vec<&str> = r.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "double",
                "slugify",
                "count_words",
                "first_or_none",
                "double_all"
            ]
        );
        let by = |n: &str| r.functions.iter().find(|f| f.name == n).unwrap();
        assert_eq!(by("double").params[0].ty, Ty::F64);
        assert_eq!(by("slugify").params[0].ty, Ty::Str);
        assert_eq!(by("slugify").ret, Some(Ty::Str));
        assert_eq!(by("count_words").ret, Some(Ty::I64));
        assert_eq!(by("first_or_none").params[0].ty, Ty::vec(Ty::I64));
        assert_eq!(by("first_or_none").ret, Some(Ty::opt(Ty::I64)));
        let skipped: Vec<&str> = r.skipped.iter().map(|(n, _)| n.as_str()).collect();
        assert!(skipped.contains(&"owned"), "{skipped:?}");
        assert!(skipped.contains(&"generic"), "{skipped:?}");
        assert!(skipped.contains(&"takes_u32"), "{skipped:?}");
    }

    #[test]
    fn builds_rust_literals_and_value_expressions() {
        assert_eq!(arg_lit(&Ty::Str, &json!("a\"b")).unwrap(), "\"a\\\"b\"");
        assert_eq!(arg_lit(&Ty::F64, &json!(2.0)).unwrap(), "2.0");
        assert_eq!(arg_lit(&Ty::I64, &json!(-5)).unwrap(), "-5i64");
        assert_eq!(
            arg_lit(&Ty::vec(Ty::I64), &json!([1, 2])).unwrap(),
            "vec![1i64, 2i64]"
        );
        assert_eq!(arg_lit(&Ty::opt(Ty::I64), &Value::Null).unwrap(), "None");
        assert_eq!(
            arg_lit(&Ty::opt(Ty::Str), &json!("x")).unwrap(),
            "Some(\"x\")"
        );
        assert_eq!(value_expr(&Ty::Str, "v").unwrap(), "jstr(&v)");
        assert!(value_expr(&Ty::vec(Ty::vec(Ty::F64)), "v").is_none());

        let function = Function {
            name: "double".into(),
            params: vec![Param {
                name: "n".into(),
                ty: Ty::F64,
            }],
            ret: Some(Ty::F64),
        };
        let src = render_recorder(&function, &[vec![json!(2.0)]]).unwrap();
        assert!(src.contains("let args: &str = \"[2.0]\";"));
        assert!(src.contains("unit::double(2.0)"));
        assert!(src.contains("jf64(v)"));
    }
}
