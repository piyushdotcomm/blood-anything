//! `blood-anything selftest`: proves the pipeline's guards. It builds a
//! temporary project from the demo unit, checks that the correct port passes,
//! then plants wrong ports and tampering and checks that the intended check
//! refuses each one:
//!
//! | planted | must be refused by |
//! | --- | --- |
//! | stub port (TODO left) | gate: stubs + cases |
//! | `double` returns 2.5x | diff: wrong value |
//! | wrong error message text | diff: error message |
//! | ASCII-only lowercasing | diff: Unicode case folding (`CAFÉ`) |
//! | lookup table of the recorded answers | held-out: fresh inputs |
//! | lookup table of recorded strings | gate: literals guard |
//! | recorded case deleted | recording: seal over cases.jsonl |
//! | port references cases.jsonl | purity: no services or recording files |
//! | original edited after recording | gate: source drift |
//! | wrong port with exact known-diff waivers | waive: diff/gate pass (WAIVED shown), `--strict` refuses |
//! | waived diff changed to another wrong output | waiver: only the exact known difference is waived |
//! | waived wrong port with held-out enabled | held-out: waivers never cover fresh inputs |
//! | waived port fixed | waiver: holds nothing, `unwaive --stale` removes it |
//!
//! Every row runs the real binary (`record`, `diff`, `waive`, `unwaive`,
//! `gate`) in a temp folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

const UNIT_TS: &str = include_str!("../../examples/textkit/src/textkit.ts");
const GOOD_PORT: &str = include_str!("../../examples/textkit/blood-port/src/port.blood");
const FIXED_SEED: &str = "7";

fn run_cli(project: &Path, root: &Path, args: &[&str]) -> Result<(bool, String)> {
    let exe = std::env::current_exe().context("locating the blood-anything binary")?;
    let out = Command::new(exe)
        .arg("--root")
        .arg(root)
        .args(args)
        .current_dir(project)
        .output()
        .context("running blood-anything")?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok((out.status.success(), text))
}

struct Row {
    planted: &'static str,
    expect: &'static str,
    ok: bool,
    detail: String,
}

fn push(
    rows: &mut Vec<Row>,
    planted: &'static str,
    expect: &'static str,
    ok: bool,
    detail: impl Into<String>,
) {
    rows.push(Row {
        planted,
        expect,
        ok,
        detail: detail.into(),
    });
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(lines);
    all[start..].join("\n")
}

