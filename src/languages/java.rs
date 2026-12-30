//! Java source language: `public static` methods of a class (the file must be
//! named after its public class), over `int`, `double`, `boolean`, `String`
//! and their arrays.
//!
//! The recorder is a generated `Recorder.java` compiled together with the
//! unit by `javac` and run by `java`: it calls each method with literal
//! arguments and prints one JSON line per call; `Exception`s are recorded as
//! throws with `getMessage()` (the Blood port then `fail`s `PortFault` with
//! the same message).

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use serde_json::Value;

use crate::unit::bloodport::{Function, Param};
use crate::unit::types::Ty;

#[derive(Debug, Default)]
pub struct JavaParse {
    pub functions: Vec<Function>,
    pub skipped: Vec<(String, String)>,
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$'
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

fn matching_close(bytes: &[u8], open: usize, o: u8, c: u8) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' || b == b'\'' {
            i = skip_string(bytes, i);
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
        if b == b'"' || b == b'\'' {
            i = skip_string(bytes, i);
            continue;
        }
        match b {
            b'(' | b'[' | b'{' | b'<' => stack.push(b),
            b')' | b']' | b'}' | b'>' => {
                if !stack.is_empty() {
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

fn map_type(text: &str) -> Option<Ty> {
    let t = text.trim().replace(" []", "[]");
    match t.as_str() {
        "int" => Some(Ty::I64),
        "double" => Some(Ty::F64),
        "boolean" => Some(Ty::Bool),
        "String" => Some(Ty::Str),
        "int[]" => Some(Ty::vec(Ty::I64)),
        "double[]" => Some(Ty::vec(Ty::F64)),
        "boolean[]" => Some(Ty::vec(Ty::Bool)),
        "String[]" => Some(Ty::vec(Ty::Str)),
        _ => None,
    }
}

/// `package foo.bar;` at the top of the file, if any.
pub fn package_of(source: &str) -> Option<String> {
    let bytes = source.as_bytes();
    let pos = find_word(bytes, 0, "package")?;
    // Only accept it before any class body.
    if source[..pos].contains("class ") || source[..pos].contains("interface ") {
        return None;
    }
    let start = skip_ws(bytes, pos + "package".len());
    let end = source[start..].find(';')? + start;
    let name = source[start..end].trim();
    if !name.is_empty() && name.bytes().all(|b| is_ident(b) || b == b'.') {
        Some(name.to_string())
    } else {
        None
    }
}

/// Parse `public static` methods of a Java class into `Function`s.
pub fn parse_functions(source: &str) -> JavaParse {
    let mut out = JavaParse::default();
    let bytes = source.as_bytes();
    let mut search = 0usize;
    while let Some(pos) = find_word(bytes, search, "public") {
        search = pos + 1;
        let mut i = skip_ws(bytes, pos + "public".len());
        if find_word(bytes, i, "static") != Some(i) {
            continue;
        }
        i = skip_ws(bytes, i + "static".len());
        // Return type: one or two words plus optional `[]`.
        let type_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric()
                || matches!(bytes[i], b'_' | b'$' | b'[' | b']' | b' ' | b'\t'))
        {
            i += 1;
        }
        let ret_and_name = source[type_start..i].trim().to_string();
        // The identifier loop swallowed the method name too; split off the name.
        let Some((ret_part, method_name)) = ret_and_name.rsplit_once(char::is_whitespace) else {
            continue;
        };
        let method_name = method_name.trim().to_string();
        let ret_text = ret_part.trim().to_string();
        if method_name.is_empty() || !method_name.bytes().all(is_ident) {
            continue;
        }
        // The type scan stopped right after the name; skip whitespace only.
        let after_name = i; // source[..i] ended right at end of name
        let _ = after_name;
        // Find the `(` that must follow the name.
        let open = skip_ws(bytes, i);
        if open >= bytes.len() || bytes[open] != b'(' {
            continue;
        }
        // `ret_part` may contain extra modifiers on the same line; any word that
        // maps to a type is the return type.
        let ret_word = ret_text.split_whitespace().next_back().unwrap_or("");
        let Some(close) = matching_close(bytes, open, b'(', b')') else {
            continue;
        };
        let params_text = &source[open + 1..close];
        let mut after = skip_ws(bytes, close + 1);
        // `throws ...` clauses stay in Java.
        if find_word(bytes, after, "throws") == Some(after) {
            out.skipped.push((
                method_name,
                "methods with `throws` stay in Java".to_string(),
            ));
            continue;
        }
        if after >= bytes.len() || bytes[after] != b'{' {
            // Abstract/interface or annotation in between: leave it.
            if after < bytes.len() && bytes[after] != b'{' {
                out.skipped.push((
                    method_name,
                    "methods without a body (abstract/interface) stay in Java".to_string(),
                ));
            }
            continue;
        }
        let _ = &mut after;

        let ret = if ret_word == "void" {
            None
        } else {
            match map_type(ret_word) {
                Some(t) => Some(t),
                None => {
                    out.skipped.push((
                        method_name,
                        format!("return type `{ret_word}` stays in Java (use int, double, boolean, String or arrays)"),
                    ));
                    continue;
                }
            }
        };

        let mut params = Vec::new();
        let mut ok = true;
        let mut reason = String::new();
        for raw in split_top_level(params_text, b',') {
            let raw = raw.trim();
            if raw.is_empty() {
                continue;
            }
            // `final` modifier is accepted.
            let raw = raw.strip_prefix("final ").unwrap_or(raw).trim();
            let Some((ptype, pname)) = raw.rsplit_once(char::is_whitespace) else {
                ok = false;
                reason = format!("unsupported parameter `{raw}`");
                break;
            };
            let pname = pname.trim();
            if pname.is_empty() || !pname.bytes().all(is_ident) {
                ok = false;
                reason = format!("unsupported parameter `{raw}`");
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
                        "parameter `{pname}` has type `{}` which stays in Java (use int, double, boolean, String or arrays)",
                        ptype.trim()
                    );
                    break;
                }
            }
        }
        if !ok {
            out.skipped.push((method_name, reason));
            continue;
        }
        out.functions.push(Function {
            name: method_name,
            params,
            ret,
        });
    }
    out
}

// ------------------------------------------------------------------ recorder

fn java_str_lit(s: &str) -> String {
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
        Ty::Str => value.as_str().map(java_str_lit),
        Ty::F64 => value.as_f64().map(|x| {
            let s = format!("{x:?}");
            if s.contains('.') || s.contains('e') || s.contains('E') {
                s
            } else {
                format!("{s}.0")
            }
        }),
        Ty::I64 => value.as_i64().map(|n| format!("{n}")),
        Ty::Bool => value.as_bool().map(|b| b.to_string()),
        Ty::Vec { elem } => {
            let items = value.as_array()?;
            let (kind, cast) = match elem.as_ref() {
                Ty::Str => ("String", "new String[]"),
                Ty::F64 => ("double", "new double[]"),
                Ty::I64 => ("int", "new int[]"),
                Ty::Bool => ("boolean", "new boolean[]"),
                _ => return None,
            };
            let _ = kind;
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                parts.push(arg_lit(elem, item)?);
            }
            Some(format!("{cast}{{{}}}", parts.join(", ")))
        }
        _ => None,
    }
}

