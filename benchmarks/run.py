#!/usr/bin/env python3
"""Blood-Anything benchmark harness (run inside WSL: `python3 benchmarks/run.py`).

Builds every implementation, then runs four identical workloads in every
language under `/usr/bin/time -v`, taking the median of 3 runs for wall time
and peak resident set size. Writes `benchmarks/RESULTS.md`.
"""
import os
import re
import shutil
import statistics
import subprocess
import sys
import time
from datetime import datetime, timezone

ROOT = os.path.dirname(os.path.abspath(__file__))
BIN = os.path.join(ROOT, "bin")
RUNS = 3
MODES = ["hello", "int", "float", "string"]
BLOOD = "/root/.blood-anything/toolchains/v0.0.28/blood"
DOTNET = "/root/.dotnet/dotnet"


def env_with_dotnet():
    env = dict(os.environ)
    env["PATH"] = "/root/.dotnet:" + env.get("PATH", "")
    env["DOTNET_ROOT"] = "/root/.dotnet"
    env["DOTNET_CLI_TELEMETRY_OPTOUT"] = "1"
    env["DOTNET_NOLOGO"] = "1"
    return env


ENV = env_with_dotnet()


def run(cmd, cwd=None, capture=True, timeout=600):
    return subprocess.run(
        cmd,
        cwd=cwd,
        env=ENV,
        stdout=subprocess.PIPE if capture else None,
        stderr=subprocess.PIPE if capture else None,
        text=True,
        timeout=timeout,
    )


def build_all():
    os.makedirs(BIN, exist_ok=True)
    os.makedirs(os.path.join(BIN, "java"), exist_ok=True)
    builds = []

    def timed(name, cmd, cwd=None):
        t0 = time.perf_counter()
        out = run(cmd, cwd=cwd)
        dt = time.perf_counter() - t0
        ok = out.returncode == 0
        builds.append((name, dt, ok, "" if ok else (out.stdout + out.stderr)[-800:]))
        return ok

    timed("Blood (blood build)", [BLOOD, "build", "bench_blood.main", "-o", os.path.join(BIN, "bench-blood")], cwd=os.path.join(ROOT, "blood"))
    timed("C (gcc -O2 -s)", ["gcc", "-O2", "-s", "-o", os.path.join(BIN, "bench-c"), os.path.join(ROOT, "c", "bench.c")])
    timed("Rust (rustc -O, symbols stripped)", ["rustc", "-O", "-C", "strip=symbols", "-o", os.path.join(BIN, "bench-rust"), os.path.join(ROOT, "rust", "bench.rs")])
    timed("Go (go build -ldflags=-s -w)", ["go", "build", "-ldflags=-s -w", "-o", os.path.join(BIN, "bench-go"), os.path.join(ROOT, "go", "bench.go")])
    timed("Java (javac)", ["javac", "-d", os.path.join(BIN, "java"), os.path.join(ROOT, "java", "Bench.java")])
    timed("C# (dotnet build -c Release)", [DOTNET, "build", os.path.join(ROOT, "csharp", "bench.csproj"), "-c", "Release", "-v", "q", "--nologo", "-o", os.path.join(BIN, "csharp")])
    return builds


def tools():
    return {
        "blood": ([os.path.join(BIN, "bench-blood")], "Blood", "compiled"),
        "c": ([os.path.join(BIN, "bench-c")], "C (gcc -O2)", "compiled"),
        "rust": ([os.path.join(BIN, "bench-rust")], "Rust (rustc -O)", "compiled"),
        "go": ([os.path.join(BIN, "bench-go")], "Go (go build)", "compiled"),
        "java": (["java", "-cp", os.path.join(BIN, "java"), "Bench"], "Java 21", "runtime"),
        "csharp": ([DOTNET, os.path.join(BIN, "csharp", "bench.dll")], "C# (.NET 8)", "runtime"),
        "js": (["node", os.path.join(ROOT, "js", "bench.mjs")], "JavaScript (Node 22)", "runtime"),
        "python": (["python3", os.path.join(ROOT, "python", "bench.py")], "Python 3.14", "runtime"),
        "ruby": (["ruby", os.path.join(ROOT, "ruby", "bench.rb")], "Ruby 3.3", "runtime"),
        "php": (["php", os.path.join(ROOT, "php", "bench.php")], "PHP 8.5", "runtime"),
    }


