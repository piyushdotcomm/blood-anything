<div align="center">

<img src="docs/assets/logo.svg" alt="blood-anything" width="360">

**Port code to Blood with your coding agent, and prove the port still behaves the same.**

[Website](https://piyushdotcomm.github.io/blood-anything/) · [Guide](docs/guide/README.md) · [Commands](docs/guide/commands.md) · [Examples](examples/README.md) · [Benchmarks](benchmarks/RESULTS.md) · [Agent skill](skills/blood-anything/SKILL.md)

</div>

> [!WARNING]
> **Blood is early pre-alpha and changes often, with no backward compatibility before 1.0.** Blood-Anything pins the compiler in every port and carries it across releases with Blood's own migrations, so a port always runs under the compiler it was proven against.

Blood-Anything turns "port it to Blood" into a loop an agent can finish and a reviewer can check. It records what the original code does, scaffolds the Blood port and its replay tests, and calls the port done only when every recorded case and a batch of fresh held-out inputs match.

- **Recorded behavior is the specification.** Recorded cases and their seal live in `blood-port/`. The agent edits one file, `blood-port/src/port.blood`, until the replay matches.
- **Twelve source languages.** TypeScript/JavaScript, Python, Rust, Java, C, Go, Ruby, PHP, C#, Kotlin, PowerShell and Swift share one type model, input generator, Blood code generator and gate.
- **A gate that catches shortcuts.** A port passes only when the original is unchanged, the recording seal is intact, no recorded value is hard-coded, the port is pure, `blood check` and `blood lint` are clean, every recorded case matches and fresh held-out inputs match too.
- **Exact known-diff waivers.** A waiver binds one recorded case and one exact port output, with a written reason. Change the wrong output and the case fails again; waivers never cover held-out inputs.
- **Whole-app front door.** `app record`, `app replay`, `app front-door`, `app wire`, `app lift` and `app drift` move a whole CLI to a Blood binary one command at a time, prove the lift with the original hidden, and keep every intermediate step runnable.
- **Measured, not promised.** The same four workloads run in Blood and nine other languages, with wall time, peak RSS, build time and artifact size recorded in [`benchmarks/RESULTS.md`](benchmarks/RESULTS.md).

## Get started

Run these commands in a terminal from the repository root:

```sh
cargo build --release
alias blood-anything="$PWD/target/release/blood-anything"

blood-anything update
cd examples/textkit
blood-anything --root ../../.blood-anything record src/textkit.ts
# edit blood-port/src/port.blood (the agent fills in the stubs)
blood-anything --root ../../.blood-anything diff
blood-anything --root ../../.blood-anything gate
```

Or paste this prompt into your coding agent:

```text
Set up blood-anything from this repository, read its skill at skills/blood-anything/SKILL.md, and port <file> to Blood.
```

| Platform | Needs |
| --- | --- |
| Linux x86-64 | A Rust toolchain (edition 2024), clang 16+ and the toolchains of the languages you record |
| Windows 10/11 x86-64 | WSL 2 with Ubuntu for Blood and the recorders; C# recording also uses a Windows .NET SDK |
| macOS | Same as Linux; the native runner path exists, and the test suite has only been run on Linux and WSL |

`blood-anything update` downloads the latest Blood release, verifies its SHA-256, installs it and probes what the compiler accepts. On Windows it installs into WSL. `blood-anything doctor` prints the installed compiler, the dialect status and the recorders it found. `blood-anything setup` adds `.mcp.json` and the agent skill to a project, and `blood-anything mcp` serves 16 tools over stdio to any MCP client. `--root DIR` or `BLOOD_ANYTHING_HOME` picks the toolchain directory; the default is `./.blood-anything`.

## Examples

### Port a unit

`examples/textkit` ports ten TypeScript functions to Blood. `gate` runs every check, including 36 fresh held-out inputs that were never recorded:

```text
$ blood-anything --root ../../.blood-anything gate --held-out-seed 23
blood cases: 233/233 match

gate:
  [ok] source: src/textkit.ts matches the recording
  [ok] recording: 233 recorded cases intact (sha256 454b52408bc3)
  [ok] exports: 10/10 bridged functions defined in src/port.blood
  [ok] purity: src/port.blood touches no services or recording files
  [ok] literals: no recorded values hard-coded in src/port.blood
  [ok] baseline: 0 port test(s), 0 assert(s) (baseline 0 / 0; not decreased)
  [ok] stubs: every bridged function has a body
  [ok] check: blood check
  [ok] lint: ok: 0 lint findings
  [ok] cases: recorded behavior replayed against the port
  [ok] held-out: 36/36 fresh inputs matched (seed 23; replay with --held-out-seed 23)
gate passes
  verified under Blood v0.0.28 (233 cases); recorded in blood-port/port.json
```

The port is plain Blood:

```blood
pub fn slugify(text: str) -> str {
    let lower: str = std.text.lower(text.trim())
    let parts: Vec<str> = lower.split(" ")
    let kept: Vec<str> = parts.filter { word => word.len() > 0u64 }
    std.text.join(kept, "-")
}
```

### Waive one exact difference

When a difference is intentional, record it precisely instead of hiding it:

```sh
blood-anything waive case_0012 --reason "port rejects -0.0 with its own message; format() contract allows it"
blood-anything diff            # WAIVED case_0012: double(1.0) (port rejects -0.0 ...)
blood-anything gate            # [ok] waivers: 1 known diff(s) waived with reasons in blood-port/waivers.json
blood-anything gate --strict   # refuses every waived diff
blood-anything unwaive --stale # removes waivers whose case passes now
```

A waiver names one recorded case, the exact output the port produced when it was recorded, and a reason of at least 8 characters. If the port's output changes, the case fails again; once the port is fixed, the waiver holds nothing and `diff` says so. Held-out fresh inputs are never waived.

### Lift a whole CLI to pure Blood

`examples/apptext` records the `textcli` Node CLI, moves its entry point into a Blood front door, wires one gated unit to its commands, and lifts the result to a pure Blood binary:

```sh
cd examples/apptext
blood-anything --root ../../.blood-anything app record . --inputs inputs.jsonl -- node cli.mjs
blood-anything --root ../../.blood-anything app replay . --build "node cli.mjs"   # 9/9 passed
blood-anything --root ../../.blood-anything app front-door .                      # 9/9 passed, fallback rate 9/9 (100%)
blood-anything --root ../../.blood-anything app wire . --command slugify          # gate unit, write glue stub, replay
blood-anything --root ../../.blood-anything app wire . --command count --skip-gate
blood-anything --root ../../.blood-anything app wire . --command apptext --skip-gate
# implement blood-app/src/units/apptext.blood, remove the TODO(glue) line
blood-anything --root ../../.blood-anything app replay .                          # 9/9 passed, no fallback
blood-anything --root ../../.blood-anything app lift .
```

The lift refuses while glue is a stub, a unit fails a strict gate, or any case falls back. It then lifts on a copy, hides `cli.mjs` for a final replay, puts it back, commits the pure app and prints the checklist:

```text
lift checklist:
  [ok] glue: 1 unit(s) implemented, no TODO(glue) left
  [ok] gate: every wired unit passes a strict gate (no waivers)
  [ok] replay: 9/9 cases pass at 0% fallback
  [ok] original hidden: `cli.mjs` moved out of the way and put back
  [ok] pure build: rebuilt blood-app/bin/apptext without the fallback path
lift passes: apptext is a pure Blood app (audit in blood-app/lift.json)
```

## Languages

| Language | Recorder | Example | Cases |
| --- | --- | --- | ---: |
| TypeScript / JavaScript | Node 22+ (plain `.js` takes types from JSDoc) | [`examples/textkit`](examples/textkit) | 233 |
| Python | `python3` | [`examples/pytextkit`](examples/pytextkit) | 159 |
| Rust | `rustc` | [`examples/rustkit`](examples/rustkit) | 159 |
| Java | `javac` + matching `java` (JDK 21) | [`examples/javakit`](examples/javakit) | 153 |
| C | `gcc` or `clang` | [`examples/ckit`](examples/ckit) | 124 |
| Go | `go build` | [`examples/gokit`](examples/gokit) | 130 |
| Ruby | `ruby` (types from YARD tags) | [`examples/rubykit`](examples/rubykit) | 153 |
| PHP | `php` | [`examples/phpkit`](examples/phpkit) | 147 |
| C# | .NET SDK (`dotnet build`) | [`examples/csharpkit`](examples/csharpkit) | 153 |
| Kotlin | `kotlinc` + `java` | [`examples/kotlinkit`](examples/kotlinkit) | 153 |
| PowerShell | `pwsh` 7 | [`examples/pwshkit`](examples/pwshkit) | 153 |
| Swift | `swiftc` | [`examples/swiftkit`](examples/swiftkit) | 153 |

Every example passes `gate` at seed 23. The type mapping, the functions each plugin keeps in its source language and the recorder mechanics are in [docs/guide/languages.md](docs/guide/languages.md). [`examples/ms`](examples/ms) is the real `vercel/ms` package (MIT) ported with 88 recorded cases.

## Whole apps

`app` proves a CLI from the outside and moves its entry point into Blood one command at a time. Recorded cases live in `app-cases/`, the front door package lives in `blood-app/`, and each fallback to the original is counted.

| Command | What it does |
| --- | --- |
| `app record` | Records docs `$ ...` examples and `--inputs` rows, twice per case. Differing lines become `[..]` or `...` wildcards. `--fresh` gives each case a clean copy of named files or folders. `--normalize` applies `timestamps`, `uuids`, `key-order` or `NAME=REGEX`. |
| `app replay` | Replays the original, `--build "<command>"` or the Blood front door. Writes the deterministic `app-cases/replay-report.md` with the fallback rate, a distinct-differences table and the first differing line and column. `--redact` hides values, arguments and paths. |
| `app front-door` | Scaffolds `blood-app/` with `src/main.blood`, `src/original.blood` and `wiring.json`, then builds and replays at 100% fallback. Never overwrites an existing front door. |
| `app wire` | Gates the unit, copies its port, writes glue once, routes a command or the app's own name to it, rebuilds and replays. The generated glue stub returns `-1i64` to fall back while you implement it. |
| `app lift` | Refuses until every wired unit passes a strict gate, no `TODO(glue)` remains and replay has 0% fallback. Lifts on a copy with the original's files hidden, commits the pure app and writes `blood-app/lift.json`. |
| `app drift` | Replays the original and the build, and classifies each case as unchanged, a port regression, original changed (port still old) or both differ. Writes `app-cases/drift-report.md`. |

The full workflow, case format, wildcard rules and limits are in [docs/guide/whole-apps.md](docs/guide/whole-apps.md).

## Benchmarks

The same four workloads (`hello`, a 50M-iteration checked integer loop, a 100M-term float sum, and 50 passes over a 1 MB string) run in Blood and nine other languages. Each number is the median of 3 runs under `/usr/bin/time` in WSL2 Ubuntu on an i5-13450HX; every language printed the same checksums.

| Workload | Blood | C | Rust | Go | Java | C# | Node | Python | Ruby | PHP |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| hello (ms / MB RSS) | 6.1 / 1.7 | 5.0 / 1.5 | 7.2 / 2.1 | 11.0 / 2.0 | 32.9 / 39.2 | 65.7 / 23.7 | 92.7 / 58.2 | 17.8 / 9.5 | 44.0 / 19.0 | 11.5 / 19.7 |
| int loop 50M (ms) | 190.9 | 162.2 | 184.4 | 169.9 | 195.8 | 248.0 | 632.8 | 1863.6 | 1315.2 | 288.6 |
| float loop 100M (ms) | 94.3 | 97.3 | 97.5 | 103.5 | 506.4 | 160.4 | 192.7 | 5386.6 | 4016.6 | 1920.0 |
| string scan, 50 MB (ms) | 21.3 | 15.4 | 23.6 | 27.1 | 77.8 | 92.1 | 234.0 | 570.8 | 1216.1 | 478.4 |
| build, warm (s) | 0.17 | 0.21 | 2.81 | 0.13 | 0.45 | 1.42 | n/a | n/a | n/a | n/a |
| artifact size | 130 KB | 14 KB | 369 KB | 1.56 MB | 1.6 KB + JVM | 5 KB + .NET | script + Node | script + Python | script + Ruby | script + PHP |

Blood runs in the same band as C, Rust and Go on the integer and float loops (within about 20%, and fastest on the float loop inside noise), uses about 1.7 MB of RSS and ships a 130 KB binary. C is still faster on the raw integer and string loops and nine times smaller, and dynamic languages keep their ecosystems. Full tables, history and the runner are in [`benchmarks/`](benchmarks/).

## Repository

| Directory | Contents |
| --- | --- |
| [`src/`](src/) | The `blood-anything` binary by concern: `unit/` (type model, guards, port generator, gate, record, report, analyze, bench, selftest), `languages/` (12 source plugins), `toolchain/` (installer, runner, dialect probe), `app/` (whole-app record, replay, front door), `mcp.rs` and `main.rs` |
| [`tests/loop.rs`](tests/loop.rs) | 9 end-to-end tests: unit loops for all twelve languages, `vercel/ms`, `--from-tests`, and the whole-app front door |
| [`examples/`](examples/README.md) | 14 runnable ports, each with its recording, sealed cases, port and gate state |
| [`website/`](website/README.md) | The site at [piyushdotcomm.github.io/blood-anything](https://piyushdotcomm.github.io/blood-anything/), generated in Blood with blood-web: a centered stamped hero whose period is a live 3D drop over a WebGL ink field, an instrument shelf, the live gate island inside the proof loop, Tier 1 tabs and copy buttons, Tier 0 guide pages |
| [`benchmarks/`](benchmarks/) | Sources for ten languages, `run.py`, `RESULTS.md` and `HISTORY.md` |
| [`docs/guide/`](docs/guide/README.md) | Unit ports, whole apps, command reference and language notes |
| [`skills/blood-anything/`](skills/blood-anything/SKILL.md) | Instructions an agent loads to run the loop |

## Limits

- Unit ports cover pure functions. Printed output is not captured, and recorded throws compare the message only.
- Whole-app recording covers CLIs: arguments, stdin, environment, exit code, stdout, stderr, and files written or removed. HTTP servers, `curl` examples, side-effect sinks, `flow` inputs and shadow traffic are not recorded yet.
- Swift functions with argument labels stay in Swift, and a Swift runtime trap is recorded as skipped rather than as a contract.
- Blood-Anything runs Blood through WSL on Windows. Recorded whole-app commands run on the host, so a command that only exists inside WSL needs a host-side wrapper for recording.

The longer list, per language, is in [docs/guide/languages.md](docs/guide/languages.md) and [docs/guide/whole-apps.md](docs/guide/whole-apps.md).

Blood-Anything is [MIT licensed](LICENSE).