fn value_expr(ty: &Ty, expr: &str) -> Option<String> {
    match ty {
        Ty::Str => Some(format!("jstr({expr})")),
        Ty::F64 => Some(format!("jf64({expr})")),
        Ty::I64 => Some(format!("Long.toString({expr})")),
        Ty::Bool => Some(format!("Boolean.toString({expr})")),
        Ty::Vec { elem } => match elem.as_ref() {
            Ty::Str => Some(format!("jstrArr({expr})")),
            Ty::F64 => Some(format!("jf64Arr({expr})")),
            Ty::I64 => Some(format!("jintArr({expr})")),
            Ty::Bool => Some(format!("jboolArr({expr})")),
            _ => None,
        },
        _ => None,
    }
}

const PRELUDE: &str = r#"public class Recorder {
    static String esc(String s) {
        StringBuilder o = new StringBuilder();
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '\\': o.append("\\\\"); break;
                case '"': o.append("\\\""); break;
                case '\n': o.append("\\n"); break;
                case '\r': o.append("\\r"); break;
                case '\t': o.append("\\t"); break;
                default:
                    if (c < 0x20) o.append(String.format(java.util.Locale.ROOT, "\\u%04x", (int) c));
                    else o.append(c);
            }
        }
        return o.toString();
    }
    static String jstr(String s) { return "\"" + esc(s) + "\""; }
    static String jf64(double v) {
        if (v == Math.rint(v) && Math.abs(v) < 1e15) return String.format(java.util.Locale.ROOT, "%.1f", v);
        return Double.toString(v);
    }
    static String jstrArr(String[] v) {
        StringBuilder o = new StringBuilder("[");
        for (int i = 0; i < v.length; i++) { if (i > 0) o.append(","); o.append(jstr(v[i])); }
        return o.append("]").toString();
    }
    static String jf64Arr(double[] v) {
        StringBuilder o = new StringBuilder("[");
        for (int i = 0; i < v.length; i++) { if (i > 0) o.append(","); o.append(jf64(v[i])); }
        return o.append("]").toString();
    }
    static String jintArr(int[] v) {
        StringBuilder o = new StringBuilder("[");
        for (int i = 0; i < v.length; i++) { if (i > 0) o.append(","); o.append(v[i]); }
        return o.append("]").toString();
    }
    static String jboolArr(boolean[] v) {
        StringBuilder o = new StringBuilder("[");
        for (int i = 0; i < v.length; i++) { if (i > 0) o.append(","); o.append(v[i]); }
        return o.append("]").toString();
    }