ELAPSED = re.compile(r"Elapsed \(wall clock\) time.*?:\s*([0-9:.]+)\s*$", re.M)
RSS = re.compile(r"Maximum resident set size \(kbytes\):\s*(\d+)")


def parse_time(text):
    m = ELAPSED.search(text)
    if not m:
        raise RuntimeError("no elapsed time:\n" + text[-400:])
    parts = m.group(1).split(":")
    if len(parts) == 3:
        secs = int(parts[0]) * 3600 + int(parts[1]) * 60 + float(parts[2])
    elif len(parts) == 2:
        secs = int(parts[0]) * 60 + float(parts[1])
    else:
        secs = float(parts[0])
    r = RSS.search(text)
    rss_kb = int(r.group(1)) if r else 0
    return secs, rss_kb


def measure(cmd, mode):
    # Wall time from Python's monotonic clock (microsecond resolution); peak
    # RSS from GNU time's %M (kilobytes) so the two do not share a rounding.
    full = ["/usr/bin/time", "-f", "RSS_KB=%M"] + cmd + [mode]
    t0 = time.perf_counter()
    out = run(full, timeout=300)
    wall = time.perf_counter() - t0
    if out.returncode != 0:
        raise RuntimeError("failed: %s\n%s" % (" ".join(full), out.stderr[-400:]))
    m = re.search(r"RSS_KB=(\d+)", out.stderr)
    rss_kb = int(m.group(1)) if m else 0
    return wall, rss_kb, out.stdout.strip()


def sizes():
    rows = []
    for key, label in [("bench-blood", "Blood"), ("bench-c", "C"), ("bench-rust", "Rust"), ("bench-go", "Go")]:
        p = os.path.join(BIN, key)
        if os.path.exists(p):
            rows.append((label, "executable", os.path.getsize(p)))
    jc = os.path.join(BIN, "java", "Bench.class")
    if os.path.exists(jc):
        rows.append(("Java", "Bench.class (needs a JVM)", os.path.getsize(jc)))
    cs = os.path.join(BIN, "csharp", "bench.dll")
    if os.path.exists(cs):
        rows.append(("C#", "bench.dll (needs .NET runtime)", os.path.getsize(cs)))
    for name, rel in [("JavaScript", "js/bench.mjs"), ("Python", "python/bench.py"), ("Ruby", "ruby/bench.rb"), ("PHP", "php/bench.php")]:
        p = os.path.join(ROOT, rel)
        if os.path.exists(p):
            rows.append((name, "source script (needs interpreter)", os.path.getsize(p)))
    return rows


