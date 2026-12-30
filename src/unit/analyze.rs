//! `blood-anything analyze [PATH]`: a static, no-model plan of which files in
//! a repository are worth porting first: bridgeable functions vs skipped ones,
//! and risk indicators that make a port harder to check (I/O, network, time,
//! randomness, threads).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::unit::bloodport::Function;
use crate::unit::types::SourceLang;

const SKIP_DIRS: &[&str] = &[
    "target",
    "node_modules",
    ".git",
    ".blood-anything",
    "blood-port",
    "dist",
    "build",
    "__pycache__",
    ".venv",
    "venv",
];

struct UnitReport {
    path: String,
    language: &'static str,
    bridgeable: usize,
    skipped: usize,
    readiness: u32,
    status: &'static str,
    risks: Vec<&'static str>,
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) || name.starts_with('.') {
                continue;
            }
            collect(&p, out);
        } else if SourceLang::from_extension(&p).is_some() {
            out.push(p);
        }
    }
}

fn risks_for(lang: SourceLang, source: &str) -> Vec<&'static str> {
    let table: &[(&str, &[&str])] = match lang {
        SourceLang::Ts => &[
            ("prints", &["console.log", "console.error"]),
            (
                "io/net",
                &["fetch(", "fs.", "readFile", "writeFile", "http.", "axios"],
            ),
            ("time/random", &["Date.now", "new Date", "Math.random"]),
            ("async", &["async ", "Promise", "setTimeout"]),
            ("environment", &["process.env"]),
        ],
        SourceLang::Python => &[
            ("prints", &["print("]),
            ("io/net", &["open(", "requests.", "urllib", "socket."]),
            ("time/random", &["datetime.now", "time.time", "random."]),
            ("async", &["async def", "asyncio"]),
            ("environment", &["os.environ"]),
        ],
        SourceLang::Rust => &[
            ("prints", &["println!", "eprintln!", "dbg!"]),
            ("io/net", &["std::fs", "std::net", "File::", "TcpStream"]),
            ("time/random", &["std::time", "SystemTime", "rand::"]),
            ("async", &["async fn", ".await"]),
            ("environment", &["std::env"]),
        ],
        SourceLang::Java => &[
            ("prints", &["System.out", "System.err"]),
            ("io/net", &["java.io", "java.nio", "java.net", "Files."]),
            (
                "time/random",
                &["System.currentTimeMillis", "System.nanoTime", "new Random"],
            ),
            (
                "threads",
                &["new Thread", "ExecutorService", "synchronized"],
            ),
        ],
        SourceLang::C => &[
            ("prints", &["printf(", "fprintf(", "puts("]),
            ("io/files", &["fopen(", "fread(", "fwrite("]),
            ("memory", &["malloc(", "calloc(", "free("]),
            ("time/random", &["time(", "rand(", "srand("]),
            ("threads", &["pthread_", "std::thread"]),
        ],
        SourceLang::Go => &[
            ("prints", &["fmt.Print", "fmt.Fprint", "log."]),
            (
                "io/net",
                &["os.Open", "os.ReadFile", "os.WriteFile", "net.", "http."],
            ),
            ("time/random", &["time.Now", "rand."]),
            ("concurrency", &["go func", "sync.", "chan "]),
            ("environment", &["os.Getenv", "os.LookupEnv"]),
        ],
        SourceLang::Ruby => &[
            ("prints", &["puts ", "puts(", "print(", "p "]),
            ("io/net", &["File.", "IO.", "Net::HTTP", "open("]),
            ("time/random", &["Time.now", "rand(", "Random."]),
            ("threads", &["Thread.new", "Mutex"]),
            ("environment", &["ENV["]),
        ],
        SourceLang::Php => &[
            ("prints", &["echo ", "print("]),
            (
                "io/net",
                &["file_get_contents", "fopen(", "curl_", "mysqli"],
            ),
            (
                "time/random",
                &["time(", "date(", "rand(", "mt_rand(", "random_int("],
            ),
            ("environment", &["getenv(", "$_ENV", "$_SERVER"]),
        ],
        SourceLang::Csharp => &[
            ("prints", &["Console.Write"]),
            (
                "io/net",
                &["System.IO", "File.", "HttpClient", "Directory."],
            ),
            (
                "time/random",
                &[
                    "DateTime.Now",
                    "DateTime.UtcNow",
                    "Guid.NewGuid",
                    "new Random",
                ],
            ),
            ("async", &["async ", "Task."]),
            ("environment", &["Environment.GetEnvironmentVariable"]),
        ],
        SourceLang::Kotlin => &[
            ("prints", &["println(", "print(", "System.out"]),
            (
                "io/net",
                &["java.io", "java.nio", "java.net", "File(", "Files."],
            ),
            (
                "time/random",
                &["System.currentTimeMillis", "System.nanoTime", "Random("],
            ),
            (
                "threads",
                &["Thread(", "Executor", "synchronized", "coroutine"],
            ),
            ("environment", &["System.getenv"]),
        ],
        SourceLang::Powershell => &[
            ("prints", &["Write-Host", "Write-Output", "Write-Error"]),
            (
                "io/net",
                &[
                    "Get-Content",
                    "Set-Content",
                    "Invoke-WebRequest",
                    "Invoke-RestMethod",
                    "New-Object Net",
                ],
            ),
            ("time/random", &["Get-Date", "Get-Random"]),
            (
                "process",
                &["Start-Process", "& ", "Invoke-Expression", "iex "],
            ),
            ("environment", &["$env:", "Get-ChildItem Env:"]),
        ],
        SourceLang::Swift => &[
            ("prints", &["print(", "debugPrint(", "dump("]),
            (
                "io/net",
                &["FileManager", "URLSession", "Data(contentsOf", "FileHandle"],
            ),
            ("time/random", &["Date()", "DispatchQueue", "Int.random"]),
            (
                "traps",
                &["fatalError(", "precondition(", "assert(", "try!", "as!"],
            ),
            ("environment", &["ProcessInfo.processInfo.environment"]),
        ],
    };
    let mut out = Vec::new();
    for (label, needles) in table {
        if needles.iter().any(|n| source.contains(n)) {
            out.push(*label);
        }
    }
    out
}

