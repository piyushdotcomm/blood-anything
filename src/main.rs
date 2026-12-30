mod analyze;
mod app;
mod app_front;
mod bench;
mod bloodport;
mod c_lang;
mod checks;
mod csharp_lang;
mod fresh;
mod go_lang;
mod java_lang;
mod kotlin_lang;
mod mcp;
mod php_lang;
mod probe;
mod pwsh_lang;
mod python;
mod record;
mod report;
mod ruby_lang;
mod runner;
mod rust_lang;
mod selftest;
mod swift_lang;
mod toolchain;
mod ts;
mod types;

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand};
use probe::{DialectManifest, drift};
use runner::Runner;

#[derive(Parser)]
#[command(
    name = "blood-anything",
    version,
    about = "Port code to Blood with your coding agent, and prove the port still behaves the same."
)]
struct Cli {
    /// Toolchain and cache root (default: ./.blood-anything, or $BLOOD_ANYTHING_HOME)
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Fetch the latest Blood release, verify it, install it, and re-learn what its compiler accepts
    Update {
        /// Ask GitHub even when the cached release metadata is still fresh
        #[arg(long)]
        force: bool,
        /// Use cached release metadata when it is younger than this many seconds
        #[arg(long, default_value_t = 300)]
        max_age: u64,
    },
    /// Run the dialect probe corpus against the installed compiler and print the manifest
    Probe,
    /// Show the installed toolchain, the latest Blood release, and host prerequisites
    Doctor,
    /// Record what a .ts/.js/.py/.rs/.java/.c/.go/.rb/.php/.cs/.kt/.ps1/.swift unit's functions do, and scaffold blood-port/
    Record {
        /// Path to the unit file (relative to this directory): .ts, .js, .mjs, .cjs, .py, .rs, .java, .c, .go, .rb, .php, .cs, .kt, .ps1 or .swift
        file: PathBuf,
        /// Only record these functions (repeatable; default: every supported export)
        #[arg(long = "fn")]
        only: Vec<String>,
        /// Extra inputs: a JSON array (or single object) of {"fn": "...", "args": [...]}
        /// rows merged with the generated inputs
        #[arg(long)]
        inputs: Option<PathBuf>,
        /// Capture calls from the original's own test command (Python units):
        /// `record file.py --from-tests -- python3 -m unittest discover -s tests`
        #[arg(long)]
        from_tests: bool,
        /// The test command for --from-tests (everything after `--`)
        #[arg(last = true)]
        test_command: Vec<String>,
    },
    /// Replay every recorded case against blood-port/src/port.blood
    Diff {
        /// Refuse waived known differences: every recorded case must match
        #[arg(long)]
        strict: bool,
    },
    /// Record currently failing cases as exact known-diff waivers (with a reason)
    Waive {
        /// Failing case names to waive (case_0012 or 12)
        cases: Vec<String>,
        /// Waive every currently failing case of this function
        #[arg(long = "fn")]
        func: Option<String>,
        /// Waive every currently failing recorded case
        #[arg(long)]
        all: bool,
        /// Why this difference is known and acceptable (required, at least 8 characters)
        #[arg(long)]
        reason: String,
    },
    /// Remove known-diff waivers by case, all at once, or the ones that hold nothing now
    Unwaive {
        /// Case names whose waivers to remove (case_0012 or 12)
        cases: Vec<String>,
        /// Remove every waiver
        #[arg(long)]
        all: bool,
        /// Remove only waivers whose case passes now (they hold nothing)
        #[arg(long)]
        stale: bool,
    },
    /// Carry blood-port forward to the installed Blood version with Blood's bundled migrations
    Migrate,
    /// Definition of done: pinned compiler, original unchanged, no stubs, check + lint clean, every case and fresh held-out input matches
    Gate {
        /// Replay the held-out step with this seed instead of a clock seed
        #[arg(long)]
        held_out_seed: Option<u64>,
        /// Total fresh held-out inputs across all functions (0 disables the step)
        #[arg(long, default_value_t = 48)]
        held_out_cases: usize,
        /// Refuse waived known differences: every recorded case must match
        #[arg(long)]
        strict: bool,
    },
    /// Run fresh inputs through the original and the port without keeping them
    Fuzz {
        /// Seed for the fresh inputs (default: clock)
        #[arg(long)]
        seed: Option<u64>,
        /// Total fresh inputs across all functions
        #[arg(long, default_value_t = 24)]
        count: usize,
        /// Append mismatching inputs to blood-port/cases.jsonl
        #[arg(long)]
        keep: bool,
    },
    /// Prove that diff and gate refuse planted wrong ports while the correct port passes
    Selftest,
    /// Write blood-port/REPORT.md and print the port's state (pin, recording seal, verified, guards)
    Report,
    /// Rank candidate source files in a repository by bridgeable functions and risks (static, no model)
    Analyze {
        /// File or directory to scan (default: this directory)
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Serve the CLI as MCP tools over stdio (JSON-RPC 2.0), for coding agents
    Mcp,
    /// Write project-local agent integration: .mcp.json and the blood-anything skill
    Setup {
        /// Remove the generated files again
        #[arg(long)]
        remove: bool,
    },
    /// Compare the original against the Blood port on the recorded successful cases (batch timing)
    Bench,
    /// Port a whole CLI: record it black-box, scaffold a Blood front door, wire units in, lift to pure Blood
    App {
        #[command(subcommand)]
        cmd: AppCmd,
    },
}

#[derive(Subcommand)]
enum AppCmd {
    /// Record what the original CLI does from docs `$ ...` examples and --inputs (two runs per case; differences become wildcards)
    Record {
        /// App folder (default: this directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// App name (default: the folder name)
        #[arg(long)]
        name: Option<String>,
        /// Per-case timeout in seconds (default: 30, or the saved value)
        #[arg(long)]
        timeout: Option<u64>,
        /// JSONL (or JSON array) of {"name","args","stdin","env","files","remove"} rows
        #[arg(long)]
        inputs: Option<PathBuf>,
        /// Snapshot this file or folder into cases/files and copy it into a fresh folder before every case (repeatable)
        #[arg(long = "fresh")]
        fresh: Vec<String>,
        /// Normalizer: timestamps, uuids, key-order, or NAME=REGEX (repeatable)
        #[arg(long = "normalize")]
        normalize: Vec<String>,
        /// The original command, after `--`
        #[arg(last = true, required = true)]
        command: Vec<String>,
    },
    /// Replay every recorded case against the original, --build "<command>", or the Blood front door
    Replay {
        /// App folder (default: this directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Replay this command instead of the Blood front door
        #[arg(long)]
        build: Option<String>,
        /// Rerun one case by name (or unique name prefix)
        #[arg(long)]
        case: Option<String>,
        /// Print and write failures as shapes only (lengths, hashes, line/column), never values
        #[arg(long)]
        redact: bool,
    },
    /// Scaffold blood-app/: a Blood front door that passes every command to the original, builds it and replays
    FrontDoor {
        /// App folder (default: this directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Route a command (or the app's own name for no-arg/flag argv) to a gated unit, write glue once, rebuild and replay
    Wire {
        /// Unit folder that holds blood-port/ (relative to the app folder; `.` for the app folder itself)
        unit: String,
        /// App folder (default: this directory)
        #[arg(long, default_value = ".")]
        dir: PathBuf,
        /// Command name to route to the unit; pass the app's own name for no-argument/flag/unknown argv
        #[arg(long)]
        command: String,
        /// Skip running gate on the unit first
        #[arg(long)]
        skip_gate: bool,
    },
    /// Remove the fallback path and prove the app is pure Blood (strict gates, 0% fallback, original hidden)
    Lift {
        /// App folder (default: this directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Check both sides against the recording: original changed vs port regression
    Drift {
        /// App folder (default: this directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Replay this command instead of the Blood front door
        #[arg(long)]
        build: Option<String>,
    },
}

fn resolve_root(cli: &Cli) -> PathBuf {
    cli.root.clone().unwrap_or_else(toolchain::default_root)
}

fn main() {
    match run() {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("blood-anything: {e:#}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<i32> {
    let cli = Cli::parse();
    let root = resolve_root(&cli);
    let project = std::env::current_dir().context("reading the current directory")?;
    match cli.cmd {
        Cmd::Update { force, max_age } => {
            update(&root, force, max_age)?;
            Ok(0)
        }
        Cmd::Probe => {
            let runner = load_or_default_runner(&root);
            let tc = toolchain::current_toolchain(&root)?;
            let manifest = probe::run(&root, &runner, &tc.version, &tc.commit)?;
            print_manifest(&manifest, None);
            Ok(0)
        }
        Cmd::Doctor => {
            doctor(&root)?;
            Ok(0)
        }
        Cmd::Record {
            file,
            only,
            inputs,
            from_tests,
            test_command,
        } => {
            if from_tests && test_command.is_empty() {
                bail!("--from-tests needs a test command after `--`");
            }
            if !from_tests && !test_command.is_empty() {
                bail!("a test command was given without --from-tests");
            }
            let (manifest, summary) = record::record(
                &project,
                &file,
                &only,
                &root,
                inputs.as_deref(),
                if from_tests {
                    Some(&test_command)
                } else {
                    None
                },
            )?;
            println!(
                "\nrecorded {} cases for {} function(s) -> blood-port/cases.jsonl",
                summary.cases,
                manifest.functions.len()
            );
            for (name, n) in &summary.per_fn {
                println!("  {name}: {n} cases");
            }
            if summary.threw > 0 {
                println!(
                    "  {} call(s) threw; those functions get `fails {{ PortFault }}` in their signature",
                    summary.threw
                );
            }
            if summary.skipped > 0 {
                println!("  {} call(s) skipped", summary.skipped);
            }
            println!(
                "\nnext: edit blood-port/src/port.blood, then run `blood-anything diff` or `blood-anything gate`"
            );
            Ok(0)
        }
        Cmd::Diff { strict } => {
            let runner = load_or_default_runner(&root);
            let ok = bloodport::diff_with(&runner, &root, &project, strict)?;
            if ok {
                println!(
                    "diff passes: the port matches every recorded case{}",
                    if strict {
                        ""
                    } else {
                        " or its exact known-diff waivers"
                    }
                );
                Ok(0)
            } else {
                println!("diff failed");
                Ok(1)
            }
        }
        Cmd::Waive {
            cases,
            func,
            all,
            reason,
        } => {
            let runner = load_or_default_runner(&root);
            bloodport::waive(
                &runner,
                &root,
                &project,
                &cases,
                func.as_deref(),
                all,
                &reason,
            )?;
            Ok(0)
        }
        Cmd::Unwaive { cases, all, stale } => {
            let runner = load_or_default_runner(&root);
            bloodport::unwaive(&runner, &root, &project, &cases, all, stale)?;
            Ok(0)
        }
        Cmd::Migrate => {
            let runner = load_or_default_runner(&root);
            let ok = bloodport::migrate(&runner, &root, &project)?;
            Ok(if ok { 0 } else { 1 })
        }
        Cmd::Gate {
            held_out_seed,
            held_out_cases,
            strict,
        } => {
            let runner = load_or_default_runner(&root);
            let opts = bloodport::GateOptions {
                held_out_seed,
                held_out_cases,
                strict_waivers: strict,
            };
            let ok = bloodport::gate(&runner, &root, &project, &opts)?;
            Ok(if ok { 0 } else { 1 })
        }
        Cmd::Fuzz { seed, count, keep } => {
            let runner = load_or_default_runner(&root);
            let manifest = bloodport::read_manifest(&project)?;
            let cases = record::read_cases(&project)?;
            let seed = seed.unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1)
                    & 0xffff_ffff
            });
            let fns = manifest.functions.len().max(1);
            let per_fn = (count / fns).clamp(1, 8);
            let report = bloodport::run_fresh(
                &runner,
                &root,
                &project,
                &manifest,
                &cases,
                seed,
                per_fn,
                "fuzz",
                "fuzz.blood",
            )?;
            println!(
                "fuzz: {}/{} fresh inputs matched (seed {seed})",
                report.matched, report.expected
            );
            for (name, call, detail) in report.failures.iter().take(8) {
                println!("  FAIL {name}: {call}");
                for line in detail.lines().take(2) {
                    println!("         {}", line.trim());
                }
            }
            if report.failures.len() > 8 {
                println!("  ... and {} more", report.failures.len() - 8);
            }
            if report.expected == 0 {
                println!("  no fresh inputs were applicable for these signatures");
            }
            if keep && !report.failures.is_empty() {
                let failing: Vec<record::Case> = report
                    .cases
                    .iter()
                    .filter(|c| {
                        let name = format!("fuzz_{:04}", c.id);
                        report.failures.iter().any(|(n, _, _)| n == &name)
                    })
                    .cloned()
                    .collect();
                let mut all = cases.clone();
                let start = all.iter().map(|c| c.id).max().unwrap_or(0) + 1;
                let kept = failing.len();
                for (id, mut case) in (start..).zip(failing) {
                    case.id = id;
                    all.push(case);
                }
                record::write_cases(&project, &all)?;
                bloodport::write_replay(&project, &manifest, &all)?;
                println!(
                    "kept {kept} failing case(s) in blood-port/cases.jsonl; run `blood-anything diff`"
                );
            }
            Ok(if report.failures.is_empty() { 0 } else { 1 })
        }
        Cmd::Selftest => {
            let ok = selftest::run(&root)?;
            Ok(if ok { 0 } else { 1 })
        }
        Cmd::Report => {
            report::run(&root, &project)?;
            Ok(0)
        }
        Cmd::Analyze { path } => {
            let target = if path.is_absolute() {
                path
            } else {
                project.join(path)
            };
            analyze::run(&root, &target)?;
            Ok(0)
        }
        Cmd::Mcp => {
            mcp::serve(&root, &project)?;
            Ok(0)
        }
        Cmd::Setup { remove } => {
            mcp::setup(&root, &project, remove)?;
            Ok(0)
        }
        Cmd::Bench => {
            let runner = load_or_default_runner(&root);
            bench::run(&runner, &root, &project)?;
            Ok(0)
        }
        Cmd::App { cmd } => {
            let runner = load_or_default_runner(&root);
            let abs = |dir: PathBuf| {
                if dir.is_absolute() {
                    dir
                } else {
                    project.join(dir)
                }
            };
            match cmd {
                AppCmd::Record {
                    dir,
                    name,
                    timeout,
                    inputs,
                    fresh,
                    normalize,
                    command,
                } => {
                    let dir = abs(dir);
                    let inputs = inputs.map(|p| if p.is_absolute() { p } else { project.join(p) });
                    let opts = app::RecordOpts {
                        name,
                        timeout_secs: timeout,
                        inputs,
                        fresh,
                        normalizers: normalize,
                        run: command,
                    };
                    app::record(&runner, &root, &dir, &opts)?;
                    Ok(0)
                }
                AppCmd::Replay {
                    dir,
                    build,
                    case,
                    redact,
                } => {
                    let dir = abs(dir);
                    let ok = app::replay(
                        &runner,
                        &root,
                        &dir,
                        &app::ReplayOpts {
                            build,
                            case,
                            redact,
                        },
                    )?;
                    Ok(if ok { 0 } else { 1 })
                }
                AppCmd::FrontDoor { dir } => {
                    let ok = app_front::front_door(&runner, &root, &abs(dir))?;
                    Ok(if ok { 0 } else { 1 })
                }
                AppCmd::Wire {
                    unit,
                    dir,
                    command,
                    skip_gate,
                } => {
                    let ok =
                        app_front::wire(&runner, &root, &abs(dir), &unit, &command, skip_gate)?;
                    Ok(if ok { 0 } else { 1 })
                }
                AppCmd::Lift { dir } => {
                    let ok = app_front::lift(&runner, &root, &abs(dir))?;
                    Ok(if ok { 0 } else { 1 })
                }
                AppCmd::Drift { dir, build } => {
                    let ok = app_front::drift(&runner, &root, &abs(dir), build.as_deref())?;
                    Ok(if ok { 0 } else { 1 })
                }
            }
        }
    }
}

fn load_or_default_runner(root: &Path) -> Runner {
    runner::load_runner(root).unwrap_or_else(|| {
        if cfg!(windows) && !runner::wsl_distros().is_empty() {
            // Only reached if `update` has not written config.json yet.
            Runner::Native
        } else {
            Runner::Native
        }
    })
}

fn previous_version(root: &Path) -> Option<String> {
    toolchain::current_toolchain(root).ok().map(|tc| tc.version)
}

/// The most recent manifest that is not for `version`, to report drift against.
fn earlier_manifest(root: &Path, version: &str) -> Option<DialectManifest> {
    let dir = root.join("dialect");
    let mut best: Option<(std::time::SystemTime, DialectManifest)> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.file_stem().and_then(|s| s.to_str()) == Some(&format!("v{version}")) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(m) = serde_json::from_slice::<DialectManifest>(&bytes) else {
            continue;
        };
        let modified = entry
            .metadata()
            .and_then(|md| md.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().map(|(t, _)| modified > *t).unwrap_or(true) {
            best = Some((modified, m));
        }
    }
    best.map(|(_, m)| m)
}

fn print_manifest(manifest: &DialectManifest, against: Option<&DialectManifest>) {
    let changes = against.map(|p| drift(p, manifest)).unwrap_or_default();
    println!(
        "dialect {}: {}/{} constructs accepted by {}",
        manifest.version, manifest.passed, manifest.total, manifest.compiler
    );
    for c in &manifest.constructs {
        let mark = if c.ok { "ok  " } else { "FAIL" };
        let note = changes
            .iter()
            .find(|(n, _, _)| n == &c.name)
            .map(|(_, old, new)| match (old, new) {
                (true, false) => "  <- newly broken",
                (false, true) => "  <- fixed",
                _ => "",
            })
            .unwrap_or("");
        println!("  {mark} {}{note}", c.name);
        if !c.ok {
            for d in &c.diagnostics {
                println!("         {d}");
            }
        }
    }
    if let Some(prev) = against {
        if changes.is_empty() {
            println!("drift since v{}: none", prev.version);
        } else {
            let broken = changes.iter().filter(|(_, old, new)| *old && !new).count();
            let fixed = changes.iter().filter(|(_, old, new)| !*old && *new).count();
            println!(
                "drift since v{}: {broken} newly broken, {fixed} fixed",
                prev.version
            );
        }
    }
}

/// Install the Linux toolchain inside WSL and describe it on the Windows side.
fn install_wsl(
    root: &Path,
    release: &toolchain::Release,
    distro: &str,
) -> Result<toolchain::Toolchain> {
    let version = release.tag_name.trim_start_matches('v').to_string();
    let arch_out = runner::wsl_script(distro, "uname -m\n", &[])?;
    if !arch_out.status.success() {
        bail!(
            "WSL ({distro}) is not usable: {}",
            String::from_utf8_lossy(&arch_out.stderr).trim()
        );
    }
    let arch = String::from_utf8_lossy(&arch_out.stdout).trim().to_string();
    let slug = match arch.as_str() {
        "x86_64" => "linux-x86_64",
        "aarch64" => "linux-arm64",
        other => bail!("no prebuilt Blood toolchain for WSL architecture {other}"),
    };
    let asset_name = format!("blood-{version}-{slug}.tar.gz");
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == asset_name)
        .ok_or_else(|| anyhow!("release {} has no asset {asset_name}", release.tag_name))?;

