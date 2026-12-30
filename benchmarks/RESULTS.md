# Blood-Anything benchmarks

Generated: 2026-12-30 19:20 UTC

- Environment: `Linux 6.18.58.1-microsoft-standard-WSL2 x86_64`, CPU: 13th Gen Intel(R) Core(TM) i5-13450HX
- Blood: blood 0.0.28 (#de7e0ab5, store vintage #b6a0044a)
- C: gcc (Ubuntu 15.2.0-16ubuntu1) 15.2.0
- Rust: rustc 1.93.1 (01f6ddf75 2026-02-11) (built from a source tarball)
- Go: go version go1.26.8 linux/amd64
- Java: openjdk version "21.0.13.1" 2026-11-17
- C#: dotnet 8.0.428
- JavaScript: node v22.22.1
- Python: Python 3.14.4
- Ruby: ruby 3.3.8 (2025-04-09 revision b200bad6cd) [x86_64-linux-gnu]
- PHP: PHP 8.5.4 (cli) (built: Dec 17 2026 12:10:49) (NTS)

## Method

Every language implements the same four modes in one program (`benchmarks/<lang>/`):

- **hello** — print `hello` (process start-up + runtime boot).
- **int** — loop 50,000,000 times: `acc = (acc * 31 + i) % 1000000007`, print `acc` (checked i64 arithmetic in Blood; release-mode i64 in the others).
- **float** — Leibniz sum over 100,000,000 terms with f64, print `int(sum * 1e6)`.
- **string** — build a 1,048,590-byte ASCII string, scan every byte for `'e'`, 50 passes (~50 MB scanned), print the count.

Each run is wrapped in `/usr/bin/time -f RSS_KB=%M` inside the same WSL2 Ubuntu environment; **median of 3 runs**, wall time from a microsecond monotonic clock. Peak RSS is the process's own maximum resident set size (JIT runtimes include their runtime; compiled binaries exclude compile time). Process start-up is included in every number. Compiled artifacts are stripped (C `-s`, Rust `-C strip=symbols`, Go `-ldflags=-s -w`; Blood as produced by `blood build`). This is a batch comparison, like `blood-anything bench`, not a microbenchmark suite.

## hello — start-up (ms) and peak RSS (MB)

| Language | Wall time (ms) | Peak RSS (MB) | Output |
| --- | ---: | ---: | --- |
| Blood | 6.1 | 1.7 | `hello` |
| C (gcc -O2) | 5.0 (0.82x Blood) | 1.5 | `hello` |
| Rust (rustc -O) | 7.2 (1.19x Blood) | 2.1 | `hello` |
| Go (go build) | 11.0 (1.81x Blood) | 2.0 | `hello` |
| Java 21 | 32.9 (5.42x Blood) | 39.2 | `hello` |
| C# (.NET 8) | 65.7 (10.82x Blood) | 23.7 | `hello` |
| JavaScript (Node 22) | 92.7 (15.26x Blood) | 58.2 | `hello` |
| Python 3.14 | 17.8 (2.93x Blood) | 9.5 | `hello` |
| Ruby 3.3 | 44.0 (7.25x Blood) | 19.0 | `hello` |
| PHP 8.5 | 11.5 (1.89x Blood) | 19.7 | `hello` |

## int loop — 50M checked i64 iterations

| Language | Wall time (ms) | Peak RSS (MB) | Output |
| --- | ---: | ---: | --- |
| Blood | 190.9 | 1.7 | `791590881` |
| C (gcc -O2) | 162.2 (0.85x Blood) | 1.6 | `791590881` |
| Rust (rustc -O) | 184.4 (0.97x Blood) | 2.1 | `791590881` |
| Go (go build) | 169.9 (0.89x Blood) | 1.9 | `791590881` |
| Java 21 | 195.8 (1.03x Blood) | 39.7 | `791590881` |
| C# (.NET 8) | 248.0 (1.30x Blood) | 24.1 | `791590881` |
| JavaScript (Node 22) | 632.8 (3.31x Blood) | 65.8 | `791590881` |
| Python 3.14 | 1863.6 (9.76x Blood) | 9.6 | `791590881` |
| Ruby 3.3 | 1315.2 (6.89x Blood) | 19.1 | `791590881` |
| PHP 8.5 | 288.6 (1.51x Blood) | 19.6 | `791590881` |

## float loop — 100M f64 terms

| Language | Wall time (ms) | Peak RSS (MB) | Output |
| --- | ---: | ---: | --- |
| Blood | 94.3 | 1.7 | `785398` |
| C (gcc -O2) | 97.3 (1.03x Blood) | 1.6 | `785398` |
| Rust (rustc -O) | 97.5 (1.03x Blood) | 2.1 | `785398` |
| Go (go build) | 103.5 (1.10x Blood) | 2.0 | `785398` |
| Java 21 | 506.4 (5.37x Blood) | 39.8 | `785398` |
| C# (.NET 8) | 160.4 (1.70x Blood) | 24.1 | `785398` |
| JavaScript (Node 22) | 192.7 (2.04x Blood) | 65.7 | `785398` |
| Python 3.14 | 5386.6 (57.09x Blood) | 9.8 | `785398` |
| Ruby 3.3 | 4016.6 (42.57x Blood) | 19.2 | `785398` |
| PHP 8.5 | 1920.0 (20.35x Blood) | 19.7 | `785398` |

## string scan — 50 passes over ~1 MB

| Language | Wall time (ms) | Peak RSS (MB) | Output |
| --- | ---: | ---: | --- |
| Blood | 21.3 | 2.7 | `3495300` |
| C (gcc -O2) | 15.4 (0.72x Blood) | 2.2 | `3495300` |
| Rust (rustc -O) | 23.6 (1.11x Blood) | 3.0 | `3495300` |
| Go (go build) | 27.1 (1.27x Blood) | 3.0 | `3495300` |
| Java 21 | 77.8 (3.66x Blood) | 42.6 | `3495300` |
| C# (.NET 8) | 92.1 (4.33x Blood) | 29.1 | `3495300` |
| JavaScript (Node 22) | 234.0 (11.00x Blood) | 65.5 | `3495300` |
| Python 3.14 | 570.8 (26.84x Blood) | 10.5 | `3495300` |
| Ruby 3.3 | 1216.1 (57.19x Blood) | 19.9 | `3495300` |
| PHP 8.5 | 478.4 (22.50x Blood) | 20.7 | `3495300` |

## Build time and size

| Build | Wall time (s) | OK |
| --- | ---: | --- |
| Blood (blood build) | 0.17 | yes |
| C (gcc -O2 -s) | 0.21 | yes |
| Rust (rustc -O, symbols stripped) | 2.81 | yes |
| Go (go build -ldflags=-s -w) | 0.13 | yes |
| Java (javac) | 0.45 | yes |
| C# (dotnet build -c Release) | 1.42 | yes |

| Implementation | Artifact | Size |
| --- | --- | ---: |
| Blood | executable | 129.6 KB |
| C | executable | 14.1 KB |
| Rust | executable | 368.8 KB |
| Go | executable | 1556.2 KB |
| Java | Bench.class (needs a JVM) | 1.6 KB |
| C# | bench.dll (needs .NET runtime) | 5.0 KB |
| JavaScript | source script (needs interpreter) | 0.9 KB |
| Python | source script (needs interpreter) | 0.9 KB |
| Ruby | source script (needs interpreter) | 0.8 KB |
| PHP | source script (needs interpreter) | 1.1 KB |

Notes: build times are single runs on a warm compiler cache (Blood's store was already warm). Java/C# build times are compile-only; their runtime (JVM / .NET) is an extra ~100–300 MB install. Interpreter runtimes (Node, Python, Ruby, PHP) are 20–120 MB installs.

