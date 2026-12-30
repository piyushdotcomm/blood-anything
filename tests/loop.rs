//! End-to-end loop: record → diff against stubs → port → diff → gate → break
//! the port and watch diff catch it. Runs the real binary against the real
//! Blood toolchain when one is installed under `<repo>/.blood-anything`; otherwise
//! it skips with a message (CI without Blood/WSL/Node stays green).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn run(root: &Path, project: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_blood-anything"))
        .arg("--root")
        .arg(root)
        .args(args)
        .current_dir(project)
        .output()
        .expect("running blood-anything")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn full_loop_on_the_textkit_unit() {
    let root = repo().join(".blood-anything");
    if !root.join("current.json").exists() {
        eprintln!(
            "skipping e2e: no Blood toolchain at {} (run `blood-anything update` first)",
            root.display()
        );
        return;
    }
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipping e2e: node is not on PATH");
        return;
    }

    // A directory with spaces in its name, so WSL path handling is exercised too.
    let project = std::env::temp_dir().join(format!("blood-anything e2e {}", std::process::id()));
    let _ = fs::remove_dir_all(&project);
    fs::create_dir_all(project.join("src")).unwrap();
    fs::copy(
        repo().join("examples/textkit/src/textkit.ts"),
        project.join("src/textkit.ts"),
    )
    .unwrap();

    // 1. record scaffolds blood-port/ with stubs and cases.
    let out = run(&root, &project, &["record", "src/textkit.ts"]);
    assert!(out.status.success(), "record failed:\n{}", text(&out));
    let cases = fs::read_to_string(project.join("blood-port/cases.jsonl")).unwrap();
    assert_eq!(cases.lines().filter(|l| !l.trim().is_empty()).count(), 233);
    let stub = fs::read_to_string(project.join("blood-port/src/port.blood")).unwrap();
    assert!(stub.contains("TODO(bridge)"));
    assert!(stub.contains("fails { PortFault }"));

    // 2. Stubs do not compile? They do; they simply fail cases, and gate refuses them.
    let out = run(&root, &project, &["diff"]);
    assert!(
        !out.status.success(),
        "diff should fail on stubs:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("diff failed"));
    let out = run(&root, &project, &["gate"]);
    assert!(
        !out.status.success(),
        "gate should fail on stubs:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("[FAIL] stubs"));

    // 3. Drop in the known-good port under this project's package name.
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join("blood-port/port.json")).unwrap())
            .unwrap();
    let package = manifest["package"].as_str().unwrap().to_string();
    let good = fs::read_to_string(repo().join("examples/textkit/blood-port/src/port.blood"))
        .unwrap()
        .replace("namespace textkit_port", &format!("namespace {package}"));
    assert!(good.contains(&format!("namespace {package}")));
    fs::write(project.join("blood-port/src/port.blood"), &good).unwrap();

    // 4. diff matches every case, gate passes.
    let out = run(&root, &project, &["diff"]);
    assert!(out.status.success(), "diff failed:\n{}", text(&out));
    assert!(text(&out).contains("233/233 match"), "{}", text(&out));
    let out = run(&root, &project, &["gate"]);
    assert!(out.status.success(), "gate failed:\n{}", text(&out));
    assert!(text(&out).contains("gate passes"));

    // 5. A port that is subtly wrong is refused, and the failing case is named.
    let wrong = good.replace("n * 2.0", "n * 2.5");
    fs::write(project.join("blood-port/src/port.blood"), &wrong).unwrap();
    let out = run(&root, &project, &["diff"]);
    assert!(
        !out.status.success(),
        "diff should refuse a wrong port:\n{}",
        text(&out)
    );
    assert!(
        text(&out).contains("FAIL case_0002: double(1.0)"),
        "{}",
        text(&out)
    );
    let out = run(&root, &project, &["gate"]);
    assert!(
        !out.status.success(),
        "gate should refuse a wrong port:\n{}",
        text(&out)
    );

    // 6. Restore: green again.
    fs::write(project.join("blood-port/src/port.blood"), &good).unwrap();
    let out = run(&root, &project, &["gate"]);
    assert!(
        out.status.success(),
        "restored gate failed:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("gate passes"));

    // 7. gate recorded what the port was verified against, and record pinned the compiler.
    let installed = {
        let cur: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(root.join("current.json")).unwrap()).unwrap();
        cur["version"].as_str().unwrap().to_string()
    };
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join("blood-port/port.json")).unwrap())
            .unwrap();
    assert_eq!(
        manifest["verified"]["blood_version"],
        serde_json::json!(installed),
        "{manifest}"
    );
    assert_eq!(manifest["verified"]["cases"], serde_json::json!(233));
    assert_eq!(manifest["unit_sha256"].as_str().unwrap().len(), 64);
    let pkg_path = project.join("blood-port/package.blood");
    let pkg_text = fs::read_to_string(&pkg_path).unwrap();
    assert!(
        pkg_text.contains(&format!("toolchain: \"{installed}\"")),
        "{pkg_text}"
    );

    // 8. A port pinned to an older Blood is not run; `migrate` runs Blood's own
    //    rewrite (--to installed --from pinned), bumps the pin, and replays.
    fs::write(
        &pkg_path,
        pkg_text.replace(
            &format!("toolchain: \"{installed}\""),
            "toolchain: \"0.0.27\"",
        ),
    )
    .unwrap();
    let out = run(&root, &project, &["diff"]);
    assert!(
        !out.status.success(),
        "diff should refuse a stale pin:\n{}",
        text(&out)
    );
    assert!(
        text(&out).contains("blood-anything migrate"),
        "{}",
        text(&out)
    );
    let out = run(&root, &project, &["gate"]);
    assert!(
        !out.status.success(),
        "gate should refuse a stale pin:\n{}",
        text(&out)
    );
    let out = run(&root, &project, &["migrate"]);
    assert!(out.status.success(), "migrate failed:\n{}", text(&out));
    let migrated = text(&out);
    assert!(
        migrated.contains(&format!("Blood v0.0.27 -> v{installed}")),
        "{migrated}"
    );
    assert!(migrated.contains("233/233 match"), "{migrated}");
    assert!(
        fs::read_to_string(&pkg_path)
            .unwrap()
            .contains(&format!("toolchain: \"{installed}\""))
    );
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join("blood-port/port.json")).unwrap())
            .unwrap();
    assert!(
        manifest.get("verified").is_none(),
        "migration clears verified: {manifest}"
    );
    let out = run(&root, &project, &["migrate"]);
    assert!(out.status.success());
    assert!(text(&out).contains("already pinned"), "{}", text(&out));
    let out = run(&root, &project, &["gate"]);
    assert!(
        out.status.success(),
        "gate after migrate failed:\n{}",
        text(&out)
    );

    // 9. If the original changes after recording, diff warns and gate refuses
    //    until the unit is recorded again.
    let unit_path = project.join("src/textkit.ts");
    let original = fs::read_to_string(&unit_path).unwrap();
    fs::write(
        &unit_path,
        format!("{original}\n// edited after recording\n"),
    )
    .unwrap();
    let out = run(&root, &project, &["diff"]);
    assert!(
        out.status.success(),
        "diff still replays old cases:\n{}",
        text(&out)
    );
    assert!(
        text(&out).contains("changed since the last record"),
        "{}",
        text(&out)
    );
    let out = run(&root, &project, &["gate"]);
    assert!(
        !out.status.success(),
        "gate should refuse drifted source:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("[FAIL] source"), "{}", text(&out));
    // Re-record refreshes hash and cases, keeps the port, gate passes again.
    let out = run(&root, &project, &["record", "src/textkit.ts"]);
    assert!(out.status.success(), "re-record failed:\n{}", text(&out));
    let out = run(&root, &project, &["gate"]);
    assert!(
        out.status.success(),
        "gate after re-record failed:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("233/233 match"), "{}", text(&out));

    let _ = fs::remove_dir_all(&project);
}

#[test]
fn full_loop_on_the_rust_unit() {
    let root = repo().join(".blood-anything");
    if !root.join("current.json").exists() {
        eprintln!(
            "skipping rust e2e: no Blood toolchain at {} (run `blood-anything update` first)",
            root.display()
        );
        return;
    }
    if Command::new("rustc").arg("--version").output().is_err() {
        eprintln!("skipping rust e2e: rustc is not on PATH");
        return;
    }
    let project =
        std::env::temp_dir().join(format!("blood-anything rs e2e {}", std::process::id()));
    let _ = fs::remove_dir_all(&project);
    fs::create_dir_all(project.join("src")).unwrap();
    fs::copy(
        repo().join("examples/rustkit/src/textkit.rs"),
        project.join("src/textkit.rs"),
    )
    .unwrap();

    // 1. Rust recording compiles a generated recorder with rustc (panics become throws).
    let out = run(&root, &project, &["record", "src/textkit.rs"]);
    assert!(out.status.success(), "rust record failed:\n{}", text(&out));
    let cases = fs::read_to_string(project.join("blood-port/cases.jsonl")).unwrap();
    assert_eq!(cases.lines().filter(|l| !l.trim().is_empty()).count(), 159);
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join("blood-port/port.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["language"], "rust");
    let package = manifest["package"].as_str().unwrap().to_string();
    assert!(
        package.starts_with("blood_anything_rs_e2e_") && package.ends_with("_port"),
        "{package}"
    );

    // 2. Stubs are refused by gate.
    let out = run(&root, &project, &["gate"]);
    assert!(
        !out.status.success(),
        "rust gate should refuse stubs:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("[FAIL] stubs"), "{}", text(&out));

    // 3. The known-good port passes diff, gate and held-out (fixed seed for a deterministic run).
    let good = fs::read_to_string(repo().join("examples/rustkit/blood-port/src/port.blood"))
        .unwrap()
        .replace("namespace rustkit_port", &format!("namespace {package}"));
    fs::write(project.join("blood-port/src/port.blood"), &good).unwrap();
    let out = run(&root, &project, &["gate", "--held-out-seed", "7"]);
    assert!(out.status.success(), "rust gate failed:\n{}", text(&out));
    let gate_text = text(&out);
    assert!(gate_text.contains("gate passes"), "{gate_text}");
    assert!(gate_text.contains("159/159 match"), "{gate_text}");
    assert!(gate_text.contains("[ok] held-out"), "{gate_text}");

    // 4. A wrong port (clamp swaps its bounds) is refused.
    let wrong = good.replace(
        "if n < lo { lo } else if n > hi { hi } else { n }",
        "if n < lo { hi } else if n > hi { lo } else { n }",
    );
    assert_ne!(wrong, good);
    fs::write(project.join("blood-port/src/port.blood"), &wrong).unwrap();
    let out = run(&root, &project, &["diff"]);
    assert!(
        !out.status.success(),
        "rust diff should refuse a wrong port:\n{}",
        text(&out)
    );

    let _ = fs::remove_dir_all(&project);
}

fn tool_runs(cmd: &str, arg: &str) -> bool {
    Command::new(cmd)
        .arg(arg)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[test]
fn real_world_vercel_ms_unit_records_with_inputs_and_gates() {
    let root = repo().join(".blood-anything");
    if !root.join("current.json").exists() {
        eprintln!("skipping ms e2e: no Blood toolchain");
        return;
    }
    let project =
        std::env::temp_dir().join(format!("blood-anything ms e2e {}", std::process::id()));
    let _ = fs::remove_dir_all(&project);
    fs::create_dir_all(project.join("src")).unwrap();
    fs::copy(
        repo().join("examples/ms/src/index.ts"),
        project.join("src/index.ts"),
    )
    .unwrap();
    fs::copy(
        repo().join("examples/ms/inputs.json"),
        project.join("inputs.json"),
    )
    .unwrap();

    // 1. Only parse and format are bridged; overloads and template-literal types stay in TS.
    let out = run(
        &root,
        &project,
        &["record", "src/index.ts", "--inputs", "inputs.json"],
    );
    assert!(out.status.success(), "ms record failed:\n{}", text(&out));
    let cases = fs::read_to_string(project.join("blood-port/cases.jsonl")).unwrap();
    assert_eq!(cases.lines().filter(|l| !l.trim().is_empty()).count(), 88);
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join("blood-port/port.json")).unwrap())
            .unwrap();
    let names: Vec<&str> = manifest["functions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["parse", "format"]);
    let package = manifest["package"].as_str().unwrap().to_string();
    assert!(package.starts_with("blood_anything_ms_e2e_"), "{package}");

    // 2. The port (with derived unit constants) passes gate and held-out.
    let good = fs::read_to_string(repo().join("examples/ms/blood-port/src/port.blood"))
        .unwrap()
        .replace("namespace ms_port", &format!("namespace {package}"));
    fs::write(project.join("blood-port/src/port.blood"), &good).unwrap();
    let out = run(&root, &project, &["gate", "--held-out-seed", "7"]);
    assert!(out.status.success(), "ms gate failed:\n{}", text(&out));
    let gate_text = text(&out);
    assert!(gate_text.contains("gate passes"), "{gate_text}");
    assert!(gate_text.contains("88/88 match"), "{gate_text}");
    assert!(gate_text.contains("[ok] held-out"), "{gate_text}");
    assert!(gate_text.contains("[ok] literals"), "{gate_text}");
    let _ = fs::remove_dir_all(&project);
}

#[test]
fn from_tests_captures_python_test_calls_and_gates() {
    let root = repo().join(".blood-anything");
    if !root.join("current.json").exists() {
        eprintln!("skipping from-tests e2e: no Blood toolchain");
        return;
    }
    if cfg!(windows)
        && !Command::new("wsl")
            .args(["-d", "Ubuntu", "--", "python3", "--version"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    {
        eprintln!("skipping from-tests e2e: no python3 in WSL");
        return;
    }
    let project = std::env::temp_dir().join(format!(
        "blood-anything fromtests e2e {}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&project);
    fs::create_dir_all(project.join("src")).unwrap();
    fs::create_dir_all(project.join("tests")).unwrap();
    fs::copy(
        repo().join("examples/pytextkit/src/textkit.py"),
        project.join("src/textkit.py"),
    )
    .unwrap();
    let tests = r#"import os, sys, unittest
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "src"))
import textkit

class TextKitTests(unittest.TestCase):
    def test_double(self):
        self.assertEqual(textkit.double(21.0), 42.0)

    def test_slugify(self):
        self.assertEqual(textkit.slugify("Hello From Tests"), "hello-from-tests")

    def test_parse(self):
        with self.assertRaises(ValueError):
            textkit.parse_positive("nope")
        self.assertEqual(textkit.parse_positive("7.5"), 7.5)

if __name__ == "__main__":
    unittest.main()
"#;
    fs::write(project.join("tests/test_textkit.py"), tests).unwrap();

    let out = run(
        &root,
        &project,
        &[
            "record",
            "src/textkit.py",
            "--from-tests",
            "--",
            "python3",
            "-m",
            "unittest",
            "discover",
            "-s",
            "tests",
        ],
    );
    assert!(
        out.status.success(),
        "from-tests record failed:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("captured 4 call(s)"), "{}", text(&out));
    let cases = fs::read_to_string(project.join("blood-port/cases.jsonl")).unwrap();
    assert_eq!(cases.lines().filter(|l| !l.trim().is_empty()).count(), 163);

    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join("blood-port/port.json")).unwrap())
            .unwrap();
    let package = manifest["package"].as_str().unwrap().to_string();
    let good = fs::read_to_string(repo().join("examples/pytextkit/blood-port/src/port.blood"))
        .unwrap()
        .replace("namespace pytextkit_port", &format!("namespace {package}"));
    fs::write(project.join("blood-port/src/port.blood"), &good).unwrap();
    let out = run(&root, &project, &["gate", "--held-out-seed", "7"]);
    assert!(
        out.status.success(),
        "from-tests gate failed:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("gate passes"), "{}", text(&out));
    assert!(text(&out).contains("163/163 match"), "{}", text(&out));
    let _ = fs::remove_dir_all(&project);
}

#[test]
fn full_loop_on_go_ruby_php_csharp_kotlin_powershell_and_swift_units() {
    let root = repo().join(".blood-anything");
    if !root.join("current.json").exists() {
        eprintln!(
            "skipping go/ruby/php/csharp/kotlin/powershell/swift e2e: no Blood toolchain (run `blood-anything update` first)"
        );
        return;
    }
    let wsl_cmd = |script: &str| {
        if cfg!(windows) {
            Command::new("wsl")
                .args(["-d", "Ubuntu", "--", "bash", "-lc", script])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        } else {
            Command::new("bash")
                .args(["-lc", script])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        }
    };
    let wsl_has = |tool: &str| wsl_cmd(&format!("command -v {tool} >/dev/null"));
    let csharp_has_sdk = || {
        let on_path = Command::new("dotnet")
            .arg("--list-sdks")
            .output()
            .map(|o| o.status.success() && !o.stdout.is_empty())
            .unwrap_or(false);
        let local = std::env::var_os("LOCALAPPDATA")
            .map(|l| {
                std::path::PathBuf::from(l)
                    .join("dotnet-sdk")
                    .join("dotnet.exe")
                    .is_file()
            })
            .unwrap_or(false);
        on_path || local
    };
    let units = [
        ("gokit", "src/textkit.go", "go", 130usize, "gokit_port"),
        ("rubykit", "src/textkit.rb", "ruby", 153, "rubykit_port"),
        ("phpkit", "src/textkit.php", "php", 147, "phpkit_port"),
        (
            "csharpkit",
            "src/TextKit.cs",
            "csharp",
            153,
            "csharpkit_port",
        ),
        (
            "kotlinkit",
            "src/TextKit.kt",
            "kotlin",
            153,
            "kotlinkit_port",
        ),
        (
            "pwshkit",
            "src/TextKit.ps1",
            "powershell",
            153,
            "pwshkit_port",
        ),
        (
            "swiftkit",
            "src/TextKit.swift",
            "swift",
            153,
            "swiftkit_port",
        ),
    ];
    let mut ran = 0usize;
    for (example, unit, language, count, namespace) in units {
        let available = match language {
            "csharp" => csharp_has_sdk(),
            "kotlin" => wsl_has("kotlinc"),
            "powershell" => wsl_has("pwsh"),
            "swift" => wsl_has("swiftc"),
            other => wsl_has(other),
        };
        if !available {
            eprintln!("skipping {language} e2e: its runtime is not available here");
            continue;
        }
        ran += 1;
        let project = std::env::temp_dir().join(format!(
            "blood-anything {language} e2e {}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&project);
        fs::create_dir_all(project.join("src")).unwrap();
        fs::copy(
            repo().join("examples").join(example).join(unit),
            project.join(unit),
        )
        .unwrap();

        let out = run(&root, &project, &["record", unit]);
        assert!(
            out.status.success(),
            "{language} record failed:\n{}",
            text(&out)
        );
        let cases = fs::read_to_string(project.join("blood-port/cases.jsonl")).unwrap();
        assert_eq!(
            cases.lines().filter(|l| !l.trim().is_empty()).count(),
            count,
            "{language} case count"
        );
        let manifest: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(project.join("blood-port/port.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manifest["language"], language);
        let package = manifest["package"].as_str().unwrap().to_string();

        let good = fs::read_to_string(
            repo()
                .join("examples")
                .join(example)
                .join("blood-port/src/port.blood"),
        )
        .unwrap()
        .replace(
            &format!("namespace {namespace}"),
            &format!("namespace {package}"),
        );
        fs::write(project.join("blood-port/src/port.blood"), &good).unwrap();
        let out = run(&root, &project, &["gate", "--held-out-seed", "7"]);
        assert!(
            out.status.success(),
            "{language} gate failed:\n{}",
            text(&out)
        );
        let gate_text = text(&out);
        assert!(gate_text.contains("gate passes"), "{gate_text}");
        assert!(
            gate_text.contains(&format!("{count}/{count} match")),
            "{gate_text}"
        );
        assert!(gate_text.contains("[ok] held-out"), "{gate_text}");

        let _ = fs::remove_dir_all(&project);
    }
    if ran == 0 {
        eprintln!("skipped go/ruby/php/csharp e2e: no runtimes available");
    }
}

#[test]
fn full_loop_on_the_java_unit() {
    let root = repo().join(".blood-anything");
    if !root.join("current.json").exists() {
        eprintln!("skipping java e2e: no Blood toolchain (run `blood-anything update` first)");
        return;
    }
    if !tool_runs("javac", "-version") {
        eprintln!("skipping java e2e: javac is not on PATH");
        return;
    }
    let project =
        std::env::temp_dir().join(format!("blood-anything java e2e {}", std::process::id()));
    let _ = fs::remove_dir_all(&project);
    fs::create_dir_all(project.join("src")).unwrap();
    fs::copy(
        repo().join("examples/javakit/src/TextKit.java"),
        project.join("src/TextKit.java"),
    )
    .unwrap();

    let out = run(&root, &project, &["record", "src/TextKit.java"]);
    assert!(out.status.success(), "java record failed:\n{}", text(&out));
    let cases = fs::read_to_string(project.join("blood-port/cases.jsonl")).unwrap();
    assert_eq!(cases.lines().filter(|l| !l.trim().is_empty()).count(), 153);
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join("blood-port/port.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["language"], "java");
    let package = manifest["package"].as_str().unwrap().to_string();
    assert!(
        package.starts_with("blood_anything_java_e2e_") && package.ends_with("_port"),
        "{package}"
    );

    let out = run(&root, &project, &["gate"]);
    assert!(
        !out.status.success(),
        "java gate should refuse stubs:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("[FAIL] stubs"), "{}", text(&out));

    let good = fs::read_to_string(repo().join("examples/javakit/blood-port/src/port.blood"))
        .unwrap()
        .replace("namespace javakit_port", &format!("namespace {package}"));
    fs::write(project.join("blood-port/src/port.blood"), &good).unwrap();
    let out = run(&root, &project, &["gate", "--held-out-seed", "7"]);
    assert!(out.status.success(), "java gate failed:\n{}", text(&out));
    let gate_text = text(&out);
    assert!(gate_text.contains("gate passes"), "{gate_text}");
    assert!(gate_text.contains("153/153 match"), "{gate_text}");
    assert!(gate_text.contains("[ok] held-out"), "{gate_text}");

    let wrong = good.replace("    n * 2.0", "    n * 2.5");
    assert_ne!(wrong, good);
    fs::write(project.join("blood-port/src/port.blood"), &wrong).unwrap();
    let out = run(&root, &project, &["diff"]);
    assert!(
        !out.status.success(),
        "java diff should refuse a wrong port:\n{}",
        text(&out)
    );

    let _ = fs::remove_dir_all(&project);
}

#[test]
fn full_loop_on_the_c_unit() {
    let root = repo().join(".blood-anything");
    if !root.join("current.json").exists() {
        eprintln!("skipping c e2e: no Blood toolchain (run `blood-anything update` first)");
        return;
    }
    if !["gcc", "clang", "cc"]
        .iter()
        .any(|c| tool_runs(c, "--version"))
    {
        eprintln!("skipping c e2e: no C compiler on PATH");
        return;
    }
    let project = std::env::temp_dir().join(format!("blood-anything c e2e {}", std::process::id()));
    let _ = fs::remove_dir_all(&project);
    fs::create_dir_all(project.join("src")).unwrap();
    fs::copy(
        repo().join("examples/ckit/src/textkit.c"),
        project.join("src/textkit.c"),
    )
    .unwrap();

    let out = run(&root, &project, &["record", "src/textkit.c"]);
    assert!(out.status.success(), "c record failed:\n{}", text(&out));
    let cases = fs::read_to_string(project.join("blood-port/cases.jsonl")).unwrap();
    assert_eq!(cases.lines().filter(|l| !l.trim().is_empty()).count(), 124);
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join("blood-port/port.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["language"], "c");
    let package = manifest["package"].as_str().unwrap().to_string();
    assert!(
        package.starts_with("blood_anything_c_e2e_") && package.ends_with("_port"),
        "{package}"
    );

    let out = run(&root, &project, &["gate"]);
    assert!(
        !out.status.success(),
        "c gate should refuse stubs:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("[FAIL] stubs"), "{}", text(&out));

    let good = fs::read_to_string(repo().join("examples/ckit/blood-port/src/port.blood"))
        .unwrap()
        .replace("namespace ckit_port", &format!("namespace {package}"));
    fs::write(project.join("blood-port/src/port.blood"), &good).unwrap();
    let out = run(&root, &project, &["gate", "--held-out-seed", "7"]);
    assert!(out.status.success(), "c gate failed:\n{}", text(&out));
    let gate_text = text(&out);
    assert!(gate_text.contains("gate passes"), "{gate_text}");
    assert!(gate_text.contains("124/124 match"), "{gate_text}");
    assert!(gate_text.contains("[ok] held-out"), "{gate_text}");

    let wrong = good.replace("text.len().to_i64()", "text.len().to_i64() + 1i64");
    assert_ne!(wrong, good);
    fs::write(project.join("blood-port/src/port.blood"), &wrong).unwrap();
    let out = run(&root, &project, &["diff"]);
    assert!(
        !out.status.success(),
        "c diff should refuse a wrong port:\n{}",
        text(&out)
    );

    let _ = fs::remove_dir_all(&project);
}

#[test]
fn full_loop_on_the_python_unit() {
    let root = repo().join(".blood-anything");
    if !root.join("current.json").exists() {
        eprintln!(
            "skipping python e2e: no Blood toolchain at {} (run `blood-anything update` first)",
            root.display()
        );
        return;
    }
    let project =
        std::env::temp_dir().join(format!("blood-anything py e2e {}", std::process::id()));
    let _ = fs::remove_dir_all(&project);
    fs::create_dir_all(project.join("src")).unwrap();
    fs::copy(
        repo().join("examples/pytextkit/src/textkit.py"),
        project.join("src/textkit.py"),
    )
    .unwrap();

    // 1. Python recording goes through python3 (inside WSL on Windows).
    let out = run(&root, &project, &["record", "src/textkit.py"]);
    if !out.status.success() && cfg!(not(windows)) {
        eprintln!("skipping python e2e: python3 unavailable:\n{}", text(&out));
        let _ = fs::remove_dir_all(&project);
        return;
    }
    assert!(
        out.status.success(),
        "python record failed:\n{}",
        text(&out)
    );
    let cases = fs::read_to_string(project.join("blood-port/cases.jsonl")).unwrap();
    assert_eq!(cases.lines().filter(|l| !l.trim().is_empty()).count(), 159);
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join("blood-port/port.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["language"], "python");
    let package = manifest["package"].as_str().unwrap();
    assert!(
        package.starts_with("blood_anything_py_e2e_") && package.ends_with("_port"),
        "{package}"
    );
    let package = package.to_string();

    // 2. Stubs pass check but fail cases and gate.
    let out = run(&root, &project, &["gate"]);
    assert!(
        !out.status.success(),
        "python gate should refuse stubs:\n{}",
        text(&out)
    );
    assert!(text(&out).contains("[FAIL] stubs"), "{}", text(&out));

    // 3. The known-good port (renamespaced) passes diff and gate.
    let good = fs::read_to_string(repo().join("examples/pytextkit/blood-port/src/port.blood"))
        .unwrap()
        .replace("namespace pytextkit_port", &format!("namespace {package}"));
    fs::write(project.join("blood-port/src/port.blood"), &good).unwrap();
    let out = run(&root, &project, &["diff"]);
    assert!(out.status.success(), "python diff failed:\n{}", text(&out));
    assert!(text(&out).contains("159/159 match"), "{}", text(&out));
    let out = run(&root, &project, &["gate"]);
    assert!(out.status.success(), "python gate failed:\n{}", text(&out));
    assert!(text(&out).contains("gate passes"), "{}", text(&out));

    // 4. A wrong port is refused (integer arithmetic differs by one).
    let wrong = good.replace("kept.len().to_i64()", "kept.len().to_i64() + 1i64");
    assert_ne!(wrong, good);
    fs::write(project.join("blood-port/src/port.blood"), &wrong).unwrap();
    let out = run(&root, &project, &["diff"]);
    assert!(
        !out.status.success(),
        "python diff should refuse a wrong port:\n{}",
        text(&out)
    );

    let _ = fs::remove_dir_all(&project);
}

#[test]
fn whole_app_front_door_wire_and_lift() {
    let root = repo().join(".blood-anything");
    if !root.join("current.json").exists() {
        eprintln!("skipping app e2e: no Blood toolchain (run `blood-anything update` first)");
        return;
    }
    let has_node = Command::new("node")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !has_node {
        eprintln!("skipping app e2e: node is not on PATH");
        return;
    }
    // The folder is named `apptext` like the example so record derives the same
    // package name (`apptext_port`), unit module and glue fixture namespace.
    let project = std::env::temp_dir()
        .join(format!("blood-anything app e2e {}", std::process::id()))
        .join("apptext");
    let _ = fs::remove_dir_all(project.parent().unwrap());
    fs::create_dir_all(project.join("src")).unwrap();
    let example = repo().join("examples/apptext");
    for rel in [
        "cli.mjs",
        "README.md",
        "inputs.jsonl",
        "glue.blood",
        "src/textlib.js",
    ] {
        fs::copy(example.join(rel), project.join(rel)).unwrap();
    }
    let port_text = fs::read_to_string(example.join("blood-port/src/port.blood")).unwrap();

    // 1. The unit: record, restore the real port over the stub (namespace
    //    renamed to the package record chose for this temp folder), gate.
    let out = run(&root, &project, &["record", "src/textlib.js"]);
    assert!(out.status.success(), "unit record failed:\n{}", text(&out));
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(project.join("blood-port/port.json")).unwrap())
            .unwrap();
    let package = manifest["package"].as_str().unwrap();
    let port_text = port_text.replace("namespace apptext_port", &format!("namespace {package}"));
    fs::write(project.join("blood-port/src/port.blood"), &port_text).unwrap();
    let out = run(&root, &project, &["gate", "--held-out-seed", "23"]);
    assert!(
        out.status.success() && text(&out).contains("gate passes"),
        "unit gate failed:\n{}",
        text(&out)
    );

    // 2. Record the app from documented examples and --inputs; the original passes.
    let out = run(
        &root,
        &project,
        &[
            "app",
            "record",
            ".",
            "--inputs",
            "inputs.jsonl",
            "--",
            "node",
            "cli.mjs",
        ],
    );
    let t = text(&out);
    assert!(
        out.status.success() && t.contains("recorded 9 app case(s)") && t.contains("4 from docs"),
        "{t}"
    );
    let out = run(
        &root,
        &project,
        &["app", "replay", ".", "--build", "node cli.mjs"],
    );
    assert!(
        out.status.success() && text(&out).contains("9/9 case(s) passed"),
        "{}",
        text(&out)
    );

    // 3. Front door: every command falls back; still 100% pass.
    let out = run(&root, &project, &["app", "front-door", "."]);
    let t = text(&out);
    assert!(
        out.status.success()
            && t.contains("9/9 case(s) passed")
            && t.contains("fallback rate: 9/9"),
        "{t}"
    );

    // 4. Wire commands and the app's own name; the glue stub keeps falling back.
    let out = run(
        &root,
        &project,
        &["app", "wire", ".", "--command", "slugify"],
    );
    let t = text(&out);
    assert!(
        out.status.success()
            && t.contains("wired unit `apptext`")
            && t.contains("fallback rate: 9/9"),
        "{t}"
    );
    for command in ["count", "apptext"] {
        let out = run(
            &root,
            &project,
            &["app", "wire", ".", "--command", command, "--skip-gate"],
        );
        assert!(
            out.status.success(),
            "wire {command} failed:\n{}",
            text(&out)
        );
    }

    // 5. Lift refuses while the glue is a stub.
    let out = run(&root, &project, &["app", "lift", "."]);
    let t = text(&out);
    assert!(
        !out.status.success() && t.contains("still a stub") && t.contains("lift refused"),
        "{t}"
    );

    // 6. Implement the glue: replay passes at 0% fallback.
    fs::copy(
        example.join("glue.blood"),
        project.join("blood-app/src/units/apptext.blood"),
    )
    .unwrap();
    let out = run(&root, &project, &["app", "replay", "."]);
    let t = text(&out);
    assert!(
        out.status.success() && t.contains("9/9 case(s) passed") && !t.contains("fallback rate"),
        "{t}"
    );

    // 7. Break the glue: replay fails and --redact hides values and arguments.
    let glue_path = project.join("blood-app/src/units/apptext.blood");
    let glue = fs::read_to_string(&glue_path).unwrap();
    let broken = glue.replace(
        "apptext_port.countWords(text).to_i64()",
        "apptext_port.countWords(text).to_i64() + 1i64",
    );
    assert_ne!(broken, glue);
    fs::write(&glue_path, &broken).unwrap();
    let out = run(&root, &project, &["app", "replay", ".", "--redact"]);
    let t = text(&out);
    assert!(!out.status.success() && t.contains("FAIL case 08"), "{t}");
    let report = fs::read_to_string(project.join("app-cases/replay-report.md")).unwrap();
    assert!(
        report.contains("## Distinct differences")
            && report.contains("## case 08")
            && !report.contains("one two three"),
        "{report}"
    );
    let full = run(&root, &project, &["app", "replay", "."]);
    let full_text = text(&full);
    assert!(
        !full.status.success() && full_text.contains("expected `3`, got `4`"),
        "{full_text}"
    );
    fs::write(&glue_path, &glue).unwrap();

    // 8. Lift passes on a copy with the original hidden, then commits the pure app.
    let out = run(&root, &project, &["app", "lift", "."]);
    let t = text(&out);
    assert!(
        out.status.success() && t.contains("lift passes: apptext is a pure Blood app"),
        "{t}"
    );
    assert!(!project.join("blood-app/src/original.blood").exists());
    assert!(
        project.join("cli.mjs").exists(),
        "the hidden original must be put back"
    );
    let main_blood = fs::read_to_string(project.join("blood-app/src/main.blood")).unwrap();
    assert!(
        !main_blood.contains("original_runner") && !main_blood.contains("unit_disabled"),
        "{main_blood}"
    );
    assert!(project.join("blood-app/lift.json").exists());

    // 9. The pure app replays at 0% fallback and drift reports no drift.
    let out = run(&root, &project, &["app", "replay", "."]);
    assert!(
        out.status.success() && text(&out).contains("9/9 case(s) passed"),
        "{}",
        text(&out)
    );
    let out = run(&root, &project, &["app", "drift", "."]);
    let t = text(&out);
    assert!(
        out.status.success() && t.contains("0 port regression(s), 0 original changed"),
        "{t}"
    );
    let _ = fs::remove_dir_all(project.parent().unwrap());
}