"#;

fn render_recorder(
    class: &str,
    package: Option<&str>,
    function: &Function,
    inputs: &[Vec<Value>],
) -> Result<String> {
    let name = &function.name;
    let mut out = String::new();
    if let Some(pkg) = package {
        out.push_str(&format!("import {pkg}.{class};\n"));
    }
    out.push_str(PRELUDE);
    out.push_str("    public static void main(String[] args) {\n");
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
                    "cannot express {value} as a Java literal for {}",
                    param.ty.blood()
                )
            })?;
            lits.push(lit);
        }
        let call = format!("{class}.{name}({})", lits.join(", "));
        let args_json = serde_json::to_string(args)?;
        out.push_str("        {\n");
        out.push_str(&format!(
            "            String argsJson = {};\n",
            java_str_lit(&args_json)
        ));
        out.push_str("            try {\n");
        match &function.ret {
            Some(ty) => {
                let expr = value_expr(ty, "v").ok_or_else(|| {
                    anyhow::anyhow!(
                        "return type {} cannot be serialised by the Java recorder",
                        ty.blood()
                    )
                })?;
                out.push_str(&format!("                {} v = {call};\n", java_type(ty)?));
                out.push_str(&format!(
                    "                System.out.println(\"{{\\\"fn\\\":\\\"{name}\\\",\\\"args\\\":\" + argsJson + \",\\\"outcome\\\":{{\\\"ok\\\":\" + {expr} + \"}}}}\");\n"
                ));
            }
            None => {
                out.push_str(&format!("                {call};\n"));
                out.push_str(&format!(
                    "                System.out.println(\"{{\\\"fn\\\":\\\"{name}\\\",\\\"args\\\":\" + argsJson + \",\\\"outcome\\\":{{\\\"ok\\\":null}}}}\");\n"
                ));
            }
        }
        out.push_str("            } catch (Exception e) {\n");
        out.push_str(&format!(
            "                System.out.println(\"{{\\\"fn\\\":\\\"{name}\\\",\\\"args\\\":\" + argsJson + \",\\\"outcome\\\":{{\\\"throw\\\":\\\"\" + esc(String.valueOf(e.getMessage())) + \"\\\"}}}}\");\n"
        ));
        out.push_str("            }\n        }\n");
    }
    out.push_str("    }\n}\n");
    Ok(out)
}

fn java_type(ty: &Ty) -> Result<&'static str> {
    match ty {
        Ty::Str => Ok("String"),
        Ty::F64 => Ok("double"),
        Ty::I64 => Ok("int"),
        Ty::Bool => Ok("boolean"),
        Ty::Vec { elem } => match elem.as_ref() {
            Ty::Str => Ok("String[]"),
            Ty::F64 => Ok("double[]"),
            Ty::I64 => Ok("int[]"),
            Ty::Bool => Ok("boolean[]"),
            _ => bail!("unsupported Java array element type"),
        },
        _ => bail!("unsupported Java type {}", ty.blood()),
    }
}

