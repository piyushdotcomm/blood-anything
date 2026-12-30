//! Toolchain install, runner and dialect probe: resolve, download, verify and
//! install Blood toolchains, and remember which versions alias keeps its cache.
//!
//! Root layout (default: `<project>/.blood-anything`, override with `--root` or
//! `BLOOD_ANYTHING_HOME`):
//!
//! ```text
//! <root>/
//!   cache/latest-release.json        ETag + last release metadata
//!   downloads/<asset>                verified archives, kept for reinstall
//!   toolchains/v<version>/           extracted toolchain + toolchain.json
//!   current.json                     { "version": "0.0.28" }
//!   dialect/v<version>.json          what the compiler accepted (see probe.rs)
//! ```

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const API_LATEST: &str = "https://api.github.com/repos/anomalyco/blood/releases/latest";
const USER_AGENT: &str = "blood-anything/0.1 (+https://github.com/anomalyco/blood)";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Release {
    pub tag_name: String,
    pub target_commitish: String,
    pub published_at: String,
    pub html_url: String,
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct ReleaseCache {
    etag: String,
    release: Release,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Toolchain {
    pub version: String,
    pub tag: String,
    /// The commit the release was cut from (`target_commitish`).
    pub commit: String,
    pub published_at: String,
    pub asset: String,
    pub sha256: String,
    /// Path of the compiler binary relative to the toolchain directory.
    pub bin: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Current {
    version: String,
}

/// Where state lives. `BLOOD_ANYTHING_HOME` wins, else `<cwd>/.blood-anything`.
pub fn default_root() -> PathBuf {
    if let Ok(home) = std::env::var("BLOOD_ANYTHING_HOME")
        && !home.trim().is_empty()
    {
        return PathBuf::from(home);
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".blood-anything")
}

/// The archive for this host, or an error naming the platform.
pub fn host_asset(version: &str) -> Result<String> {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let slug = match (os, arch) {
        ("windows", "x86_64") => "windows-x86_64.zip",
        ("linux", "x86_64") => "linux-x86_64.tar.gz",
        ("linux", "aarch64") => "linux-arm64.tar.gz",
        ("macos", "aarch64") => "macos-arm64.tar.gz",
        _ => bail!(
            "no prebuilt Blood toolchain for {os}/{arch} (Blood ships macOS arm64, Linux x86_64, Linux arm64 and Windows x86_64)"
        ),
    };
    Ok(format!("blood-{version}-{slug}"))
}

/// Latest release, revalidated with an ETag. A 304 is free against GitHub's
/// rate limit and still returns the cached release, so calling this on every
/// `blood-anything` run is cheap. `max_age_secs: Some(n)` skips the network when
/// the cache is fresh enough.
pub fn latest_release(root: &Path, max_age_secs: Option<u64>) -> Result<(Release, bool)> {
    let cache_path = root.join("cache").join("latest-release.json");
    let cached: Option<ReleaseCache> = fs::read(&cache_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());

    if let (Some(max_age), Some(cache)) = (max_age_secs, &cached)
        && let Ok(meta) = fs::metadata(&cache_path)
        && let Ok(modified) = meta.modified()
        && modified
            .elapsed()
            .map(|d| d.as_secs() < max_age)
            .unwrap_or(false)
    {
        return Ok((cache.release.clone(), true));
    }

    let mut req = ureq::get(API_LATEST)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/vnd.github+json");
    if let Some(cache) = &cached {
        req = req.set("If-None-Match", &cache.etag);
    }

    match req.call() {
        Ok(resp) => {
            let etag = resp.header("etag").unwrap_or("").to_string();
            let release: Release = resp
                .into_json()
                .context("GitHub returned an unexpected release payload")?;
            fs::create_dir_all(root.join("cache"))?;
            let cache = ReleaseCache {
                etag,
                release: release.clone(),
            };
            fs::write(&cache_path, serde_json::to_vec_pretty(&cache)?)?;
            Ok((release, false))
        }
        Err(ureq::Error::Status(304, _)) => {
            let cache = cached.ok_or_else(|| anyhow!("GitHub said 304 but the cache is gone"))?;
            // Touch the cache so max_age_secs sees a fresh check.
            let _ = fs::write(&cache_path, serde_json::to_vec_pretty(&cache)?);
            Ok((cache.release, true))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            let hint = if code == 403 || code == 429 {
                " (GitHub API rate limit? set GITHUB_TOKEN or run `gh auth token` and pass --token)"
            } else {
                ""
            };
            bail!("GitHub API answered {code}{hint}: {}", body.trim());
        }
        Err(e) => Err(anyhow!(e)).context("could not reach GitHub"),
    }
}

pub fn sha256_hex(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

pub fn sha256_str(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn download(url: &str, dest: &Path) -> Result<()> {
    if dest.exists() && dest.metadata().map(|m| m.len() > 0).unwrap_or(false) {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = dest.with_extension("part");
    let resp = ureq::get(url)
        .set("User-Agent", USER_AGENT)
        .timeout(std::time::Duration::from_secs(600))
        .call()
        .map_err(|e| anyhow!("download failed: {e}"))?;
    let mut reader = resp.into_reader();
    let mut out = fs::File::create(&tmp)?;
    std::io::copy(&mut reader, &mut out)?;
    drop(out);
    fs::rename(&tmp, dest)?;
    Ok(())
}

pub fn expected_sha256(sums_path: &Path, asset: &str) -> Result<String> {
    let text = fs::read_to_string(sums_path)?;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(hash), Some(name)) = (parts.next(), parts.next()) {
            let name = name.trim_start_matches('*');
            if name == asset && hash.len() == 64 {
                return Ok(hash.to_ascii_lowercase());
            }
        }
    }
    bail!("SHA256SUMS.txt has no entry for {asset}")
}

fn safe_join(dest: &Path, rel: &Path) -> Result<PathBuf> {
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::Prefix(_)
            )
        })
    {
        bail!(
            "archive entry escapes the toolchain directory: {}",
            rel.display()
        );
    }
    Ok(dest.join(rel))
}

fn extract_zip(archive: &Path, dest: &Path) -> Result<()> {
    let file = fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        // `enclosed_name` already rejects traversal; keep the belt-and-braces check.
        let out = safe_join(dest, &rel)?;
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut f = fs::File::create(&out)?;
            std::io::copy(&mut entry, &mut f)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Some(mode) = entry.unix_mode() {
                    fs::set_permissions(&out, fs::Permissions::from_mode(mode))?;
                }
            }
        }
    }
    Ok(())
}

