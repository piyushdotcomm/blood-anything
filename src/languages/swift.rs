//! Swift source language: top-level `func name(_ a: Double, ...) -> String {`
//! functions over `Double`, `Int` (→ `i64`), `String`, `Bool` and arrays of
//! those. Parameters must use `_` argument labels so the port keeps plain
//! positional parameters; labelled, generic, `async`, `inout` and multi-line
//! functions stay in Swift with the reason.
//!
//! The recorder compiles the unit together with a generated `main.swift`
//! driver using `swiftc` (inside WSL on Windows). The driver decodes the
//! inputs with `JSONDecoder` (so doubles keep their exact IEEE value) and
//! writes each case's JSON line as it finishes. A case that traps the Swift
//! runtime (overflow, force unwrap, fatalError) crashes the driver process; the
//! cases it finished stay in the output file and the runner resumes after the
//! crash, recording the crashing case as skipped (`trapped`).

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use serde_json::Value;

use crate::toolchain::runner::{self, WslArg};
use crate::unit::bloodport::{Function, Param};
use crate::unit::types::Ty;

#[derive(Debug, Default)]
pub struct SwiftParse {
    pub functions: Vec<Function>,
    pub skipped: Vec<(String, String)>,
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn map_type(text: &str) -> Option<Ty> {
    let t = text.trim();
    match t {
        "Double" => Some(Ty::F64),
        "Int" | "Int64" | "Int32" => Some(Ty::I64),
        "String" => Some(Ty::Str),
        "Bool" => Some(Ty::Bool),
        _ => {
            let inner = t.strip_prefix('[')?.strip_suffix(']')?.trim();
            match inner {
                "Double" => Some(Ty::vec(Ty::F64)),
                "Int" | "Int64" | "Int32" => Some(Ty::vec(Ty::I64)),
                "String" => Some(Ty::vec(Ty::Str)),
                "Bool" => Some(Ty::vec(Ty::Bool)),
                _ => None,
            }
        }
    }
}

fn split_top_level(text: &str, sep: u8) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    for (i, b) in text.bytes().enumerate() {
        match b {
            b'<' | b'(' | b'[' | b'{' => depth += 1,
            b'>' | b')' | b']' | b'}' => depth -= 1,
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

/// Parse top-level Swift `func` declarations with block bodies into `Function`s.
pub fn parse_functions(source: &str) -> SwiftParse {
    let mut out = SwiftParse::default();
    for raw in source.lines() {
        let line = raw.trim_end();
        if !line.starts_with("func ") {
            continue;
        }
        let rest = line["func ".len()..].trim_start();
        let Some(open) = rest.find('(') else {
            continue;
        };
        let raw_name = rest[..open].trim();
        let is_generic = raw_name.contains('<');
        let name = raw_name.split('<').next().unwrap_or("").trim().to_string();
        if name.is_empty() || !name.bytes().all(is_ident) {
            continue;
        }
        if is_generic {
            out.skipped
                .push((name, "generic functions stay in Swift".to_string()));
            continue;
        }
        let mut depth = 0i32;
        let mut close = None;
        for (i, ch) in rest[open..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(open + i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(close) = close else {
            continue;
        };
        let params_text = &rest[open + 1..close];
        let mut after = rest[close + 1..].trim();
        if after.starts_with("async") {
            out.skipped
                .push((name, "async functions stay in Swift".to_string()));
            continue;
        }
        if let Some(stripped) = after.strip_prefix("throws") {
            after = stripped.trim_start();
        }
        let Some(before_brace) = after.strip_suffix('{') else {
            out.skipped.push((
                name,
                "multi-line or expression-body functions stay in Swift".to_string(),
            ));
            continue;
        };
        let before_brace = before_brace.trim();
        let ret = if before_brace.is_empty() {
            None
        } else if let Some(ty_text) = before_brace.strip_prefix("->") {
            let t = ty_text.trim();
            if t == "Void" {
                None
            } else {
                match map_type(t) {
                    Some(ty) => Some(ty),
                    None => {
                        out.skipped.push((
                            name,
                            format!("return type `{t}` stays in Swift (use Double, Int, String, Bool, arrays of those or Void)"),
                        ));
                        continue;
                    }
                }
            }
        } else {
            out.skipped.push((
                name,
                "return type or `where` clause stays in Swift".to_string(),
            ));
            continue;
        };
        let mut params = Vec::new();
        let mut ok = true;
        let mut reason = String::new();
        for part in split_top_level(params_text, b',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if part.contains('=') {
                ok = false;
                reason = format!("parameter `{part}` has a default value; defaults stay in Swift");
                break;
            }
            let Some((head, ptype)) = part.split_once(':') else {
                ok = false;
                reason = format!("unsupported parameter `{part}`");
                break;
            };
            let words: Vec<&str> = head.split_whitespace().collect();
            let (label, pname) = match words.as_slice() {
                ["_", pname] => ("_", *pname),
                [pname] => (*pname, *pname),
                [label, pname] => (*label, *pname),
                _ => {
                    ok = false;
                    reason = format!("unsupported parameter `{part}`");
                    break;
                }
            };
            if label != "_" {
                ok = false;
                reason = format!(
                    "parameter `{pname}` has argument label `{label}`, which stays in Swift; write `_ {pname}: ...` for a positional parameter"
                );
                break;
            }
            if pname.is_empty() || !pname.bytes().all(is_ident) || ptype.contains("inout") {
                ok = false;
                reason = format!("unsupported parameter `{part}`");
                break;
            }
            match map_type(ptype) {
                Some(ty) => params.push(Param {
                    name: pname.to_string(),
                    ty,
                }),
                None => {
                    ok = false;
                    reason = format!(
                        "parameter `{pname}` has type `{}` which stays in Swift (use Double, Int, String, Bool or arrays of those)",
                        ptype.trim()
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

// ------------------------------------------------------------------ recorder

const DRIVER_PRELUDE: &str = r#"import Foundation

enum J: Decodable {
    case int(Int64)
    case num(Double)
    case str(String)
    case bool(Bool)
    case nul
    case arr([J])

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() {
            self = .nul
        } else if let b = try? c.decode(Bool.self) {
            self = .bool(b)
        } else if let i = try? c.decode(Int64.self) {
            self = .int(i)
        } else if let d = try? c.decode(Double.self) {
            self = .num(d)
        } else if let s = try? c.decode(String.self) {
            self = .str(s)
        } else {
            self = .arr(try c.decode([J].self))
        }
    }
}

func jsonStr(_ s: String) -> String {
    var out = "\""
    for u in s.unicodeScalars {
        switch u.value {
        case 0x22: out += "\\\""
        case 0x5C: out += "\\\\"
        case 0x0A: out += "\\n"
        case 0x0D: out += "\\r"
        case 0x09: out += "\\t"
        case 0x08: out += "\\b"
        case 0x0C: out += "\\f"
        case 0x00...0x1F: out += String(format: "\\u%04x", u.value)
        default: out.unicodeScalars.append(u)
        }
    }
    return out + "\""
}

func jText(_ j: J) -> String {
    switch j {
    case .int(let i): return String(i)
    case .num(let d): return String(d)
    case .str(let s): return jsonStr(s)
    case .bool(let b): return b ? "true" : "false"
    case .nul: return "null"
    case .arr(let items): return "[" + items.map { jText($0) }.joined(separator: ",") + "]"
    }
}

func asDouble(_ j: J) -> Double {
    switch j {
    case .int(let i): return Double(i)
    case .num(let d): return d
    default: fatalError("expected a number")
    }
}

func asInt(_ j: J) -> Int {
    switch j {
    case .int(let i): return Int(i)
    case .num(let d): return Int(d)
    default: fatalError("expected an integer")
    }
}

func asStr(_ j: J) -> String {
    if case .str(let s) = j { return s }
    fatalError("expected a string")
}

func asBool(_ j: J) -> Bool {
    if case .bool(let b) = j { return b }
    fatalError("expected a boolean")
}

func asArr(_ j: J) -> [J] {
    if case .arr(let items) = j { return items }
    fatalError("expected an array")
}
"#;

fn convert(ty: &Ty, expr: &str) -> String {
    match ty {
        Ty::F64 => format!("asDouble({expr})"),
        Ty::I64 => format!("asInt({expr})"),
        Ty::Bool => format!("asBool({expr})"),
        Ty::Str => format!("asStr({expr})"),
        Ty::Vec { elem } => {
            let inner = convert(elem, "x");
            format!("asArr({expr}).map {{ x in {inner} }}")
        }
        _ => expr.to_string(),
    }
}

fn ok_statement(ty: Option<&Ty>, call: &str, emit_ok: &str) -> String {
    let mut out = String::new();
    match ty {
        None => {
            out.push_str(&format!(
                "        _ = try {call}\n        emit(argsJson, \"{{\\\"ok\\\":null}}\")\n"
            ));
        }
        Some(Ty::F64) => {
            out.push_str(&format!("        let result = try {call}\n"));
            out.push_str("        if result.isFinite {\n");
            out.push_str("            emit(argsJson, \"{\\\"ok\\\":\\(String(result))}\")\n");
            out.push_str("        } else {\n");
            out.push_str(
                "            emit(argsJson, \"{\\\"skipped\\\":\\\"non-finite result\\\"}\")\n",
            );
            out.push_str("        }\n");
        }
        Some(Ty::I64) => {
            out.push_str(&format!("        let result = try {call}\n"));
            out.push_str("        emit(argsJson, \"{\\\"ok\\\":\\(result)}\")\n");
        }
        Some(Ty::Bool) => {
            out.push_str(&format!("        let result = try {call}\n"));
            out.push_str(
                "        emit(argsJson, \"{\\\"ok\\\":\\(result ? \"true\" : \"false\")}\")\n",
            );
        }
        Some(Ty::Str) => {
            out.push_str(&format!("        let result = try {call}\n"));
            out.push_str("        emit(argsJson, \"{\\\"ok\\\":\\(jsonStr(result))}\")\n");
        }
        Some(Ty::Vec { elem }) => {
            out.push_str(&format!("        let result = try {call}\n"));
            let map = |body: &str| format!("result.map {{ {body} }}.joined(separator: \",\")");
            match elem.as_ref() {
                Ty::F64 => {
                    out.push_str("        if result.allSatisfy({ $0.isFinite }) {\n");
                    out.push_str(&format!(
                        "            emit(argsJson, \"{{\\\"ok\\\":[\\({})]}}\")\n",
                        map("String($0)")
                    ));
                    out.push_str("        } else {\n");
                    out.push_str("            emit(argsJson, \"{\\\"skipped\\\":\\\"non-finite result\\\"}\")\n");
                    out.push_str("        }\n");
                }
                Ty::I64 => {
                    out.push_str(&format!(
                        "        emit(argsJson, \"{{\\\"ok\\\":[\\({})]}}\")\n",
                        map("String($0)")
                    ));
                }
                Ty::Bool => {
                    out.push_str(&format!(
                        "        emit(argsJson, \"{{\\\"ok\\\":[\\({})]}}\")\n",
                        map("$0 ? \"true\" : \"false\"")
                    ));
                }
                Ty::Str => {
                    out.push_str(&format!(
                        "        emit(argsJson, \"{{\\\"ok\\\":[\\({})]}}\")\n",
                        map("jsonStr($0)")
                    ));
                }
                _ => {
                    out.push_str("        emit(argsJson, \"{\\\"skipped\\\":\\\"unsupported return type\\\"}\")\n");
                }
            }
        }
        Some(_) => {
            out.push_str(
                "        emit(argsJson, \"{\\\"skipped\\\":\\\"unsupported return type\\\"}\")\n",
            );
        }
    }
    let _ = emit_ok;
    out
}

fn driver_source(function: &Function) -> String {
    let mut out = String::from(DRIVER_PRELUDE);
    out.push_str("\nlet arguments = CommandLine.arguments\n");
    out.push_str("let inputsPath = arguments[1]\n");
    out.push_str("let outPath = arguments[2]\n");
    out.push_str("let startIndex = arguments.count > 3 ? (Int(arguments[3]) ?? 0) : 0\n");
    out.push_str("let rawInputs = try! Data(contentsOf: URL(fileURLWithPath: inputsPath))\n");
    out.push_str("let rows = try! JSONDecoder().decode([[J]].self, from: rawInputs)\n");
    out.push_str("FileManager.default.createFile(atPath: outPath, contents: nil)\n");
    out.push_str("let handle = FileHandle(forWritingAtPath: outPath)!\n");
    out.push_str("func emit(_ argsJson: String, _ outcomeJson: String) {\n");
    out.push_str(
        "    let line = \"{\\\"args\\\":\\(argsJson),\\\"outcome\\\":\\(outcomeJson)}\\n\"\n",
    );
    out.push_str("    handle.write(line.data(using: .utf8)!)\n");
    out.push_str("}\n");
    out.push_str("var index = startIndex\n");
    out.push_str("while index < rows.count {\n");
    out.push_str("    let row = rows[index]\n");
    out.push_str("    let argsJson = jText(.arr(row))\n");
    let mut call_args = Vec::new();
    for (i, p) in function.params.iter().enumerate() {
        out.push_str(&format!(
            "    let a{i} = {}\n",
            convert(&p.ty, &format!("row[{i}]"))
        ));
        call_args.push(format!("a{i}"));
    }
    let call = format!("{}({})", function.name, call_args.join(", "));
    out.push_str("    do {\n");
    out.push_str(&ok_statement(function.ret.as_ref(), &call, ""));
    out.push_str("    } catch {\n");
    out.push_str("        emit(argsJson, \"{\\\"throw\\\":\\(jsonStr(\"\\(error)\"))}\")\n");
    out.push_str("    }\n");
    out.push_str("    index += 1\n");
    out.push_str("}\n");
    out.push_str("handle.closeFile()\n");
    out
}

fn compile(unit: &Path, driver: &Path, binary: &Path, cwd: &Path) -> Result<(bool, String)> {
    let output = Command::new("swiftc")
        .arg("-suppress-warnings")
        .arg(unit)
        .arg(driver)
        .arg("-o")
        .arg(binary)
        .current_dir(cwd)
        .output()
        .map_err(|e| anyhow::anyhow!("`swiftc` is not runnable: {e}"))?;
    Ok((
        output.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
    ))
}

/// Compile (cached) and run the Swift driver for one function; returns JSON lines.
pub fn run(
    project: &Path,
    root: &Path,
    unit_abs: &Path,
    function: &Function,
    inputs: &[Vec<Value>],
    tag: &str,
) -> Result<String> {
    let record_dir = project.join(".blood-anything").join("record");
    let runner_dir = record_dir.join("swift-runner").join(&function.name);
    fs::create_dir_all(&runner_dir)?;
    let unit_source = fs::read_to_string(unit_abs)?;
    let driver = driver_source(function);
    let cache_key = crate::toolchain::sha256_str(&format!(
        "{unit_source}\n----\n{driver}\n----\n{}",
        installed_swiftc_version().unwrap_or_default()
    ));
    let key_path = runner_dir.join("key.sha");
    let binary = runner_dir.join("runner");
    let up_to_date = binary.is_file()
        && fs::read_to_string(&key_path)
            .map(|s| s.trim() == cache_key)
            .unwrap_or(false);
    if !up_to_date {
        fs::write(runner_dir.join("Unit.swift"), &unit_source)?;
        fs::write(runner_dir.join("main.swift"), &driver)?;
        let _ = fs::remove_file(&binary);
        let compiled = if cfg!(windows) {
            let distro = runner::wsl_distro_name(root).ok_or_else(|| {
                anyhow::anyhow!("recording Swift needs swiftc: no WSL distro found on Windows")
            })?;
            let out = runner::wsl_exec(
                &distro,
                "swiftc",
                &[
                    WslArg::Plain("-suppress-warnings"),
                    WslArg::Path(&runner_dir.join("Unit.swift")),
                    WslArg::Path(&runner_dir.join("main.swift")),
                    WslArg::Plain("-o"),
                    WslArg::Path(&binary),
                ],
            )?;
            (
                out.status.success(),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                ),
            )
        } else {
            compile(
                &runner_dir.join("Unit.swift"),
                &runner_dir.join("main.swift"),
                &binary,
                &runner_dir,
            )?
        };
        if !compiled.0 {
            bail!(
                "compiling the Swift driver for {} failed:\n{}",
                function.name,
                compiled.1.trim()
            );
        }
        fs::write(&key_path, &cache_key)?;
    }

    let inputs_path = record_dir.join(format!("{tag}-swift-inputs-{}.json", function.name));
    let out_path = record_dir.join(format!("{tag}-swift-out-{}.jsonl", function.name));
    fs::write(&inputs_path, serde_json::to_vec(inputs)?)?;
    let _ = fs::remove_file(&out_path);

    let mut lines: Vec<String> = Vec::new();
    let mut start = 0usize;
    // Each round runs from `start`; a Swift trap kills the process, so the
    // cases it finished stay in the output file and the crashing case (the
    // first one with no line) is recorded as skipped before resuming after it.
    loop {
        if start >= inputs.len() {
            break;
        }
        let _ = fs::remove_file(&out_path);
        let start_text = start.to_string();
        let status_ok = if cfg!(windows) {
            let distro = runner::wsl_distro_name(root).ok_or_else(|| {
                anyhow::anyhow!("recording Swift needs swiftc: no WSL distro found on Windows")
            })?;
            let out = runner::wsl_bash_args(
                &distro,
                "exec \"$1\" \"$2\" \"$3\" \"$4\"\n",
                &[
                    WslArg::Path(&binary),
                    WslArg::Path(&inputs_path),
                    WslArg::Path(&out_path),
                    WslArg::Plain(&start_text),
                ],
            )?;
            out.status.success()
        } else {
            let output = Command::new(&binary)
                .arg(&inputs_path)
                .arg(&out_path)
                .arg(&start_text)
                .current_dir(&runner_dir)
                .output()
                .map_err(|e| {
                    anyhow::anyhow!(
                        "the Swift runner for {} is not runnable: {e}",
                        function.name
                    )
                })?;
            output.status.success()
        };
        let produced: Vec<String> = fs::read_to_string(&out_path)
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.to_string())
            .collect();
        let next = start + produced.len();
        lines.extend(produced);
        if status_ok {
            if next < inputs.len() {
                bail!(
                    "the Swift runner for {} exited early after {next} of {} case(s)",
                    function.name,
                    inputs.len()
                );
            }
            break;
        }
        if next >= inputs.len() {
            bail!(
                "the Swift runner for {} crashed after its last case",
                function.name
            );
        }
        // The case at `next` crashed the runtime: a Swift trap.
        let crash = serde_json::json!({
            "args": inputs[next],
            "outcome": { "skipped": "trapped (Swift runtime)" }
        });
        lines.push(crash.to_string());
        start = next + 1;
    }
    let _ = fs::remove_file(&inputs_path);
    let _ = fs::remove_file(&out_path);
    Ok(lines.join("\n"))
}

fn installed_swiftc_version() -> Option<String> {
    Command::new("swiftc")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
func twice(_ n: Double) -> Double {
    return n * 2.0
}

func clamp(_ n: Double, _ lo: Double, _ hi: Double) -> Double {
    if n < lo { return lo }
    return n
}

func slugify(_ text: String) -> String {
    return text
}

func countWords(_ text: String) -> Int {
    return 1
}

func doubleAll(_ xs: [Double]) -> [Double] {
    return xs
}

func noop() {
}

func labelled(n value: Double) -> Double {
    return value
}

func inline(n: Double) -> Double { return n }

func generic<T>(_ x: T) -> T {
    return x
}

func asyncOne(_ n: Double) async -> Double {
    return n
}
"#;

    #[test]
    fn parses_swift_functions_and_reports_the_rest() {
        let r = parse_functions(SRC);
        let names: Vec<&str> = r.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "twice",
                "clamp",
                "slugify",
                "countWords",
                "doubleAll",
                "noop"
            ]
        );
        let by = |n: &str| r.functions.iter().find(|f| f.name == n).unwrap();
        assert_eq!(by("twice").params[0].ty, Ty::F64);
        assert_eq!(by("clamp").params.len(), 3);
        assert_eq!(by("slugify").ret, Some(Ty::Str));
        assert_eq!(by("countWords").ret, Some(Ty::I64));
        assert_eq!(by("doubleAll").params[0].ty, Ty::vec(Ty::F64));
        assert_eq!(by("noop").ret, None);
        let skipped: Vec<&str> = r.skipped.iter().map(|(n, _)| n.as_str()).collect();
        assert!(skipped.contains(&"labelled"), "{skipped:?}");
        assert!(skipped.contains(&"generic"), "{skipped:?}");
        assert!(skipped.contains(&"asyncOne"), "{skipped:?}");
    }

    #[test]
    fn driver_converts_arguments_and_serialises_result() {
        let r = parse_functions("func twice(_ n: Double) -> Double {\n    return n * 2.0\n}\n");
        let d = driver_source(&r.functions[0]);
        assert!(d.contains("let a0 = asDouble(row[0])"), "{d}");
        assert!(d.contains("let result = try twice(a0)"), "{d}");
        assert!(
            d.contains("emit(argsJson, \"{\\\"ok\\\":\\(String(result))}\")"),
            "{d}"
        );
    }
}