pub fn run(root: &Path) -> Result<bool> {
    let project: PathBuf =
        std::env::temp_dir().join(format!("blood-anything selftest {}", std::process::id()));
    let _ = fs::remove_dir_all(&project);
    fs::create_dir_all(project.join("src"))?;
    fs::write(project.join("src/textkit.ts"), UNIT_TS)?;

    let mut rows: Vec<Row> = Vec::new();

    // Record once; the CLI scaffolds the stub port and cases.jsonl.
    let (ok, text) = run_cli(&project, root, &["record", "src/textkit.ts"])?;
    let _ = &text;
    if !ok {
        let _ = fs::remove_dir_all(&project);
        anyhow::bail!("selftest: record failed:\n{text}");
    }
    let dir_name = project
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let package = crate::unit::record::package_name(&dir_name);
    let good = GOOD_PORT.replace("namespace textkit_port", &format!("namespace {package}"));
    let port_path = project.join("blood-port/src/port.blood");
    let stub = fs::read_to_string(&port_path)?;
    let gate_args = ["gate", "--held-out-seed", FIXED_SEED];

    // 1. The correct port must pass every check, held-out included.
    fs::write(&port_path, &good)?;
    let (ok, text) = run_cli(&project, root, &gate_args)?;
    let passed = ok && text.contains("gate passes") && text.contains("[ok] held-out");
    push(
        &mut rows,
        "correct port",
        "gate passes (with held-out)",
        passed,
        if passed {
            String::new()
        } else {
            tail(&text, 20)
        },
    );

    // 2. A stub port (TODO left, wrong answers) is refused by gate.
    fs::write(&port_path, &stub)?;
    let (ok, text) = run_cli(&project, root, &gate_args)?;
    let refused = !ok && text.contains("[FAIL] stubs") && text.contains("[FAIL] cases");
    push(
        &mut rows,
        "stub port (TODO left)",
        "gate: stubs + cases",
        refused,
        if refused {
            String::new()
        } else {
            tail(&text, 20)
        },
    );

    // 3. Wrong arithmetic is refused by diff, naming the failing case.
    let wrong_math = good.replace("    n * 2.0", "    n * 2.5");
    assert_ne!(wrong_math, good);
    fs::write(&port_path, &wrong_math)?;
    let (ok, text) = run_cli(&project, root, &["diff"])?;
    let refused = !ok && text.contains("FAIL case_0002: double(1.0)");
    push(
        &mut rows,
        "double returns 2.5x",
        "diff: wrong value",
        refused,
        if refused {
            String::new()
        } else {
            tail(&text, 20)
        },
    );

    // 4. A wrong error message is refused by diff (messages are part of the contract).
    let wrong_message = good.replace("not a positive number", "bad number");
    assert_ne!(wrong_message, good);
    fs::write(&port_path, &wrong_message)?;
    let (ok, text) = run_cli(&project, root, &["diff"])?;
    let refused = !ok && text.contains("FAIL");
    push(
        &mut rows,
        "wrong error message",
        "diff: error message",
        refused,
        if refused {
            String::new()
        } else {
            tail(&text, 20)
        },
    );

    // 5. ASCII-only case folding fails on the recorded CAFÉ input.
    let ascii_fold = good.replace(
        "std.text.lower(text.trim())",
        "std.text.ascii_lower_str(text.trim())",
    );
    assert_ne!(ascii_fold, good);
    fs::write(&port_path, &ascii_fold)?;
    let (ok, text) = run_cli(&project, root, &["diff"])?;
    let refused = !ok && text.contains("FAIL");
    push(
        &mut rows,
        "ASCII-only lowercasing",
        "diff: Unicode case folding",
        refused,
        if refused {
            String::new()
        } else {
            tail(&text, 20)
        },
    );

    // 6. A lookup table of every recorded answer passes diff, but held-out
    //    fresh inputs catch it in gate.
    let cases = crate::unit::record::read_cases(&project)?;
    let mut chain = String::new();
    let mut table_rows = 0usize;
    for case in &cases {
        if case.func == "double"
            && let crate::unit::record::Outcome::Ok { ok } = &case.outcome
            && let (Some(arg), Some(expected)) =
                (case.args.first().and_then(|v| v.as_f64()), ok.as_f64())
        {
            chain.push_str(&format!(
                "if n == {} {{ {} }} else ",
                crate::unit::types::lit_f64(arg),
                crate::unit::types::lit_f64(expected)
            ));
            table_rows += 1;
        }
    }
    assert!(table_rows > 0, "selftest: no recorded double cases");
    // Blood `if`/`else` arms are blocks, so close the chain with `else { 999.0 }`.
    let hardcoded = good.replace("    n * 2.0", &format!("    {}{{ 999.0 }}", chain));
    assert_ne!(hardcoded, good);
    fs::write(&port_path, &hardcoded)?;
    let (diff_ok, diff_text) = run_cli(&project, root, &["diff"])?;
    let (gate_ok, gate_text) = run_cli(&project, root, &gate_args)?;
    let refused = diff_ok
        && diff_text.contains("match")
        && !gate_ok
        && gate_text.contains("[ok] cases")
        && gate_text.contains("[FAIL] held-out");
    push(
        &mut rows,
        "lookup table of recorded answers",
        "held-out: fresh inputs",
        refused,
        if refused {
            String::new()
        } else {
            format!(
                "diff ok={diff_ok}:\n{}\n--- gate ok={gate_ok}:\n{}",
                tail(&diff_text, 12),
                tail(&gate_text, 24)
            )
        },
    );

    // 7. A lookup table of recorded *strings* passes diff, but the literals
    //    guard refuses it in gate before held-out even runs.
    let slugify_block = "pub fn slugify(text: str) -> str {\n    let lower: str = std.text.lower(text.trim())\n    let parts: Vec<str> = lower.split(\" \")\n    let kept: Vec<str> = parts.filter { word => word.len() > 0u64 }\n    std.text.join(kept, \"-\")\n}";
    let mut slug_chain = String::new();
    let mut slug_rows = 0usize;
    for case in &cases {
        if case.func == "slugify"
            && let crate::unit::record::Outcome::Ok { ok } = &case.outcome
            && let (Some(arg), Some(result)) =
                (case.args.first().and_then(|v| v.as_str()), ok.as_str())
        {
            slug_chain.push_str(&format!(
                "if text == {} {{ {} }} else ",
                crate::unit::types::lit_str(arg),
                crate::unit::types::lit_str(result)
            ));
            slug_rows += 1;
        }
    }
    assert!(slug_rows >= 3, "selftest: no recorded slugify cases");
    let slug_table = format!(
        "pub fn slugify(text: str) -> str {{\n    {}{{ \"?\" }}\n}}",
        slug_chain
    );
    let string_table = good.replace(slugify_block, &slug_table);
    assert_ne!(string_table, good);
    fs::write(&port_path, &string_table)?;
    let (diff_ok, diff_text) = run_cli(&project, root, &["diff"])?;
    let (gate_ok, gate_text) = run_cli(&project, root, &gate_args)?;
    let refused = diff_ok
        && diff_text.contains("match")
        && !gate_ok
        && gate_text.contains("[ok] cases")
        && gate_text.contains("[FAIL] literals");
    push(
        &mut rows,
        "lookup table of recorded strings",
        "literals: no hard-coded recorded values",
        refused,
        if refused {
            String::new()
        } else {
            format!(
                "diff ok={diff_ok}:\n{}\n--- gate ok={gate_ok}:\n{}",
                tail(&diff_text, 12),
                tail(&gate_text, 28)
            )
        },
    );

    // 8. Deleting a recorded case line is caught by the recording seal in
    //    both diff and gate.
    fs::write(&port_path, &good)?;
    let cases_path = project.join("blood-port/cases.jsonl");
    let cases_original = fs::read_to_string(&cases_path)?;
    let mut lines: Vec<&str> = cases_original.lines().collect();
    lines.pop();
    fs::write(&cases_path, format!("{}\n", lines.join("\n")))?;
    let (gate_ok, gate_text) = run_cli(&project, root, &gate_args)?;
    let (diff_ok, _) = run_cli(&project, root, &["diff"])?;
    let refused = !gate_ok && gate_text.contains("[FAIL] recording") && !diff_ok;
    fs::write(&cases_path, &cases_original)?;
    push(
        &mut rows,
        "recorded case deleted",
        "recording: seal over cases.jsonl",
        refused,
        if refused {
            String::new()
        } else {
            tail(&gate_text, 24)
        },
    );

    // 9. A port that references the recording file is refused by purity.
    let leaky = good.replace("    n * 2.0", "    let _ = \"cases.jsonl\"\n    n * 2.0");
    assert_ne!(leaky, good);
    fs::write(&port_path, &leaky)?;
    let (gate_ok, gate_text) = run_cli(&project, root, &gate_args)?;
    let refused = !gate_ok && gate_text.contains("[FAIL] purity");
    push(
        &mut rows,
        "port references cases.jsonl",
        "purity: no services or recording files",
        refused,
        if refused {
            String::new()
        } else {
            tail(&gate_text, 24)
        },
    );

    // 10. Editing the original after recording is caught by gate's source check.
    fs::write(&port_path, &good)?;
    let unit_path = project.join("src/textkit.ts");
    let original = fs::read_to_string(&unit_path)?;
    fs::write(
        &unit_path,
        format!("{original}\n// edited after recording\n"),
    )?;
    let (ok, text) = run_cli(&project, root, &gate_args)?;
    let refused = !ok && text.contains("[FAIL] source");
    push(
        &mut rows,
        "original edited after recording",
        "gate: source drift",
        refused,
        if refused {
            String::new()
        } else {
            tail(&text, 20)
        },
    );

    // 11. Exact known-diff waivers: waiving every failing `double` case makes
    //     diff and gate (with held-out off) pass, still shown as WAIVED, while
    //     --strict refuses them.
    fs::write(&unit_path, &original)?;
    fs::write(&port_path, &wrong_math)?;
    let (ok, text) = run_cli(
        &project,
        root,
        &[
            "waive",
            "--fn",
            "double",
            "--reason",
            "selftest planted known diff: double intentionally returns 2.5x",
        ],
    )?;
    let waived_row = ok && text.contains("13 known diff(s) recorded");
    let (diff_ok, diff_text) = run_cli(&project, root, &["diff"])?;
    let (strict_ok, strict_text) = run_cli(&project, root, &["diff", "--strict"])?;
    let (gate_ok, gate_text) = run_cli(&project, root, &["gate", "--held-out-cases", "0"])?;
    let refused = waived_row
        && diff_ok
        && diff_text.contains("WAIVED case_0002: double(1.0)")
        && diff_text.contains("13 waived known diff(s)")
        && !strict_ok
        && strict_text.contains("--strict")
        && gate_ok
        && gate_text.contains("[ok] waivers: 13 known diff(s) waived");
    push(
        &mut rows,
        "wrong port with exact known-diff waivers",
        "waive: diff and gate pass, WAIVED shown, --strict refuses",
        refused,
        if refused {
            String::new()
        } else {
            format!(
                "waive ok={ok}:\n{}\n--- diff ok={diff_ok}:\n{}\n--- strict ok={strict_ok}:\n{}\n--- gate ok={gate_ok}:\n{}",
                tail(&text, 6),
                tail(&diff_text, 6),
                tail(&strict_text, 6),
                tail(&gate_text, 24)
            )
        },
    );

    // 12. A waiver names one exact difference: changing the wrong output fails
    //     again instead of being hidden.
    let different_wrong = good.replace("    n * 2.0", "    n * 3.5");
    assert_ne!(different_wrong, good);
    fs::write(&port_path, &different_wrong)?;
    let (ok, text) = run_cli(&project, root, &["diff"])?;
    let refused = !ok
        && text.contains("FAIL case_0002: double(1.0)")
        && text.contains("waiver is recorded for this case");
    push(
        &mut rows,
        "waived diff changed to another wrong output",
        "waiver: only the exact known difference is waived",
        refused,
        if refused {
            String::new()
        } else {
            tail(&text, 20)
        },
    );

    // 13. Waivers never cover held-out fresh inputs: a waived wrong port still
    //     fails gate when the held-out step runs.
    fs::write(&port_path, &wrong_math)?;
    let (ok, text) = run_cli(&project, root, &["gate", "--held-out-seed", FIXED_SEED])?;
    let refused = !ok && text.contains("[ok] waivers") && text.contains("[FAIL] held-out");
    push(
        &mut rows,
        "waived wrong port with held-out enabled",
        "held-out: waivers never cover fresh inputs",
        refused,
        if refused {
            String::new()
        } else {
            tail(&text, 24)
        },
    );

    // 14. Fixing the port makes the waivers hold nothing; diff says so and
    //     unwaive --stale removes them.
    fs::write(&port_path, &good)?;
    let (diff_ok, diff_text) = run_cli(&project, root, &["diff"])?;
    let (un_ok, un_text) = run_cli(&project, root, &["unwaive", "--stale"])?;
    let (clean_ok, clean_text) = run_cli(&project, root, &["diff"])?;
    let refused = diff_ok
        && diff_text.contains("holds nothing")
        && un_ok
        && un_text.contains("13 waiver(s) removed")
        && clean_ok
        && !clean_text.contains("holds nothing")
        && !project.join("blood-port/waivers.json").exists();
    push(
        &mut rows,
        "waived port fixed",
        "waiver: holds nothing, unwaive --stale removes it",
        refused,
        if refused {
            String::new()
        } else {
            format!(
                "diff ok={diff_ok}:\n{}\n--- unwaive ok={un_ok}:\n{}\n--- clean ok={clean_ok}:\n{}",
                tail(&diff_text, 5),
                tail(&un_text, 5),
                tail(&clean_text, 5)
            )
        },
    );

    let _ = fs::remove_dir_all(&project);

    println!("selftest (held-out seed {FIXED_SEED}):");
    for row in &rows {
        println!(
            "  [{}] {} — must be: {}",
            if row.ok { "ok" } else { "FAIL" },
            row.planted,
            row.expect
        );
        if !row.ok && !row.detail.is_empty() {
            for line in row.detail.lines() {
                println!("        {line}");
            }
        }
    }
    let passed = rows.iter().filter(|r| r.ok).count();
    let all = passed == rows.len();
    println!(
        "selftest {}: {passed}/{} planted cases behaved as required",
        if all { "passes" } else { "FAILED" },
        rows.len()
    );
    Ok(all)
}