fn extract_tar_gz(archive: &Path, dest: &Path) -> Result<()> {
    let file = fs::File::open(archive)?;
    let gz = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(gz);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let rel = entry.path()?.into_owned();
        let out = safe_join(dest, &rel)?;
        if entry.header().entry_type().is_dir() {
            fs::create_dir_all(&out)?;
        } else if entry.header().entry_type().is_file() {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            entry.unpack(&out)?;
        }
        // Symlinks and special files are skipped: nothing we run needs them.
    }
    Ok(())
}

fn find_bin(dir: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "blood.exe" } else { "blood" };
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(rd) = fs::read_dir(&cur) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().and_then(|n| n.to_str()) == Some(name) {
                return Some(p);
            }
        }
    }
    None
}

/// Install a release's archive for this host. Idempotent.
pub fn install(root: &Path, release: &Release) -> Result<Toolchain> {
    let version = release.tag_name.trim_start_matches('v');
    let asset_name = host_asset(version)?;
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == asset_name)
        .ok_or_else(|| {
            anyhow!(
                "release {} has no asset {asset_name} (assets: {})",
                release.tag_name,
                release
                    .assets
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;

    let tc_dir = root.join("toolchains").join(format!("v{version}"));
    let meta_path = tc_dir.join("toolchain.json");
    if let (Ok(meta), Some(_bin)) = (fs::read(&meta_path), find_bin(&tc_dir))
        && let Ok(tc) = serde_json::from_slice::<Toolchain>(&meta)
    {
        return Ok(tc);
    }

    // Download archive + checksums.
    let downloads = root.join("downloads");
    let archive = downloads.join(&asset_name);
    download(&asset.browser_download_url, &archive)?;

    let sums = downloads.join("SHA256SUMS.txt");
    let sums_asset = release
        .assets
        .iter()
        .find(|a| a.name == "SHA256SUMS.txt")
        .ok_or_else(|| anyhow!("release {} has no SHA256SUMS.txt", release.tag_name))?;
    let _ = fs::remove_file(&sums);
    download(&sums_asset.browser_download_url, &sums)?;

    let want = expected_sha256(&sums, &asset_name)?;
    let got = sha256_hex(&archive)?;
    if got != want {
        let _ = fs::remove_file(&archive);
        bail!("sha256 mismatch for {asset_name}: expected {want}, got {got}");
    }

    let staging = root.join("toolchains").join(format!(".staging-v{version}"));
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;
    let extract_result = if asset_name.ends_with(".zip") {
        extract_zip(&archive, &staging)
    } else {
        extract_tar_gz(&archive, &staging)
    };
    extract_result.with_context(|| format!("extracting {asset_name}"))?;

    if tc_dir.exists() {
        fs::remove_dir_all(&tc_dir)?;
    }
    fs::create_dir_all(tc_dir.parent().unwrap())?;
    fs::rename(&staging, &tc_dir)?;

    let bin = find_bin(&tc_dir)
        .ok_or_else(|| anyhow!("archive {asset_name} did not contain the blood binary"))?;
    let rel_bin = bin
        .strip_prefix(&tc_dir)
        .unwrap_or(&bin)
        .to_string_lossy()
        .replace('\\', "/");

    let tc = Toolchain {
        version: version.to_string(),
        tag: release.tag_name.clone(),
        commit: release.target_commitish.clone(),
        published_at: release.published_at.clone(),
        asset: asset_name,
        sha256: want,
        bin: rel_bin,
    };
    fs::write(&meta_path, serde_json::to_vec_pretty(&tc)?)?;
    fs::write(
        root.join("current.json"),
        serde_json::to_vec_pretty(&Current {
            version: version.to_string(),
        })?,
    )?;
    Ok(tc)
}

pub fn set_current(root: &Path, version: &str) -> Result<()> {
    fs::write(
        root.join("current.json"),
        serde_json::to_vec_pretty(&Current {
            version: version.to_string(),
        })?,
    )?;
    Ok(())
}

pub fn current_toolchain(root: &Path) -> Result<Toolchain> {
    let cur: Current = serde_json::from_slice(
        &fs::read(root.join("current.json"))
            .context("no Blood toolchain installed yet: run `blood-anything update`")?,
    )?;
    let dir = root.join("toolchains").join(format!("v{}", cur.version));
    let tc: Toolchain = serde_json::from_slice(&fs::read(dir.join("toolchain.json"))?)?;
    Ok(tc)
}

pub fn blood_bin(root: &Path, tc: &Toolchain) -> PathBuf {
    root.join("toolchains")
        .join(format!("v{}", tc.version))
        .join(&tc.bin)
}

pub mod probe;
pub mod runner;
