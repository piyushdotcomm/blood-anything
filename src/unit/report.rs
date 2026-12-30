//! `blood-anything report`: writes `blood-port/REPORT.md` and prints a summary
//! of the port's state.

use std::fs;
use std::path::Path;

use anyhow::Result;

use crate::unit::bloodport::{self, SourceStatus};
use crate::unit::checks::{self, RecordingState};
use crate::unit::record;

/// `2026-12-30 12:34:56 UTC` from unix seconds (no external crates).
pub fn fmt_time(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let secs = unix % 86_400;
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{d:02} {h:02}:{m:02}:{s:02} UTC")
}

fn mark(ok: bool) -> &'static str {
    if ok { "ok" } else { "FAIL" }
}

pub fn run(root: &Path, project: &Path) -> Result<()> {
    let manifest = bloodport::read_manifest(project)?;
    let cases = record::read_cases(project)?;
    let dir = record::port_dir(project);
    let port = fs::read_to_string(dir.join("src/port.blood")).unwrap_or_default();
    let original = fs::read_to_string(project.join(&manifest.unit)).unwrap_or_default();
    let pin = bloodport::read_pin(&dir);
    let installed = crate::toolchain::current_toolchain(root)
        .ok()
        .map(|tc| tc.version);
    let recording = checks::verify_recording(project, &manifest);
    let guard = checks::guard(&manifest, &port, &original, &cases);
    let source = bloodport::source_status(project, &manifest).ok();

    let pin_text = match (&pin, &installed) {
        (Some(p), Some(i)) if p == i => format!("Blood v{p} (installed v{i}, matches)"),
        (Some(p), Some(i)) => {
            format!("Blood v{p} (installed v{i} — mismatch: run `blood-anything migrate`)")
        }
        (Some(p), None) => format!("Blood v{p} (no toolchain installed here)"),
        _ => "unpinned (re-run `blood-anything record`)".to_string(),
    };
    let source_text = match source {
        Some(SourceStatus::Fresh) => "unchanged since recording".to_string(),
        Some(SourceStatus::Drifted) => {
            "CHANGED since recording — re-run `blood-anything record`".to_string()
        }
        Some(SourceStatus::Missing) => "missing".to_string(),
        _ => "no hash recorded".to_string(),
    };
    let recording_text = match &recording {
        RecordingState::Intact {
            cases,
            total,
            sha256,
        } => {
            let appended = if total > cases {
                format!(" ({} appended)", total - cases)
            } else {
                String::new()
            };
            format!(
                "{cases} recorded cases intact{appended}, sha256 `{}`",
                &sha256[..16]
            )
        }
        RecordingState::Unsealed => "unsealed (re-run `blood-anything record`)".to_string(),
        RecordingState::Tampered(why) => format!("TAMPERED: {why}"),
    };
    let waivers = bloodport::read_waivers(project)?;
    let verified_text = match &manifest.verified {
        Some(v) => {
            let waived = if v.waived > 0 {
                format!(", {} waived known diff(s)", v.waived)
            } else {
                String::new()
            };
            format!(
                "Blood v{}, {} cases{}, {}",
                v.blood_version,
                v.cases,
                waived,
                fmt_time(v.at)
            )
        }
        None => "not yet (run `blood-anything gate`)".to_string(),
    };
    let guards_text = format!(
        "exports {} · purity {} · literals {} · baseline {}",
        mark(guard.exports_ok()),
        mark(guard.purity_ok()),
        mark(guard.literals_ok()),
        match &manifest.baseline {
            Some(b) =>
                mark(guard.port_tests >= b.port_tests && guard.port_asserts >= b.port_asserts),
            None => "no baseline",
        }
    );

    let mut md = String::new();
    md.push_str(&format!(
        "# Blood-Anything port report: {}\n\n",
        manifest.package
    ));
    md.push_str("| Field | Value |\n| --- | --- |\n");
    md.push_str(&format!(
        "| Unit | `{}` ({}) |\n| Port | `blood-port/src/port.blood` |\n",
        manifest.unit,
        manifest.language.label()
    ));
    md.push_str(&format!("| Compiler pin | {pin_text} |\n"));
    md.push_str(&format!("| Source | {source_text} |\n"));
    md.push_str(&format!("| Recording | {recording_text} |\n"));
    md.push_str(&format!("| Verified | {verified_text} |\n"));
    md.push_str(&format!(
        "| Waivers | {} known-diff waiver(s) recorded |\n",
        waivers.len()
    ));
    md.push_str(&format!("| Guards | {guards_text} |\n"));
    md.push_str(&format!(
        "| Port tests | {} test(s), {} assert(s) |\n\n",
        guard.port_tests, guard.port_asserts
    ));

    md.push_str(
        "## Functions\n\n| Function | Signature | Cases | Throws |\n| --- | --- | ---: | ---: |\n",
    );
    for f in &manifest.functions {
        let total = cases.iter().filter(|c| c.func == f.name).count();
        let threw = cases
            .iter()
            .filter(|c| c.func == f.name && matches!(c.outcome, record::Outcome::Throw { .. }))
            .count();
        let signature = format!(
            "{}({}){}",
            f.name,
            f.params
                .iter()
                .map(|p| format!("{}: {}", p.name, p.ty.blood()))
                .collect::<Vec<_>>()
                .join(", "),
            f.ret
                .as_ref()
                .map(|t| format!(" -> {}", t.blood()))
                .unwrap_or_default()
        );
        md.push_str(&format!(
            "| `{}` | `{signature}` | {total} | {threw} |\n",
            f.name
        ));
    }

    if !waivers.is_empty() {
        md.push_str(
            "\n## Known-diff waivers\n\nEach waiver covers one exact recorded case and one exact port difference; a different wrong output, and every held-out fresh input, still fails.\n\n| Function | Arguments | Known port difference | Reason | Recorded |\n| --- | --- | --- | --- | --- |\n",
        );
        for w in &waivers {
            let args = serde_json::to_string(&w.args)
                .unwrap_or_default()
                .replace('|', "\\|");
            let reason = w.reason.replace('|', "\\|");
            md.push_str(&format!(
                "| `{}` | `{}` | `{}` | {} | {} |\n",
                w.func,
                args,
                w.port_diff,
                reason,
                fmt_time(w.at)
            ));
        }
    }

    let path = dir.join("REPORT.md");
    fs::write(&path, md)?;
    println!("report: {}", path.display());
    println!(
        "  {} ({}): {} function(s), {} case(s)",
        manifest.package,
        manifest.language.label(),
        manifest.functions.len(),
        cases.len()
    );
    println!("  pin: {} | source: {}", pin_text, source_text);
    println!("  verified: {verified_text}");
    if !waivers.is_empty() {
        println!(
            "  waivers: {} known diff(s) recorded in blood-port/waivers.json",
            waivers.len()
        );
    }
    println!("  guards: {guards_text}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::fmt_time;

    #[test]
    fn formats_utc_time_from_unix_seconds() {
        assert_eq!(fmt_time(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(fmt_time(1_798_639_797), "2026-12-30 14:09:57 UTC");
    }
}
