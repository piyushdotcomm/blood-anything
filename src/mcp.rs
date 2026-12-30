//! `blood-anything mcp` (a stdio JSON-RPC MCP server exposing the CLI as
//! tools) and `blood-anything setup` (writes the project-local MCP config and
//! the agent skill).

use std::fs;
use std::io::{BufRead, Write};
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};
use serde_json::{Value, json};

const SKILL: &str = include_str!("../skills/blood-anything/SKILL.md");

fn tool_defs() -> Value {
    json!([
        {
            "name": "status",
            "description": "Report the current port: pin vs installed compiler, recording seal, verified mark, guards, per-function cases. Writes blood-port/REPORT.md.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "record",
            "description": "Record what a .ts/.js/.py/.rs/.java/.c/.go/.rb/.php/.cs/.kt/.ps1/.swift unit's functions do and scaffold blood-port/ with a stub src/port.blood.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file": {"type": "string", "description": "Path to the source file, relative to the project"},
                    "functions": {"type": "array", "items": {"type": "string"}, "description": "Only record these functions"},
                    "inputs": {"type": "string", "description": "Optional JSON file of extra {\"fn\", \"args\"} rows"}
                },
                "required": ["file"]
            }
        },
        {
            "name": "diff",
            "description": "Replay every recorded case against blood-port/src/port.blood and report failing cases (and waived known diffs).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "strict": {"type": "boolean", "description": "Refuse waived known differences"}
                }
            }
        },
        {
            "name": "waive",
            "description": "Record currently failing recorded cases as exact known-diff waivers with a reason. A waiver only covers the exact observed port output, never held-out fresh inputs; strict diff/gate refuse it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cases": {"type": "array", "items": {"type": "string"}, "description": "Failing case names (case_0012 or 12)"},
                    "func": {"type": "string", "description": "Waive every currently failing case of this function"},
                    "all": {"type": "boolean", "description": "Waive every currently failing case"},
                    "reason": {"type": "string", "description": "Why this difference is known and acceptable (at least 8 characters)"}
                },
                "required": ["reason"]
            }
        },
        {
            "name": "unwaive",
            "description": "Remove known-diff waivers by case, all at once, or only the ones that hold nothing now (their case passes).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cases": {"type": "array", "items": {"type": "string"}},
                    "all": {"type": "boolean"},
                    "stale": {"type": "boolean", "description": "Remove only waivers that hold nothing now"}
                }
            }
        },
        {
            "name": "migrate",
            "description": "Carry the port to the installed Blood version with Blood's bundled migrations, then replay every case.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "gate",
            "description": "Definition of done: source, recording seal, exports, purity, literals, baseline, stubs, check, lint, every recorded case and fresh held-out inputs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "held_out_seed": {"type": "integer", "description": "Replay a specific held-out run"},
                    "held_out_cases": {"type": "integer", "description": "Total fresh held-out inputs (default 48; 0 disables)"},
                    "strict": {"type": "boolean", "description": "Refuse waived known differences"}
                }
            }
        },
        {
            "name": "fuzz",
            "description": "Run fresh random + perturbed inputs through the original and the port without keeping them.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "seed": {"type": "integer"},
                    "count": {"type": "integer", "description": "Total fresh inputs across all functions (default 24)"},
                    "keep": {"type": "boolean", "description": "Append mismatching inputs to blood-port/cases.jsonl"}
                }
            }
        },
        {
            "name": "report",
            "description": "Write blood-port/REPORT.md and print the port's state.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "analyze",
            "description": "Rank candidate source files in a repository by bridgeable functions and risks (static, no model).",
            "inputSchema": {
                "type": "object",
                "properties": {"path": {"type": "string", "description": "File or directory to scan (default: the project)"}}
            }
        },
        {
            "name": "app_record",
            "description": "Whole-app black-box recording: run the original CLI on documented `$ ...` example lines and --inputs rows, twice per case, and save the cases in app-cases/.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": {"type": "array", "items": {"type": "string"}, "description": "The original command and fixed arguments, e.g. [\"python3\", \"cli.py\"]"},
                    "inputs": {"type": "string", "description": "Optional JSONL/JSON file of {\"name\",\"args\",\"stdin\",\"env\",\"files\",\"remove\"} rows"},
                    "name": {"type": "string", "description": "App name (default: the folder name)"},
                    "timeout": {"type": "integer", "description": "Per-case timeout in seconds"},
                    "fresh": {"type": "array", "items": {"type": "string"}, "description": "Files/folders snapshotted and copied into a fresh folder before every case"},
                    "normalize": {"type": "array", "items": {"type": "string"}, "description": "timestamps, uuids, key-order, or NAME=REGEX"}
                },
                "required": ["command"]
            }
        },
        {
            "name": "app_replay",
            "description": "Replay every recorded app case against the original, --build, or the Blood front door; writes app-cases/replay-report.md with distinct differences and fallback rate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "build": {"type": "string", "description": "Replay this command instead of the Blood front door"},
                    "case": {"type": "string", "description": "Rerun one case by name or unique prefix"},
                    "redact": {"type": "boolean", "description": "Report failures as shapes only (no outputs, arguments or paths)"}
                }
            }
        },
        {
            "name": "app_front_door",
            "description": "Scaffold blood-app/: a Blood front door that passes every command to the original, then build and replay it.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "app_wire",
            "description": "Route a command (or the app's own name for no-arg/flag/unknown argv) to a gated unit; writes glue once, rebuilds and replays.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "unit": {"type": "string", "description": "Unit folder holding blood-port/ (relative to the app)"},
                    "command": {"type": "string", "description": "Command name, or the app's own name for root argv"},
                    "skip_gate": {"type": "boolean", "description": "Skip running gate on the unit first"}
                },
                "required": ["unit", "command"]
            }
        },
        {
            "name": "app_lift",
            "description": "Lift the app to pure Blood: strict gates, no TODO(glue), 0% fallback, original hidden during a replay of a lifted copy; then removes the fallback path.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "app_drift",
            "description": "Check the original and the build against the recording: per-case port regressions vs original-changed cases; writes app-cases/drift-report.md.",
            "inputSchema": {
                "type": "object",
                "properties": {"build": {"type": "string", "description": "Replay this command instead of the Blood front door"}}
            }
        }
    ])
}