    // Download and verify on the host, then hand the verified archive to WSL.
    let downloads = root.join("downloads");
    let archive = downloads.join(&asset_name);
    toolchain::download(&asset.browser_download_url, &archive)?;
    let sums = downloads.join("SHA256SUMS.txt");
    let sums_asset = release
        .assets
        .iter()
        .find(|a| a.name == "SHA256SUMS.txt")
        .ok_or_else(|| anyhow!("release {} has no SHA256SUMS.txt", release.tag_name))?;
    let _ = std::fs::remove_file(&sums);
    toolchain::download(&sums_asset.browser_download_url, &sums)?;
    let want = toolchain::expected_sha256(&sums, &asset_name)?;
    let got = toolchain::sha256_hex(&archive)?;
    if got != want {
        let _ = std::fs::remove_file(&archive);
        bail!("sha256 mismatch for {asset_name}: expected {want}, got {got}");
    }

    let src_dir = runner::win_to_wsl_path(&downloads)?;
    let out = runner::wsl_script(
        distro,
        runner::WSL_INSTALL_SCRIPT,
        &[&asset_name, &src_dir, &version],
    )?;
    if !out.status.success() {
        bail!(
            "installing Blood inside WSL ({distro}) failed:\n{}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let home = stdout
        .lines()
        .find_map(|l| l.trim().strip_prefix("HOME="))
        .ok_or_else(|| anyhow!("WSL install script did not report HOME: {stdout}"))?
        .to_string();
    let linux_bin = format!("{home}/.blood-anything/toolchains/v{version}/blood");

    let tc = toolchain::Toolchain {
        version: version.clone(),
        tag: release.tag_name.clone(),
        commit: release.target_commitish.clone(),
        published_at: release.published_at.clone(),
        asset: asset_name,
        sha256: want,
        bin: linux_bin,
    };
    let meta_dir = root.join("toolchains").join(format!("v{version}"));
    std::fs::create_dir_all(&meta_dir)?;
    std::fs::write(
        meta_dir.join("toolchain.json"),
        serde_json::to_vec_pretty(&tc)?,
    )?;
    toolchain::set_current(root, &version)?;
    Ok(tc)
}

fn update(root: &Path, force: bool, max_age: u64) -> Result<()> {
    let (release, from_cache) =
        toolchain::latest_release(root, if force { None } else { Some(max_age) })?;
    let latest = release.tag_name.trim_start_matches('v').to_string();
    let before = previous_version(root);
    let already = before.as_deref() == Some(latest.as_str());

    // Decide where Blood runs: keep the configured runner; otherwise on Windows
    // prefer WSL (its Linux compiler links out of the box), elsewhere native.
    let existing = runner::load_runner(root);
    let chosen = match &existing {
        Some(r) => r.clone(),
        None => {
            if cfg!(windows) {
                match runner::wsl_distros().into_iter().next() {
                    Some(distro) => Runner::Wsl { distro },
                    None => Runner::Native,
                }
            } else {
                Runner::Native
            }
        }
    };

    if !already {
        println!(
            "latest Blood release: {} (cut {} from commit {})",
            release.tag_name,
            release.published_at,
            &release.target_commitish[..release.target_commitish.len().min(10)]
        );
    }

    let tc = match &chosen {
        Runner::Native => toolchain::install(root, &release)?,
        Runner::Wsl { distro } => install_wsl(root, &release, distro)?,
    };
    runner::save_runner(root, &chosen)?;
    let live = chosen.version_line(root)?;

    match &before {
        Some(prev) if prev != &latest => println!("updated Blood v{prev} -> v{}", tc.version),
        None => println!("installed Blood v{}", tc.version),
        _ => println!("Blood v{} is already current", tc.version),
    }
    println!("  compiler : {}", live);
    println!("  runner   : {}", chosen.describe());
    println!("  asset    : {} (sha256 ok)", tc.asset);
    println!("  commit   : {}", tc.commit);
    if from_cache {
        println!("  release metadata: cached (use --force to re-check now)");
    }

    // Re-learn the dialect from the compiler that was just installed.
    let against = earlier_manifest(root, &tc.version);
    let manifest = probe::run(root, &chosen, &tc.version, &tc.commit)?;
    println!();
    print_manifest(&manifest, against.as_ref());
    Ok(())
}

fn on_path(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn doctor(root: &Path) -> Result<()> {
    println!("root: {}", root.display());
    let chosen = match runner::load_runner(root) {
        Some(r) => r,
        None => {
            if cfg!(windows) {
                match runner::wsl_distros().into_iter().next() {
                    Some(distro) => Runner::Wsl { distro },
                    None => Runner::Native,
                }
            } else {
                Runner::Native
            }
        }
    };
    let tc = toolchain::current_toolchain(root)?;
    let live = chosen.version_line(root)?;
    println!("installed Blood v{} ({live})", tc.version);
    println!("  runner : {}", chosen.describe());
    println!("  commit : {}", tc.commit);
    if let Some(m) = probe::load_manifest(root, &tc.version) {
        println!("  dialect: {}/{} constructs accepted", m.passed, m.total);
    } else {
        println!("  dialect: not probed yet (run `blood-anything probe`)");
    }

    if let Ok((release, _)) = toolchain::latest_release(root, Some(300)) {
        let latest = release.tag_name.trim_start_matches('v');
        if latest == tc.version {
            println!("latest release: {} (up to date)", release.tag_name);
        } else {
            println!(
                "latest release: {} (run `blood-anything update`)",
                release.tag_name
            );
        }
    } else {
        println!("latest release: could not check GitHub (offline or rate limited)");
    }

    match &chosen {
        Runner::Wsl { distro } => {
            let out = runner::wsl_script(distro, "clang --version | head -1\n", &[])?;
            let clang = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if clang.is_empty() {
                println!(
                    "  WSL clang: missing (run `sudo apt-get install -y clang` inside {distro})"
                );
            } else {
                println!("  WSL clang: {clang}");
            }
            let rec = runner::wsl_script(
                distro,
                "for t in node python3 rustc javac gcc go ruby php swiftc kotlinc pwsh; do if command -v \"$t\" >/dev/null 2>&1; then printf '%s ' \"$t\"; fi; done\n",
                &[],
            )?;
            let rec = String::from_utf8_lossy(&rec.stdout).trim().to_string();
            println!(
                "  WSL recorders: {}",
                if rec.is_empty() {
                    "none found".to_string()
                } else {
                    rec
                }
            );
        }
        Runner::Native => {
            if cfg!(windows) {
                let mut missing = Vec::new();
                for tool in ["clang", "lld-link"] {
                    if on_path(tool) {
                        println!("  {tool}: ok");
                    } else {
                        println!("  {tool}: missing");
                        missing.push(tool);
                    }
                }
                let has_vs = [
                    r"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC",
                    r"C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Tools\MSVC",
                    r"C:\Program Files (x86)\Windows Kits\10\Lib",
                ]
                .iter()
                .any(|p| Path::new(p).exists());
                if has_vs {
                    println!("  Windows SDK / MSVC libs: ok");
                } else {
                    println!(
                        "  Windows SDK / MSVC libs: missing (needed by `blood test`/`blood build`; `blood check` works without them)"
                    );
                }
            } else {
                for tool in ["clang", "cc"] {
                    if on_path(tool) {
                        println!("  {tool}: ok");
                        break;
                    }
                }
            }
        }
    }
    Ok(())
}