def main():
    builds = build_all()
    ts = tools()
    results = {}  # mode -> key -> (ms, rss_mb, output)
    for mode in MODES:
        results[mode] = {}
        for key, (cmd, label, kind) in ts.items():
            if key == "blood" and not os.path.exists(os.path.join(BIN, "bench-blood")):
                continue
            if key == "c" and not os.path.exists(os.path.join(BIN, "bench-c")):
                continue
            if key == "rust" and not os.path.exists(os.path.join(BIN, "bench-rust")):
                continue
            if key == "go" and not os.path.exists(os.path.join(BIN, "bench-go")):
                continue
            if key == "java" and not os.path.exists(os.path.join(BIN, "java", "Bench.class")):
                continue
            if key == "csharp" and not os.path.exists(os.path.join(BIN, "csharp", "bench.dll")):
                continue
            try:
                runs = [measure(cmd, mode) for _ in range(RUNS)]
            except Exception as e:  # noqa: BLE001
                print("skip %s %s: %s" % (key, mode, e), file=sys.stderr)
                continue
            wall = statistics.median(r[0] for r in runs)
            rss = statistics.median(r[1] for r in runs)
            results[mode][key] = (wall * 1000.0, rss / 1024.0, runs[-1][2])

    # Versions / environment
    def first_line(cmd):
        try:
            o = run(cmd)
            t = (o.stdout or o.stderr).strip().splitlines()
            return t[0] if t else "?"
        except Exception:  # noqa: BLE001
            return "?"

    uname = run(["uname", "-srm"]).stdout.strip()
    cpu = "?"
    try:
        for line in open("/proc/cpuinfo"):
            if line.startswith("model name"):
                cpu = line.split(":", 1)[1].strip()
                break
    except OSError:
        pass
    versions = [
        ("Blood", first_line([BLOOD, "--version"])),
        ("C", first_line(["gcc", "--version"])),
        ("Rust", first_line(["rustc", "--version"])),
        ("Go", first_line(["go", "version"])),
        ("Java", first_line(["java", "-version"])),
        ("C#", "dotnet " + first_line([DOTNET, "--version"])),
        ("JavaScript", "node " + first_line(["node", "--version"])),
        ("Python", first_line(["python3", "--version"])),
        ("Ruby", first_line(["ruby", "--version"])),
        ("PHP", first_line(["php", "--version"])),
    ]
    now = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M UTC")

    md = []
    md.append("# Blood-Anything benchmarks\n")
    md.append("Generated: %s\n" % now)
    md.append("- Environment: `%s`, CPU: %s" % (uname, cpu))
    for name, ver in versions:
        md.append("- %s: %s" % (name, ver))
    md.append("")
    md.append("## Method\n")
    md.append("Every language implements the same four modes in one program (`benchmarks/<lang>/`):")
    md.append("")
    md.append("- **hello** — print `hello` (process start-up + runtime boot).")
    md.append("- **int** — loop 50,000,000 times: `acc = (acc * 31 + i) % 1000000007`, print `acc` (checked i64 arithmetic in Blood; release-mode i64 in the others).")
    md.append("- **float** — Leibniz sum over 100,000,000 terms with f64, print `int(sum * 1e6)`.")
    md.append("- **string** — build a 1,048,590-byte ASCII string, scan every byte for `'e'`, 50 passes (~50 MB scanned), print the count.")
    md.append("")
    md.append("Each run is wrapped in `/usr/bin/time -f RSS_KB=%%M` inside the same WSL2 Ubuntu environment; **median of %d runs**, wall time from a microsecond monotonic clock. Peak RSS is the process's own maximum resident set size (JIT runtimes include their runtime; compiled binaries exclude compile time). Process start-up is included in every number. Compiled artifacts are stripped (C `-s`, Rust `-C strip=symbols`, Go `-ldflags=-s -w`; Blood as produced by `blood build`). This is a batch comparison, like `blood-anything bench`, not a microbenchmark suite.\n" % RUNS)

    labels = {k: v[1] for k, v in ts.items()}
    order = ["blood", "c", "rust", "go", "java", "csharp", "js", "python", "ruby", "php"]
    for mode, title in [("hello", "hello — start-up (ms) and peak RSS (MB)"), ("int", "int loop — 50M checked i64 iterations"), ("float", "float loop — 100M f64 terms"), ("string", "string scan — 50 passes over ~1 MB")]:
        md.append("## %s\n" % title)
        md.append("| Language | Wall time (ms) | Peak RSS (MB) | Output |")
        md.append("| --- | ---: | ---: | --- |")
        base = results[mode].get("blood", (None,))[0]
        for key in order:
            if key not in results[mode]:
                continue
            ms, rss, outp = results[mode][key]
            rel = ""
            if base and key != "blood":
                rel = " (%.2fx Blood)" % (ms / base) if base > 0 else ""
            md.append("| %s | %.1f%s | %.1f | `%s` |" % (labels[key], ms, rel, rss, outp.replace("|", "\\|")[:40]))
        md.append("")

    md.append("## Build time and size\n")
    md.append("| Build | Wall time (s) | OK |")
    md.append("| --- | ---: | --- |")
    for name, dt, ok, _ in builds:
        md.append("| %s | %.2f | %s |" % (name, dt, "yes" if ok else "NO"))
    md.append("")
    md.append("| Implementation | Artifact | Size |")
    md.append("| --- | --- | ---: |")
    for label, kind, n in sizes():
        md.append("| %s | %s | %.1f KB |" % (label, kind, n / 1024.0))
    md.append("")
    md.append("Notes: build times are single runs on a warm compiler cache (Blood's store was already warm). Java/C# build times are compile-only; their runtime (JVM / .NET) is an extra ~100–300 MB install. Interpreter runtimes (Node, Python, Ruby, PHP) are 20–120 MB installs.")
    md.append("")

    out_path = os.path.join(ROOT, "RESULTS.md")
    with open(out_path, "w", encoding="utf-8") as f:
        f.write("\n".join(md) + "\n")
    print("\n".join(md))
    print("written:", out_path)


if __name__ == "__main__":
    main()
