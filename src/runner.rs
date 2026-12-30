//! Where Blood runs. On Linux, macOS and Windows-with-MSVC-libs that is the
//! native compiler; on Windows without a linker, `blood check`/`test`/`lint`
//! run inside WSL, whose Linux compiler links out of the box.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::toolchain;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "runner", rename_all = "lowercase")]
pub enum Runner {
    Native,
    Wsl { distro: String },
}

pub fn config_path(root: &Path) -> PathBuf {
    root.join("config.json")
}

pub fn load_runner(root: &Path) -> Option<Runner> {
    let bytes = std::fs::read(config_path(root)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn save_runner(root: &Path, runner: &Runner) -> Result<()> {
    std::fs::create_dir_all(root)?;
    std::fs::write(config_path(root), serde_json::to_vec_pretty(runner)?)?;
    Ok(())
}

impl Runner {
    pub fn describe(&self) -> String {
        match self {
            Runner::Native => "native".to_string(),
            Runner::Wsl { distro } => format!("WSL ({distro})"),
        }
    }

    /// Run the installed Blood compiler with `args` in `cwd` (a host path).
    pub fn run_blood(&self, root: &Path, cwd: &Path, args: &[&str]) -> Result<Output> {
        self.run_blood_env(root, cwd, &[], args)
    }

    /// Like `run_blood`, with extra environment variables for the compiler
    /// (for example `BLOOD_TOOLCHAIN=local` during `blood rewrite`).
    pub fn run_blood_env(
        &self,
        root: &Path,
        cwd: &Path,
        envs: &[(&str, &str)],
        args: &[&str],
    ) -> Result<Output> {
        let tc = toolchain::current_toolchain(root)?;
        match self {
            Runner::Native => {
                let bin = toolchain::blood_bin(root, &tc);
                let mut cmd = Command::new(&bin);
                for (k, v) in envs {
                    cmd.env(k, v);
                }
                cmd.args(args)
                    .current_dir(cwd)
                    .output()
                    .with_context(|| format!("running {}", bin.display()))
            }
            Runner::Wsl { distro } => {
                let mut cmd = Command::new("wsl");
                cmd.args(["-d", distro.as_str(), "--", "env"]);
                for (k, v) in envs {
                    cmd.arg(format!("{k}={v}"));
                }
                cmd.arg(tc.bin.as_str())
                    .args(args)
                    .current_dir(cwd)
                    .output()
                    .with_context(|| format!("running blood in WSL ({distro})"))
            }
        }
    }

    /// `blood --version`, trimmed to its first line.
    pub fn version_line(&self, root: &Path) -> Result<String> {
        let out = self.run_blood(root, root, &["--version"])?;
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().next().unwrap_or("").trim().to_string();
        if line.is_empty() {
            bail!(
                "blood --version printed nothing: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(line)
    }
}

fn decode_wsl_list(bytes: &[u8]) -> String {
    // `wsl -l -q` writes UTF-16LE when stdout is a pipe.
    let looks_utf16 = bytes.len() >= 2 && bytes.iter().skip(1).step_by(2).any(|b| *b == 0);
    if looks_utf16 {
        let units: Vec<u16> = bytes
            .chunks(2)
            .filter(|c| c.len() == 2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Linux distributions registered with WSL (Windows only). Empty elsewhere.
pub fn wsl_distros() -> Vec<String> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let Ok(out) = Command::new("wsl").args(["-l", "-q"]).output() else {
        return Vec::new();
    };
    decode_wsl_list(&out.stdout)
        .lines()
        .map(|l| l.trim().trim_matches('\0').to_string())
        .filter(|l| !l.is_empty() && !l.starts_with("docker-desktop"))
        .collect()
}

/// Run a bash script (fed on stdin) inside WSL with positional arguments.
pub fn wsl_script(distro: &str, script: &str, args: &[&str]) -> Result<Output> {
    let mut child = Command::new("wsl")
        .args(["-d", distro, "--", "bash", "-s", "--"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting wsl -d {distro}"))?;
    child
        .stdin
        .as_mut()
        .ok_or_else(|| anyhow!("wsl stdin closed"))?
        .write_all(script.as_bytes())?;
    Ok(child.wait_with_output()?)
}

/// `C:\a b\c` -> `/mnt/c/a b/c`.
pub fn win_to_wsl_path(path: &Path) -> Result<String> {
    // Existing paths resolve through canonicalize; output files that do not
    // exist yet fall back to a lexical absolute path.
    let abs = path
        .canonicalize()
        .or_else(|_| std::path::absolute(path))
        .with_context(|| format!("resolving {}", path.display()))?;
    let s = abs.to_string_lossy().replace('\\', "/");
    // canonicalize() on Windows returns verbatim paths like `\\?\C:\...`.
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        let rest = s[2..].trim_start_matches('/');
        Ok(format!("/mnt/{drive}/{rest}"))
    } else {
        bail!(
            "cannot map {} into WSL (expected a drive-letter path)",
            abs.display()
        )
    }
}

/// The WSL distro used for toolchains that live inside WSL (from the runner
/// config, else the first registered distro).
pub fn wsl_distro_name(root: &Path) -> Option<String> {
    match load_runner(root) {
        Some(Runner::Wsl { distro }) => Some(distro),
        _ => wsl_distros().into_iter().next(),
    }
}

/// One argument for [`wsl_exec`]: a plain string or a host path to translate.
pub enum WslArg<'a> {
    Plain(&'a str),
    Path(&'a Path),
}

/// Run `<program> <args...>` inside WSL, translating `Path` arguments to
/// `/mnt/<drive>/...` paths.
pub fn wsl_exec(distro: &str, program: &str, args: &[WslArg<'_>]) -> Result<Output> {
    let mut cmd = Command::new("wsl");
    cmd.args(["-d", distro, "--", program]);
    for arg in args {
        match arg {
            WslArg::Plain(s) => {
                cmd.arg(s);
            }
            WslArg::Path(p) => {
                cmd.arg(win_to_wsl_path(p)?);
            }
        }
    }
    cmd.output()
        .with_context(|| format!("running {program} in WSL ({distro})"))
}

/// Run a bash script with translated positional arguments inside WSL (the
/// script is fed on stdin; `args` become `$1`, `$2`, ...).
pub fn wsl_bash_args(distro: &str, script: &str, args: &[WslArg<'_>]) -> Result<Output> {
    let mut cmd = Command::new("wsl");
    cmd.args(["-d", distro, "--", "bash", "-s", "--"]);
    for arg in args {
        match arg {
            WslArg::Plain(s) => {
                cmd.arg(s);
            }
            WslArg::Path(p) => {
                cmd.arg(win_to_wsl_path(p)?);
            }
        }
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("starting wsl -d {distro}"))?;
    child
        .stdin
        .as_mut()
        .ok_or_else(|| anyhow!("wsl stdin closed"))?
        .write_all(script.as_bytes())?;
    Ok(child.wait_with_output()?)
}

/// Where a source language's runtime lives. On Windows, Python runs inside
/// WSL (the Store `python3` alias on Windows is a stub); elsewhere it is native.
#[derive(Debug, Clone)]
pub enum PythonHost {
    Native,
    Wsl { distro: String },
}

/// The Python runtime for recording Python units, if one exists.
pub fn python_host(root: &Path) -> Option<PythonHost> {
    if cfg!(windows) {
        let distro = match load_runner(root) {
            Some(Runner::Wsl { distro }) => Some(distro),
            _ => wsl_distros().into_iter().next(),
        }?;
        Some(PythonHost::Wsl { distro })
    } else {
        Some(PythonHost::Native)
    }
}

impl PythonHost {
    /// Run `python3 <script> <path_args...> <tail_args...>`; path arguments are
    /// translated to WSL paths on Windows.
    pub fn run(&self, script: &Path, path_args: &[&Path], tail_args: &[&str]) -> Result<Output> {
        match self {
            PythonHost::Native => {
                let mut last: Option<std::io::Error> = None;
                for exe in ["python3", "python"] {
                    let out = Command::new(exe)
                        .arg(script)
                        .args(path_args)
                        .args(tail_args)
                        .output();
                    match out {
                        Ok(o) => return Ok(o),
                        Err(e) => last = Some(e),
                    }
                }
                Err(anyhow!(
                    "python3 is not runnable ({})",
                    last.map(|e| e.to_string()).unwrap_or_default()
                ))
            }
            PythonHost::Wsl { distro } => {
                let mut cmd = Command::new("wsl");
                cmd.args([
                    "-d",
                    distro.as_str(),
                    "--",
                    "python3",
                    &win_to_wsl_path(script)?,
                ]);
                for path in path_args {
                    cmd.arg(win_to_wsl_path(path)?);
                }
                cmd.args(tail_args);
                cmd.output()
                    .with_context(|| format!("running python3 in WSL ({distro})"))
            }
        }
    }
}

pub const WSL_INSTALL_SCRIPT: &str = r#"set -euo pipefail
asset="$1"
src_dir="$2"
ver="$3"
root="$HOME/.blood-anything"
mkdir -p "$root/downloads" "$root/toolchains"
cp "$src_dir/$asset" "$root/downloads/$asset"
rm -rf "$root/toolchains/v$ver" "$root/toolchains/.staging-v$ver"
mkdir -p "$root/toolchains/.staging-v$ver"
tar -xzf "$root/downloads/$asset" -C "$root/toolchains/.staging-v$ver"
mv "$root/toolchains/.staging-v$ver" "$root/toolchains/v$ver"
echo "HOME=$HOME"
"$root/toolchains/v$ver/blood" --version
"#;