fn text_result(text: String, is_error: bool) -> Value {
    json!({
        "content": [{"type": "text", "text": text}],
        "isError": is_error
    })
}

fn call_tool(root: &Path, project: &Path, params: &Value) -> Result<Value> {
    let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let mut cli: Vec<String> = vec!["--root".into(), root.display().to_string()];
    let bad = |msg: String| Ok::<Value, anyhow::Error>(text_result(msg, true));
    match name {
        "status" | "report" => cli.push("report".into()),
        "diff" => {
            cli.push("diff".into());
            if args
                .get("strict")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                cli.push("--strict".into());
            }
        }
        "waive" => {
            cli.push("waive".into());
            let Some(reason) = args.get("reason").and_then(|v| v.as_str()) else {
                return bad(
                    "waive needs a `reason` argument saying why this difference is known"
                        .to_string(),
                );
            };
            if let Some(cases) = args.get("cases").and_then(|v| v.as_array()) {
                for c in cases {
                    if let Some(c) = c.as_str() {
                        cli.push(c.to_string());
                    }
                }
            }
            if let Some(func) = args.get("func").and_then(|v| v.as_str()) {
                cli.push("--fn".into());
                cli.push(func.to_string());
            }
            if args.get("all").and_then(|v| v.as_bool()).unwrap_or(false) {
                cli.push("--all".into());
            }
            cli.push("--reason".into());
            cli.push(reason.to_string());
        }
        "unwaive" => {
            cli.push("unwaive".into());
            if let Some(cases) = args.get("cases").and_then(|v| v.as_array()) {
                for c in cases {
                    if let Some(c) = c.as_str() {
                        cli.push(c.to_string());
                    }
                }
            }
            if args.get("all").and_then(|v| v.as_bool()).unwrap_or(false) {
                cli.push("--all".into());
            }
            if args.get("stale").and_then(|v| v.as_bool()).unwrap_or(false) {
                cli.push("--stale".into());
            }
        }
        "migrate" => cli.push("migrate".into()),
        "record" => {
            let Some(file) = args.get("file").and_then(|v| v.as_str()) else {
                return bad("record needs a `file` argument".to_string());
            };
            cli.push("record".into());
            cli.push(file.to_string());
            if let Some(fns) = args.get("functions").and_then(|v| v.as_array()) {
                for f in fns {
                    if let Some(f) = f.as_str() {
                        cli.push("--fn".into());
                        cli.push(f.to_string());
                    }
                }
            }
            if let Some(inputs) = args.get("inputs").and_then(|v| v.as_str()) {
                cli.push("--inputs".into());
                cli.push(inputs.to_string());
            }
        }
        "gate" => {
            cli.push("gate".into());
            if let Some(seed) = args.get("held_out_seed").and_then(|v| v.as_u64()) {
                cli.push("--held-out-seed".into());
                cli.push(seed.to_string());
            }
            if let Some(count) = args.get("held_out_cases").and_then(|v| v.as_u64()) {
                cli.push("--held-out-cases".into());
                cli.push(count.to_string());
            }
            if args
                .get("strict")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                cli.push("--strict".into());
            }
        }
        "fuzz" => {
            cli.push("fuzz".into());
            if let Some(seed) = args.get("seed").and_then(|v| v.as_u64()) {
                cli.push("--seed".into());
                cli.push(seed.to_string());
            }
            if let Some(count) = args.get("count").and_then(|v| v.as_u64()) {
                cli.push("--count".into());
                cli.push(count.to_string());
            }
            if args.get("keep").and_then(|v| v.as_bool()).unwrap_or(false) {
                cli.push("--keep".into());
            }
        }
        "analyze" => {
            cli.push("analyze".into());
            if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
                cli.push(path.to_string());
            }
        }
        "app_record" => {
            cli.push("app".into());
            cli.push("record".into());
            cli.push(".".into());
            if let Some(name) = args.get("name").and_then(|v| v.as_str()) {
                cli.push("--name".into());
                cli.push(name.to_string());
            }
            if let Some(timeout) = args.get("timeout").and_then(|v| v.as_u64()) {
                cli.push("--timeout".into());
                cli.push(timeout.to_string());
            }
            if let Some(inputs) = args.get("inputs").and_then(|v| v.as_str()) {
                cli.push("--inputs".into());
                cli.push(inputs.to_string());
            }
            if let Some(list) = args.get("fresh").and_then(|v| v.as_array()) {
                for f in list.iter().filter_map(|v| v.as_str()) {
                    cli.push("--fresh".into());
                    cli.push(f.to_string());
                }
            }
            if let Some(list) = args.get("normalize").and_then(|v| v.as_array()) {
                for n in list.iter().filter_map(|v| v.as_str()) {
                    cli.push("--normalize".into());
                    cli.push(n.to_string());
                }
            }
            let Some(command) = args.get("command").and_then(|v| v.as_array()) else {
                return bad(
                    "app_record needs a `command` array, e.g. [\"python3\", \"cli.py\"]"
                        .to_string(),
                );
            };
            let words: Vec<String> = command
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect();
            if words.is_empty() {
                return bad("app_record needs a non-empty `command` array".to_string());
            }
            cli.push("--".into());
            cli.extend(words);
        }
        "app_replay" => {
            cli.push("app".into());
            cli.push("replay".into());
            cli.push(".".into());
            if let Some(build) = args.get("build").and_then(|v| v.as_str()) {
                cli.push("--build".into());
                cli.push(build.to_string());
            }
            if let Some(case) = args.get("case").and_then(|v| v.as_str()) {
                cli.push("--case".into());
                cli.push(case.to_string());
            }
            if args
                .get("redact")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                cli.push("--redact".into());
            }
        }
        "app_front_door" => {
            cli.push("app".into());
            cli.push("front-door".into());
            cli.push(".".into());
        }
        "app_wire" => {
            cli.push("app".into());
            cli.push("wire".into());
            let Some(unit) = args.get("unit").and_then(|v| v.as_str()) else {
                return bad("app_wire needs a `unit` folder argument".to_string());
            };
            let Some(command) = args.get("command").and_then(|v| v.as_str()) else {
                return bad("app_wire needs a `command` argument".to_string());
            };
            cli.push(unit.to_string());
            cli.push("--command".into());
            cli.push(command.to_string());
            if args
                .get("skip_gate")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                cli.push("--skip-gate".into());
            }
        }
        "app_lift" => {
            cli.push("app".into());
            cli.push("lift".into());
            cli.push(".".into());
        }
        "app_drift" => {
            cli.push("app".into());
            cli.push("drift".into());
            cli.push(".".into());
            if let Some(build) = args.get("build").and_then(|v| v.as_str()) {
                cli.push("--build".into());
                cli.push(build.to_string());
            }
        }
        other => return bad(format!("unknown tool `{other}`")),
    }
    let exe = std::env::current_exe().context("locating the blood-anything binary")?;
    let out = Command::new(exe)
        .args(&cli)
        .current_dir(project)
        .output()
        .context("running blood-anything")?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    Ok(text_result(text, !out.status.success()))
}