/// Locate an executable on PATH (`javac.exe` / `javac` depending on platform).
fn find_tool(name: &str) -> Option<std::path::PathBuf> {
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(&exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Compile and run the generated Java recorder for one function; returns JSON lines.
pub fn run(
    project: &Path,
    unit_abs: &Path,
    function: &Function,
    inputs: &[Vec<Value>],
    tag: &str,
) -> Result<String> {
    let source = fs::read_to_string(unit_abs)?;
    let package = package_of(&source);
    let class = unit_abs
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "cannot derive the Java class name from {}",
                unit_abs.display()
            )
        })?
        .to_string();
    let work = project.join(".blood-anything").join("record");
    let classes = work.join("java-classes");
    fs::create_dir_all(&classes)?;
    let src = render_recorder(&class, package.as_deref(), function, inputs)?;
    let rec_java = work.join(format!("{tag}-Recorder.java"));
    fs::write(&rec_java, src)?;
    // javac requires the public class name to match the file name.
    let named = work.join("Recorder.java");
    fs::write(&named, fs::read_to_string(&rec_java)?)?;

    // Compile with the `javac` on PATH, but run with the `java` that belongs to
    // the same JDK: another (older) `java` earlier on PATH cannot load its
    // class files (e.g. Zulu 11 before Adoptium 21 on Windows).
    let javac = find_tool("javac")
        .ok_or_else(|| anyhow::anyhow!("`javac` is not on PATH (install a JDK 17+)"))?;
    let java_name = if cfg!(windows) { "java.exe" } else { "java" };
    let sibling = javac.with_file_name(java_name);
    let java = if sibling.is_file() {
        sibling
    } else {
        find_tool("java").ok_or_else(|| anyhow::anyhow!("`java` is not on PATH"))?
    };

    let compile = Command::new(&javac)
        .args(["-encoding", "UTF-8", "-d"])
        .arg(&classes)
        .arg(unit_abs)
        .arg(&named)
        .current_dir(&work)
        .output()
        .map_err(|e| anyhow::anyhow!("running {}: {e}", javac.display()))?;
    if !compile.status.success() {
        bail!(
            "compiling the Java recorder for {} failed:\n{}",
            function.name,
            String::from_utf8_lossy(&compile.stderr).trim()
        );
    }
    let run_out = Command::new(&java)
        .arg("-Dfile.encoding=UTF-8")
        .arg("-cp")
        .arg(&classes)
        .arg("Recorder")
        .current_dir(project)
        .output()
        .map_err(|e| anyhow::anyhow!("running {}: {e}", java.display()))?;
    if !run_out.status.success() {
        bail!(
            "the Java recorder for {} exited with {:?}:\n{}",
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
package demo.text;

public class TextKit {
    public static double twice(double n) { return n * 2.0; }

    public static String slugify(String text) { return text; }

    public static int countWords(String text) { return 1; }

    public static double[] doubleAll(double[] xs) { return xs; }

    public static boolean isBlank(String text) { return text.isEmpty(); }

    public static void noop() {}

    public static long unsupported(long n) { return n; }

    public int instanceMethod(int n) { return n; }

    public static double throwing(double n) throws Exception { return n; }
}
"#;

    #[test]
    fn parses_public_static_methods_and_reports_the_rest() {
        let r = parse_functions(SRC);
        let names: Vec<&str> = r.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "twice",
                "slugify",
                "countWords",
                "doubleAll",
                "isBlank",
                "noop"
            ]
        );
        let by = |n: &str| r.functions.iter().find(|f| f.name == n).unwrap();
        assert_eq!(by("twice").params[0].ty, Ty::F64);
        assert_eq!(by("slugify").ret, Some(Ty::Str));
        assert_eq!(by("countWords").ret, Some(Ty::I64));
        assert_eq!(by("doubleAll").params[0].ty, Ty::vec(Ty::F64));
        assert_eq!(by("noop").ret, None);
        let skipped: Vec<&str> = r.skipped.iter().map(|(n, _)| n.as_str()).collect();
        assert!(skipped.contains(&"unsupported"), "{skipped:?}");
        assert!(skipped.contains(&"throwing"), "{skipped:?}");
        assert!(!names.contains(&"instanceMethod"));
        assert_eq!(package_of(SRC).as_deref(), Some("demo.text"));
    }

    #[test]
    fn builds_java_literals_and_recorder_source() {
        assert_eq!(arg_lit(&Ty::Str, &json!("a\"b")).unwrap(), "\"a\\\"b\"");
        assert_eq!(arg_lit(&Ty::F64, &json!(2.0)).unwrap(), "2.0");
        assert_eq!(arg_lit(&Ty::I64, &json!(-5)).unwrap(), "-5");
        assert_eq!(
            arg_lit(&Ty::vec(Ty::Str), &json!(["a", "b"])).unwrap(),
            "new String[]{\"a\", \"b\"}"
        );
        assert_eq!(
            arg_lit(&Ty::vec(Ty::F64), &json!([])).unwrap(),
            "new double[]{}"
        );
        let function = Function {
            name: "twice".into(),
            params: vec![Param {
                name: "n".into(),
                ty: Ty::F64,
            }],
            ret: Some(Ty::F64),
        };
        let src =
            render_recorder("TextKit", Some("demo.text"), &function, &[vec![json!(2.0)]]).unwrap();
        assert!(src.starts_with("import demo.text.TextKit;"));
        assert!(src.contains("double v = TextKit.twice(2.0);"));
        assert!(src.contains("jf64(v)"));
    }
}