pub fn run(root: &Path, target: &Path) -> Result<()> {
    let target = target
        .canonicalize()
        .unwrap_or_else(|_| target.to_path_buf());
    let mut files = Vec::new();
    if target.is_file() {
        if SourceLang::from_extension(&target).is_some() {
            files.push(target.clone());
        }
    } else {
        collect(&target, &mut files);
    }
    files.sort();

    let scratch =
        std::env::temp_dir().join(format!("blood-anything analyze {}", std::process::id()));
    let _ = fs::create_dir_all(&scratch);
    let base = if target.is_file() {
        target
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| target.clone())
    } else {
        target.clone()
    };
    let mut units: Vec<UnitReport> = Vec::new();
    for file in &files {
        let Some(lang) = SourceLang::from_extension(file) else {
            continue;
        };
        let Ok(source) = fs::read_to_string(file) else {
            continue;
        };
        let rel = file
            .strip_prefix(&base)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| file.to_string_lossy().replace('\\', "/"));
        let parsed: Result<(Vec<Function>, usize), String> = match lang {
            SourceLang::Ts => {
                let r = crate::languages::ts::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::Rust => {
                let r = crate::languages::rust::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::Java => {
                let r = crate::languages::java::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::C => {
                let r = crate::languages::c::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::Go => {
                let r = crate::languages::go::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::Ruby => {
                let r = crate::languages::ruby::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::Php => {
                let r = crate::languages::php::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::Csharp => {
                let r = crate::languages::csharp::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::Kotlin => {
                let r = crate::languages::kotlin::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::Powershell => {
                let r = crate::languages::powershell::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::Swift => {
                let r = crate::languages::swift::parse_functions(&source);
                Ok((r.functions, r.skipped.len()))
            }
            SourceLang::Python => match crate::toolchain::runner::python_host(root) {
                Some(host) => {
                    match crate::languages::python::parse_functions(&scratch, file, &host) {
                        Ok((f, s)) => Ok((f, s.len())),
                        Err(e) => Err(format!("Python parse failed: {e}")),
                    }
                }
                None => Err("python3 is not available here".to_string()),
            },
        };
        let (bridgeable, skipped) = match parsed {
            Ok((f, s)) => (f.len(), s),
            Err(_) => (0, 0),
        };
        let risks = risks_for(lang, &source);
        let readiness = if bridgeable == 0 {
            0
        } else {
            100u32.saturating_sub(15 * risks.len() as u32)
        };
        let status = if bridgeable == 0 {
            "skip"
        } else if risks.is_empty() {
            "ready"
        } else {
            "caution"
        };
        units.push(UnitReport {
            path: rel,
            language: lang.label(),
            bridgeable,
            skipped,
            readiness,
            status,
            risks,
        });
    }
    let _ = fs::remove_dir_all(&scratch);

    units.sort_by(|a, b| {
        b.bridgeable
            .cmp(&a.bridgeable)
            .then(a.risks.len().cmp(&b.risks.len()))
            .then(a.path.cmp(&b.path))
    });

    println!(
        "analyze: {} candidate file(s) under {}",
        units.len(),
        target.display()
    );
    if units.is_empty() {
        println!(
            "  no supported source files found (.ts/.js/.py/.rs/.java/.c/.go/.rb/.php/.cs/.kt/.ps1/.swift)"
        );
        return Ok(());
    }
    println!(
        "{:<3} {:<36} {:<22} {:>4} {:>8} {:>10} {:<8} risks",
        "#", "unit", "language", "fns", "skipped", "readiness", "status"
    );
    for (i, u) in units.iter().enumerate() {
        println!(
            "{:<3} {:<36} {:<22} {:>4} {:>8} {:>10} {:<8} {}",
            i + 1,
            u.path,
            u.language,
            u.bridgeable,
            u.skipped,
            u.readiness,
            u.status,
            if u.risks.is_empty() {
                "-".to_string()
            } else {
                u.risks.join(", ")
            }
        );
    }
    if let Some(top) = units.iter().find(|u| u.bridgeable > 0) {
        println!(
            "\nstart here: {} ({} bridgeable function(s), {} skipped, status {})",
            top.path, top.bridgeable, top.skipped, top.status
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risk_indicators_are_detected_per_language() {
        assert!(
            risks_for(
                SourceLang::Ts,
                "console.log('x'); fetch(u); async function f() {}"
            )
            .contains(&"prints")
        );
        assert!(
            risks_for(
                SourceLang::Ts,
                "console.log('x'); fetch(u); async function f() {}"
            )
            .contains(&"async")
        );
        assert!(
            risks_for(SourceLang::Rust, "pub fn f() { println!(\"hi\"); }").contains(&"prints")
        );
        assert!(
            risks_for(SourceLang::C, "int main(){ printf(\"x\"); return 0; }").contains(&"prints")
        );
        assert!(risks_for(SourceLang::Python, "def f():\n    print(1)").contains(&"prints"));
        assert!(risks_for(SourceLang::Java, "System.out.println(1);").contains(&"prints"));
        assert!(
            risks_for(
                SourceLang::Ts,
                "export function add(a: number, b: number): number { return a + b; }"
            )
            .is_empty()
        );
    }
}