/// Serve MCP over stdin/stdout (newline-delimited JSON-RPC 2.0).
pub fn serve(root: &Path, project: &Path) -> Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let id = request.get("id").cloned();
        let method = request.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        let reply: Option<Value> = match method {
            "initialize" => Some(json!({
                "protocolVersion": params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("2024-11-05"),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "blood-anything", "version": env!("CARGO_PKG_VERSION")}
            })),
            "notifications/initialized" | "notifications/cancelled" => None,
            "ping" => Some(json!({})),
            "tools/list" => Some(json!({"tools": tool_defs()})),
            "tools/call" => Some(call_tool(root, project, &params)?),
            _ => id.as_ref().map(|_| {
                json!({"error": {"code": -32601, "message": format!("method not found: {method}")}})
            }),
        };
        if let (Some(id), Some(reply)) = (id, reply) {
            let message = if reply.get("error").is_some() {
                let mut obj = json!({"jsonrpc": "2.0", "id": id});
                obj["error"] = reply["error"].clone();
                obj
            } else {
                json!({"jsonrpc": "2.0", "id": id, "result": reply})
            };
            writeln!(stdout, "{}", serde_json::to_string(&message)?)?;
            stdout.flush()?;
        }
    }
    Ok(())
}

/// `setup`: write the project-local MCP config (`.mcp.json`) and the agent
/// skill (`.claude/skills/blood-anything/SKILL.md` and
/// `.agents/skills/blood-anything/SKILL.md`); `--remove` deletes them again.
pub fn setup(root: &Path, project: &Path, remove: bool) -> Result<()> {
    let exe = std::env::current_exe().context("locating the blood-anything binary")?;
    let mcp_path = project.join(".mcp.json");
    let skill_paths = [
        project
            .join(".claude")
            .join("skills")
            .join("blood-anything")
            .join("SKILL.md"),
        project
            .join(".agents")
            .join("skills")
            .join("blood-anything")
            .join("SKILL.md"),
    ];
    if remove {
        for path in &skill_paths {
            if path.is_file() {
                fs::remove_file(path)?;
                println!("removed {}", path.display());
            }
            if let Some(dir) = path.parent()
                && dir.is_dir()
                && fs::read_dir(dir)?.next().is_none()
            {
                let _ = fs::remove_dir(dir);
            }
        }
        if mcp_path.is_file() {
            let mut config: Value = serde_json::from_str(&fs::read_to_string(&mcp_path)?)?;
            if let Some(servers) = config.get_mut("mcpServers").and_then(|v| v.as_object_mut()) {
                servers.remove("blood-anything");
                if servers.is_empty() {
                    fs::remove_file(&mcp_path)?;
                    println!("removed {}", mcp_path.display());
                } else {
                    fs::write(&mcp_path, serde_json::to_vec_pretty(&config)?)?;
                    println!("removed blood-anything from {}", mcp_path.display());
                }
            }
        }
        return Ok(());
    }

    // Merge into an existing .mcp.json when there is one.
    let mut config: Value = if mcp_path.is_file() {
        serde_json::from_str(&fs::read_to_string(&mcp_path)?).unwrap_or_else(|_| json!({}))
    } else {
        json!({})
    };
    if !config.is_object() {
        config = json!({});
    }
    if config
        .get("mcpServers")
        .and_then(|v| v.as_object())
        .is_none()
    {
        config["mcpServers"] = json!({});
    }
    config["mcpServers"]["blood-anything"] = json!({
        "command": exe.display().to_string(),
        "args": ["--root", root.display().to_string(), "mcp"]
    });
    fs::write(&mcp_path, serde_json::to_vec_pretty(&config)?)?;
    println!("wrote {} (mcpServers.blood-anything)", mcp_path.display());

    for path in &skill_paths {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, SKILL)?;
        println!("wrote {}", path.display());
    }
    println!(
        "agents now see the `blood-anything` MCP tools and skill; `blood-anything setup --remove` undoes it"
    );
    Ok(())
}
