//! Kotlin source language: top-level `fun name(a: Double, ...): String {`
//! functions over `Double`, `Long`/`Int` (→ `i64`), `String`, `Boolean` and
//! `List<...>` of those.
//!
//! The recorder is a reflective JVM dispatcher compiled once with the unit by
//! `kotlinc` (cached per unit hash): `java -jar runner.jar <fn> <inputs>
//! <out>` calls the function with JSON arguments, coercing numbers to each
//! parameter's JVM type, and records returns or exception messages.

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Result, bail};
use serde_json::Value;

use crate::toolchain::runner::{self, WslArg};
use crate::unit::bloodport::{Function, Param};
use crate::unit::types::Ty;

#[derive(Debug, Default)]
pub struct KotlinParse {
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
        "Long" | "Int" => Some(Ty::I64),
        "String" => Some(Ty::Str),
        "Boolean" => Some(Ty::Bool),
        _ => {
            let inner = t.strip_prefix("List<")?.trim_end().strip_suffix('>')?;
            match inner.trim() {
                "Double" => Some(Ty::vec(Ty::F64)),
                "Long" | "Int" => Some(Ty::vec(Ty::I64)),
                "String" => Some(Ty::vec(Ty::Str)),
                "Boolean" => Some(Ty::vec(Ty::Bool)),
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

/// Parse top-level `fun` declarations with block bodies into `Function`s.
pub fn parse_functions(source: &str) -> KotlinParse {
    let mut out = KotlinParse::default();
    for raw in source.lines() {
        let line = raw.trim_end();
        let Some(rest) = line.strip_prefix("fun ") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(open) = rest.find('(') else {
            continue;
        };
        let name = rest[..open].trim().to_string();
        if name.is_empty() || !name.bytes().all(is_ident) {
            continue;
        }
        // Generic functions `fun <T> f(...)` or `fun f<T>(...)` stay in Kotlin.
        if name.starts_with('<') || name.contains('<') {
            out.skipped
                .push((name, "generic functions stay in Kotlin".to_string()));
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
        let after = rest[close + 1..].trim_start();
        let (ret_text, body_ok) = if let Some(ty) = after.strip_prefix(':') {
            match ty.trim().strip_suffix('{') {
                Some(rest) => (rest.trim().to_string(), true),
                None => (String::new(), false),
            }
        } else if after.starts_with('{') {
            (String::new(), true)
        } else {
            (String::new(), false)
        };
        if !body_ok {
            out.skipped.push((
                name,
                "expression-body or multi-line functions stay in Kotlin".to_string(),
            ));
            continue;
        }
        let ret = if ret_text.is_empty() || ret_text == "Unit" {
            None
        } else {
            match map_type(&ret_text) {
                Some(t) => Some(t),
                None => {
                    out.skipped.push((
                        name,
                        format!("return type `{ret_text}` stays in Kotlin (use Double, Long/Int, String, Boolean, List<...>, or Unit)"),
                    ));
                    continue;
                }
            }
        };
        let mut params = Vec::new();
        let mut ok = true;
        let mut reason = String::new();
        for part in split_top_level(params_text, b',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let Some((pname, ptype)) = part.split_once(':') else {
                ok = false;
                reason = format!("unsupported parameter `{part}`");
                break;
            };
            let pname = pname.trim();
            if pname.is_empty() || !pname.bytes().all(is_ident) || ptype.contains('=') {
                ok = false;
                reason = format!("unsupported parameter `{part}` (defaults stay in Kotlin)");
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
                        "parameter `{pname}` has type `{}` which stays in Kotlin (use Double, Long/Int, String, Boolean or List<...>)",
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

const DISPATCHER_KT: &str = r#"import java.io.File
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Modifier

object MiniJson {
    private var s = ""
    private var i = 0

    fun parse(text: String): Any? {
        s = text
        i = 0
        skip()
        return value()
    }

    private fun skip() {
        while (i < s.length && s[i].isWhitespace()) i++
    }

    private fun value(): Any? {
        skip()
        return when (s[i]) {
            '[' -> {
                i++
                val list = ArrayList<Any?>()
                skip()
                if (s[i] == ']') {
                    i++
                    return list
                }
                while (true) {
                    list.add(value())
                    skip()
                    when (s[i]) {
                        ',' -> i++
                        ']' -> { i++; break }
                        else -> break
                    }
                }
                list
            }
            '"' -> str()
            't' -> { i += 4; true }
            'f' -> { i += 5; false }
            'n' -> { i += 4; null }
            else -> num()
        }
    }

    private fun str(): String {
        i++
        val sb = StringBuilder()
        while (s[i] != '"') {
            if (s[i] == '\\') {
                i++
                when (s[i]) {
                    'n' -> sb.append('\n')
                    't' -> sb.append('\t')
                    'r' -> sb.append('\r')
                    'b' -> sb.append('\b')
                    'f' -> sb.append('\u000c')
                    '"' -> sb.append('"')
                    '\\' -> sb.append('\\')
                    '/' -> sb.append('/')
                    'u' -> {
                        sb.append(s.substring(i + 1, i + 5).toInt(16).toChar())
                        i += 4
                    }
                    else -> sb.append(s[i])
                }
            } else {
                sb.append(s[i])
            }
            i++
        }
        i++
        return sb.toString()
    }

    private fun num(): Number {
        val start = i
        while (i < s.length && (s[i].isDigit() || s[i] in "+-.eE")) i++
        val t = s.substring(start, i)
        return if (t.contains('.') || t.contains('e') || t.contains('E')) t.toDouble() else t.toLong()
    }
}

fun quote(s: String): String {
    val sb = StringBuilder("\"")
    for (c in s) {
        when {
            c == '\\' -> sb.append("\\\\")
            c == '"' -> sb.append("\\\"")
            c == '\n' -> sb.append("\\n")
            c == '\r' -> sb.append("\\r")
            c == '\t' -> sb.append("\\t")
            c < ' ' -> sb.append(String.format("\\u%04x", c.code))
            else -> sb.append(c)
        }
    }
    sb.append('"')
    return sb.toString()
}

fun toJson(v: Any?): String = when (v) {
    null -> "null"
    is String -> quote(v)
    is Boolean -> v.toString()
    is Double -> if (v.isFinite()) v.toString() else "\"non-finite\""
    is Float -> toJson(v.toDouble())
    is Number -> v.toString()
    is List<*> -> v.joinToString(",", "[", "]") { toJson(it) }
    is Array<*> -> v.joinToString(",", "[", "]") { toJson(it) }
    else -> quote(v.toString())
}

fun coerce(value: Any?, target: Class<*>): Any? {
    if (value == null) return null
    return when {
        target == java.lang.Double.TYPE || target == java.lang.Double::class.java -> (value as Number).toDouble()
        target == java.lang.Float.TYPE || target == java.lang.Float::class.java -> (value as Number).toFloat()
        target == java.lang.Long.TYPE || target == java.lang.Long::class.java -> (value as Number).toLong()
        target == java.lang.Integer.TYPE || target == java.lang.Integer::class.java -> (value as Number).toInt()
        target == java.lang.Short.TYPE || target == java.lang.Short::class.java -> (value as Number).toShort()
        target == java.lang.Byte.TYPE || target == java.lang.Byte::class.java -> (value as Number).toByte()
        target == java.lang.Boolean.TYPE || target == java.lang.Boolean::class.java -> value as Boolean
        target == String::class.java -> value as String
        else -> value
    }
}

fun main(args: Array<String>) {
    val fnName = args[0]
    val inputsPath = args[1]
    val outPath = args[2]
    val inputs = MiniJson.parse(File(inputsPath).readText()) as List<*>
    val cls = Class.forName("UnitKt")
    val out = StringBuilder()
    for (item in inputs) {
        val argList = item as List<*>
        val argsJson = toJson(argList)
        val method = cls.methods.firstOrNull {
            it.name == fnName && Modifier.isStatic(it.modifiers) && it.parameterCount == argList.size
        }
        if (method == null) {
            out.append("{\"fn\":${quote(fnName)},\"args\":$argsJson,\"outcome\":{\"throw\":\"no matching function\"}}\n")
            continue
        }
        try {
            val coerced = method.parameterTypes.mapIndexed { idx, t -> coerce(argList[idx], t) }.toTypedArray()
            val result = method.invoke(null, *coerced)
            if (result is Double && !result.isFinite()) {
                out.append("{\"fn\":${quote(fnName)},\"args\":$argsJson,\"outcome\":{\"skipped\":\"non-finite result\"}}\n")
            } else {
                out.append("{\"fn\":${quote(fnName)},\"args\":$argsJson,\"outcome\":{\"ok\":${toJson(result)}}}\n")
            }
        } catch (e: InvocationTargetException) {
            val cause = e.cause ?: e
            out.append("{\"fn\":${quote(fnName)},\"args\":$argsJson,\"outcome\":{\"throw\":${quote(cause.message ?: cause.toString())}}}\n")
        } catch (e: Exception) {
            out.append("{\"fn\":${quote(fnName)},\"args\":$argsJson,\"outcome\":{\"throw\":${quote(e.message ?: e.toString())}}}\n")
        }
    }
    File(outPath).writeText(out.toString())
}
"#;

/// Compile (cached) and run the Kotlin dispatcher for one function; returns JSON lines.
pub fn run(
    project: &Path,
    root: &Path,
    unit_abs: &Path,
    function: &Function,
    inputs: &[Vec<Value>],
    tag: &str,
) -> Result<String> {
    let record_dir = project.join(".blood-anything").join("record");
    let runner_dir = record_dir.join("kotlin-runner");
    fs::create_dir_all(&runner_dir)?;
    let unit_source = fs::read_to_string(unit_abs)?;
    let sha = crate::toolchain::sha256_hex(unit_abs)?;
    let sha_path = runner_dir.join("unit.sha");
    let jar = runner_dir.join("runner.jar");
    let up_to_date = jar.is_file()
        && fs::read_to_string(&sha_path)
            .map(|s| s.trim() == sha)
            .unwrap_or(false);
    if !up_to_date {
        fs::write(runner_dir.join("Unit.kt"), &unit_source)?;
        fs::write(runner_dir.join("Dispatcher.kt"), DISPATCHER_KT)?;
        let _ = fs::remove_file(&jar);
        let compile = if cfg!(windows) {
            let distro = runner::wsl_distro_name(root).ok_or_else(|| {
                anyhow::anyhow!("recording Kotlin needs kotlinc: no WSL distro found on Windows")
            })?;
            runner::wsl_exec(
                &distro,
                "kotlinc",
                &[
                    WslArg::Plain("-nowarn"),
                    WslArg::Path(&runner_dir.join("Unit.kt")),
                    WslArg::Path(&runner_dir.join("Dispatcher.kt")),
                    WslArg::Plain("-include-runtime"),
                    WslArg::Plain("-d"),
                    WslArg::Path(&jar),
                ],
            )?
        } else {
            Command::new("kotlinc")
                .arg("-nowarn")
                .arg(runner_dir.join("Unit.kt"))
                .arg(runner_dir.join("Dispatcher.kt"))
                .arg("-include-runtime")
                .arg("-d")
                .arg(&jar)
                .current_dir(&runner_dir)
                .output()
                .map_err(|e| anyhow::anyhow!("`kotlinc` is not runnable: {e}"))?
        };
        if !compile.status.success() {
            bail!(
                "compiling the Kotlin runner failed:\n{}{}",
                String::from_utf8_lossy(&compile.stdout).trim(),
                String::from_utf8_lossy(&compile.stderr).trim()
            );
        }
        fs::write(&sha_path, &sha)?;
    }

    let inputs_path = record_dir.join(format!("{tag}-kt-inputs-{}.json", function.name));
    let out_path = record_dir.join(format!("{tag}-kt-out-{}.jsonl", function.name));
    fs::write(&inputs_path, serde_json::to_vec(inputs)?)?;
    let _ = fs::remove_file(&out_path);
    let run_out = if cfg!(windows) {
        let distro = runner::wsl_distro_name(root).ok_or_else(|| {
            anyhow::anyhow!("recording Kotlin needs java: no WSL distro found on Windows")
        })?;
        runner::wsl_exec(
            &distro,
            "java",
            &[
                WslArg::Plain("-Dfile.encoding=UTF-8"),
                WslArg::Plain("-jar"),
                WslArg::Path(&jar),
                WslArg::Plain(&function.name),
                WslArg::Path(&inputs_path),
                WslArg::Path(&out_path),
            ],
        )?
    } else {
        Command::new("java")
            .arg("-Dfile.encoding=UTF-8")
            .arg("-jar")
            .arg(&jar)
            .arg(&function.name)
            .arg(&inputs_path)
            .arg(&out_path)
            .output()
            .map_err(|e| anyhow::anyhow!("`java` is not runnable: {e}"))?
    };
    if !run_out.status.success() {
        bail!(
            "the Kotlin recorder for {} exited with {:?}:\n{}",
            function.name,
            run_out.status.code(),
            String::from_utf8_lossy(&run_out.stderr).trim()
        );
    }
    Ok(fs::read_to_string(&out_path).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
fun twice(n: Double): Double {
    return n * 2.0
}

fun clamp(n: Double, lo: Double, hi: Double): Double {
    return n
}

fun slugify(text: String): String {
    return text
}

fun countWords(text: String): Long {
    return 1L
}

fun doubleAll(xs: List<Double>): List<Double> {
    return xs
}

fun noop() {
}

fun inlineBody(n: Double): Double = n * 2.0

fun nullable(s: String?): String {
    return s ?: ""
}
"#;

    #[test]
    fn parses_kotlin_functions_and_reports_the_rest() {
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
        assert!(skipped.contains(&"inlineBody"), "{skipped:?}");
        assert!(skipped.contains(&"nullable"), "{skipped:?}");
    }
}
