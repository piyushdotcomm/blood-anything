# Blood-Anything

**Port code to Blood with your coding agent, and prove the port still behaves the same.**

The record → diff → migrate → gate model, pointed at Blood: record what the original program does,
let the coding agent write the Blood, replay every recorded case against the port, and call it done
only when every case matches. Blood is pre-alpha and ships several releases a day, so Blood-Anything
re-learns the compiler on every update instead of trusting brittle templates.

## Quick start

```sh
cargo build --release
alias blood-anything=.../target/release/blood-anything
blood-anything update                      # latest Blood release -> verified, installed, dialect probed
cd examples/textkit
blood-anything --root ../../.blood-anything record src/textkit.ts   # 233 cases, scaffolds blood-port/
$EDITOR blood-port/src/port.blood     # the agent fills in the stubs
blood-anything --root ../../.blood-anything diff                     # replay every case
blood-anything --root ../../.blood-anything gate                     # definition of done
```

Try it yourself: `examples/textkit/blood-port/src/port.blood` is a working port of
`examples/textkit/src/textkit.ts` (10 functions, 233 cases, gate passes), and the same toolkit is
portable from every supported language — all twelve pass `gate`:

| Example | Source language | Functions / cases | Notes |
| --- | --- | --- | --- |
| `examples/textkit` | TypeScript | 10 / 233 | structs, enums, optionals, throws |
| `examples/pytextkit` | Python | 7 / 159 | hints, `Optional`, throws; `--from-tests` captures test calls |
| `examples/rustkit` | Rust | 7 / 159 | panics recorded as exceptions |
| `examples/javakit` | Java 21 | 6 / 153 | `Exception`s recorded as exceptions |
| `examples/ckit` | C | 4 / 124 | no exceptions; return values only |
| `examples/gokit` | Go | 6 / 130 | slices, `fmt`-free; driver compiled with `go build` |
| `examples/rubykit` | Ruby | 6 / 153 | types from YARD tags |
| `examples/phpkit` | PHP | 6 / 147 | native scalar types |
| `examples/csharpkit` | C# | 6 / 153 | .NET SDK, reflection driver |
| `examples/kotlinkit` | Kotlin | 6 / 153 | `kotlinc` compiles unit + reflective JVM driver |
| `examples/pwshkit` | PowerShell | 6 / 153 | `pwsh` 7 dot-sources the unit; `# @return [type]` |
| `examples/swiftkit` | Swift | 6 / 153 | `swiftc` driver; `JSONDecoder`; runtime traps recorded as skipped |
| `examples/ms` | TypeScript (real code) | 2 / 88 | `vercel/ms` vendored verbatim (MIT) |
| `examples/apptext` | Whole CLI app | 1 unit + 9 app cases | textlib unit + `textcli` front door, wired and lifted to pure Blood |

**Real code:** `examples/ms` is `vercel/ms` (`src/index.ts` vendored verbatim, MIT) ported to Blood:
`parse` (18 cases incl. unit strings like `"2 days"`, `"1.5h"`, `"-3m"` supplied with `--inputs
examples/ms/inputs.json`) and `format` (70 cases with short/long and optional `Options`). 88/88
recorded cases and fresh held-out inputs pass (seeds 1–10 and 23 tested), and the port derives the unit
constants (`s = 1000; m = s * 60; …`) the way the original does — the `literals` guard rejects
spelling out `31557600000` etc.

`record --fn name` records one function at a time; `record --inputs rows.json` merges your own
`{"fn": "...", "args": [...]}` rows with the generated inputs; `record file.py --from-tests --
<test command>` runs the project's own Python tests under an import hook that captures the calls
they make (4 calls captured from a unittest run in the e2e test, merged into 163 cases); plain `.js`
units take their types from JSDoc (`@param {string} name`, `@returns {number}`). Functions
Blood-Anything will not bridge yet are listed with the reason.

## Whole-app front door (`app record / replay / front-door / wire / lift`)

`app` ports a whole CLI one command at a time, keeping the app runnable at every step. The original
is proven from the outside; the front door is a real Blood package in `blood-app/`; recorded cases
live beside it in `app-cases/`.

```sh
cd examples/apptext
blood-anything --root ../../.blood-anything app record . --inputs inputs.jsonl -- node cli.mjs
#   runs the original twice per case (docs `$ ...` examples + --inputs rows); differences become
#   [..] line or ... blob wildcards; cases land in app-cases/*.json + settings.json
blood-anything --root ../../.blood-anything app replay . --build "node cli.mjs"   # 9/9 passed
blood-anything --root ../../.blood-anything app front-door .                      # scaffolds blood-app/
#   9/9 passed at fallback rate 9/9 (100%): every command runs src/original.blood
blood-anything --root ../../.blood-anything app wire . --command slugify          # gate unit -> copy port -> glue stub -> replay
blood-anything --root ../../.blood-anything app wire . --command count --skip-gate
blood-anything --root ../../.blood-anything app wire . --command apptext --skip-gate   # the app's own name: no args, flags, unknown argv
$EDITOR blood-app/src/units/apptext.blood         # call apptext_port.*, print, return exit code, drop TODO(glue)
blood-anything --root ../../.blood-anything app replay .                          # 9/9 passed, no fallback
blood-anything --root ../../.blood-anything app lift .                            # pure Blood, fallback path removed
```

- **`app record [DIR] [--inputs FILE] [--fresh PATH]... [--normalize timestamps|uuids|key-order|NAME=REGEX]... [--name NAME] [--timeout SECS] -- <cmd...>`**
  reads documented examples (`$ <cmd...>` lines in Markdown/shell files, skipping lines with shell
  metacharacters) and `--inputs` rows (`{"name","args","stdin","env","files","remove"}`), skips
  duplicate inputs (naming the case each repeats), and runs each case **twice** in a clean state.
  Lines that differ become `[..]` wildcards (or a `...` blob when line counts differ); the recorded
  `wildcard_lines` are tracked, so an original that literally prints `[..]` is compared as text.
  `--fresh data` snapshots a file/folder into `app-cases/files/` and copies it into a fresh temp folder
  before every case; files created/changed/deleted there are compared like stdout (`files_out`,
  `removed`). `--normalize` applies to stdout, stderr, written files and their names. It refuses to
  write a secret-named environment variable's value into the recording, warns when every case fails
  with the same exit code and stderr (usually the command never reached the app), and re-recording
  removes generated cases that no longer exist while leaving hand-added cases alone.
- **`app replay [DIR] [--build "<command>"] [--case NAME] [--redact]`** runs the original, any build,
  or (by default) the Blood front door against every case and writes the deterministic
  `app-cases/replay-report.md`: pass count, **fallback rate** when the build logs fallbacks, a
  **Distinct differences** table (`id | cases | field | kind | first location` — grouped by field and
  kind) and, per failing case, the first difference with line and column (`stdout`, `stderr`, `exit`,
  `file <path>`, `removed files`). Two replays of the same build write the same file (no timings or
  temp paths), so CI can commit it. `--redact` prints and writes shapes only — line/column, lengths,
  and no outputs, arguments, commands or file paths. `--case` reruns one case (or a unique prefix).
- **`app front-door [DIR]`** scaffolds `blood-app/` and **never overwrites it**: `package.blood`,
  `src/main.blood` (entry point; the wired-units block between markers is regenerated by `wire`),
  `src/original.blood` (runs the recorded command with inherited stdin/stdout/stderr, logs one line
  per fallback to `$BLOOD_ANYTHING_FALLBACK_LOG`, returns its exit code), `wiring.json`; then builds
  it and replays, which passes 100% at 100% fallback.
- **`app wire <unit> [--dir DIR] --command <name> [--skip-gate]`** runs `gate` on the unit (unless
  skipped), copies its `port.blood` to `blood-app/src/units/port_<unit>.blood` (namespace
  `<unit>_port`), writes the glue stub `blood-app/src/units/<unit>.blood` **once** (it answers
  `run(command, args) -> i64`; return `-1i64` to fall back while you build it), adds the route to
  `wiring.json` and the wired-units block, rebuilds and replays. Wiring the app's own name routes
  argv that names no command (no arguments, flags, unknown commands, usage errors). Each fallback is
  counted; `BLOOD_ANYTHING_UNIT_<UNIT>=original` sends a wired unit back to the original until the lift.
- **`app lift [DIR]`** refuses, changing nothing, until: every wired unit's glue is implemented (no
  `TODO(glue)` marker, no `original_runner` reference), every wired unit passes a **strict** gate
  (known-diff waivers block it), the front door replay passes 100% with **0% fallback**, and no
  `*.blood-anything-hidden` leftover exists. It then lifts **on a copy**: regenerates `main.blood`
  with no fallback path and no unit kill switches, removes `original.blood`, rebuilds, renames the
  files the recorded command names (their top-level folder, e.g. `cli.mjs` or `src`) to
  `*.blood-anything-hidden` and replays the pure copy without them, always putting them back. Only
  when that passes does it commit the lifted `src/` into `blood-app/`, rebuild in place, replay again,
  write `blood-app/lift.json` (version, cases, 0 fallback, units, hidden paths) and print the
  checklist. A failure after commit rolls the original `src/` back.
- **`app drift [DIR] [--build CMD]`** replays the original and the build and classifies every case:
  unchanged, **port regression** (original passes, build fails), **original changed, port still old**
  (original fails, build passes) or both differ; writes `app-cases/drift-report.md` and leaves
  `replay-report.md` as it was.

## Known-diff waivers

Sometimes a port must intentionally differ on a recorded case (an error message the original's
contract does not really promise, a normalisation the port fixes). `waive` records that decision
without ever hiding a regression:

```sh
blood-anything diff                       # failing cases, by name: `FAIL case_0012: double(1.0)`
blood-anything waive case_0012 --reason "port rejects -0.0 with its own message; format() contract allows it"
blood-anything waive --fn double --reason "..."      # every currently failing case of a function
blood-anything waive --all --reason "..."            # every currently failing recorded case
blood-anything diff                       # WAIVED case_0012: double(1.0) — <reason>
blood-anything diff --strict              # refuses every waived diff
blood-anything gate --strict              # same for gate
blood-anything unwaive case_0012 | --all | --stale
```

- A waiver lives in `blood-port/waivers.json` and names **one exact case** (`func` + exact recorded
  `args`) and **one exact difference** (`port_diff`: SHA-256 prefix of the normalised failure detail,
  with the unstable `src/replay.blood:NN` banner stripped), plus a required written reason (≥ 8 chars)
  and a timestamp. `waive` only works on cases that are *currently failing* and records the `diff`
  output it observed.
- Matching is deliberately strict: the port must keep producing **the same wrong output** to stay
  waived. Change the wrong output (e.g. 2.5× → 3.5×) and the case fails again with "a waiver is
  recorded for this case, but the port's difference changed". Fix the port and the waiver **holds
  nothing** (reported on `diff`/`gate`, `unwaive --stale` removes it).
- **Waivers never cover held-out fresh inputs.** `gate` still generates fresh inputs for every
  function and requires 100% on them; a waived wrong port passes the recorded step but fails
  `held-out` in `selftest`.
- `gate` reports `[ok] cases: recorded behavior replayed against the port (N matched, K waived known
  diff(s))` and `[ok] waivers: K known diff(s) waived with reasons in blood-port/waivers.json`;
  `verified` in `port.json` stores the waived count, `report` writes a "Known-diff waivers" table,
  and `app lift` refuses while any waiver is needed. The `selftest` proves all four properties.

## Trust checks

What `gate` and its companions prove, and how:

| Mechanism | Blood-Anything today |
| --- | --- |
| Held-out check in `gate` (fresh type-driven inputs + one-step perturbations, clock seed printed for replay, never persisted) | `gate` step 6: `src/heldout.blood` generated from the unit's types, recorded against the original, run against the port, removed again. Failures print the seed so `--held-out-seed N` replays them. A lookup table of recorded answers passes `diff` but fails `held-out` (`selftest` proves it). Waivers never apply here |
| `fuzz` lane with seeds | `blood-anything fuzz --seed S --count N [--keep]` uses the same fresh generator without keeping anything unless asked |
| `selftest` planting wrong ports | `blood-anything selftest`: 14 planted cases, each mapped to the check that must refuse it (incl. four waiver cases) |
| Known-diff waivers with a written decision | `blood-port/waivers.json`, `waive`/`unwaive`, `diff --strict`, `gate --strict`: exact case + exact difference + reason; never held-out; stale waivers reported; lift refuses them |
| Float fidelity (`serde_json` `float_roundtrip`, tolerance rules) | `serde_json` `float_roundtrip` enabled; `lit_f64` emits exact IEEE expressions for 16+ significant-digit values because Blood 0.0.28's decimal literal parser mis-rounds them (found by held-out, verified against Blood's runtime `parse_f64`) |
| Compiler pin + recorded manifest + migrations | `toolchain:` pin in `package.blood`, `port.json` with unit SHA-256, recording seal and `verified`, `blood-anything migrate` via `blood rewrite` |
| Cheat guards: `literals`, `runtime`, `tests` baseline, recording seal | `gate` runs: **recording** (SHA-256 seal over the first N lines of `cases.jsonl`: edits/deletions fail, `fuzz --keep` appends still pass), **exports** (every bridged function still defined in `port.blood`), **purity** (the port must not touch `std.sys`/`std.os`/`std.tasks` or name the recording files), **literals** (recorded strings ≥ 8 chars and numbers ≥ 5 significant digits hard-coded in `port.blood` that the original source never spells out: 1–2 named and pass, 3+ fail; `// recorded-literal: <reason>` exempts a line, at most 2 values), **baseline** (port test/assert counts never decrease after a passing gate) |
| Whole-app front door | `app record/replay/front-door/wire/lift/drift`: black-box CLI cases with wildcards, normalisers, fresh folders, files written/removed, deterministic replay report with distinct differences and `--redact`, a Blood front door with fallback logging and per-unit kill switches, glue stubs that keep passing while falling back, and a lift proven on a copy with the original hidden |

## Tests

```sh
cargo test    # 60 unit tests + 9 end-to-end tests against the installed Blood toolchain
blood-anything --root .blood-anything selftest   # 14 planted bugs, each refused by the intended check
```

The end-to-end tests (`tests/loop.rs`) drive the real binary through record → stub diff → gate
refusal → good port → wrong port → gate pass → stale pin refused → `migrate` → original edited after
recording refused by gate → re-record → gate pass, in a temp directory whose name contains spaces (so
WSL path handling is exercised). Separate loops cover Python and `--from-tests`, the real-world
`vercel/ms` unit, Go/Ruby/PHP/C#/Kotlin/PowerShell/Swift units (each recorded, gated, with fresh
held-out inputs), and the whole-app flow on `examples/apptext` (unit record + gate, app record,
replay, front-door at 100% fallback, three wirings with the glue stub, lift refusal, implemented glue
at 0% fallback, broken glue caught with `--redact` hiding values and arguments, lift passing with the
original hidden, and drift with no drift). They skip with a message when a toolchain is unavailable.
`cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` are clean.

## Commands

| Command | What it does |
| --- | --- |
| `blood-anything update` | Latest `anomalyco/blood` release via GitHub (ETag-cached), SHA-256 verified, installed, then the dialect corpus is re-run |
| `blood-anything doctor` | Installed compiler, runner (native or WSL), dialect status, latest release, host prerequisites, WSL recorders available |
| `blood-anything probe` | Re-run the dialect corpus against the installed compiler |
| `blood-anything record <file>` | `.ts`, `.js`, `.mjs`, `.cjs`, `.py`, `.rs`, `.java`, `.c`, `.go`, `.rb`, `.php`, `.cs`, `.kt`, `.ps1`/`.psm1` or `.swift`. Run exported/top-level functions on generated inputs (`--inputs FILE` merges your own `{"fn","args"}` rows; Python `--from-tests -- <cmd>` captures the calls the project's own tests make); write `blood-port/cases.jsonl`, `port.json` (language, unit SHA-256, recording seal), stub `src/port.blood` with generated types, generated `src/replay.blood`, and pin the compiler (`toolchain: "<version>"`) |
| `blood-anything diff [--strict]` | Refuse a port pinned to another compiler, warn if the original changed since recording, regenerate `replay.blood`, run `blood check` + `blood --json test`, print `FAIL` cases and `WAIVED` known diffs with their reasons and stale-waiver notes; `--strict` refuses every waived diff |
| `blood-anything waive [CASE...] [--fn NAME] [--all] --reason TEXT` | Record currently failing recorded cases as exact known-diff waivers in `blood-port/waivers.json` (reason required) |
| `blood-anything unwaive [CASE...] [--all] [--stale]` | Remove waivers by case, all at once, or only the ones that hold nothing now |
| `blood-anything migrate` | Carry the port to the installed Blood version with Blood's own bundled migrations (`blood rewrite --to <installed> --from <pinned> --apply`), bump the pin, replay every case |
| `blood-anything gate [--strict]` | Done means: pinned compiler, original unchanged (`source`), sealed cases intact (`recording`), all exports defined, pure port, no hard-coded recorded values (`literals`), test/assert baseline kept, no `TODO(bridge)` stubs, `blood check` ok, `blood lint` ok, every recorded case matches (or is covered by an exact waiver), a waivers line, and fresh **held-out** inputs (never recorded, clock-seeded; `--held-out-seed N` replays one) match too. `--held-out-cases 0` disables held-out; `--strict` refuses waived diffs. On success records `verified` (incl. waived count) and the baseline in `port.json` |
| `blood-anything fuzz` | Fresh random + perturbed inputs through the original and the port without keeping them (`--seed`, `--count`); `--keep` appends mismatching inputs to `cases.jsonl` |
| `blood-anything selftest` | Builds the textkit unit in a temp folder and proves the pipeline catches 14 planted cases: stub port, wrong arithmetic, wrong error message, ASCII-only lowercasing, numeric lookup table (held-out), string lookup table (literals), deleted case (seal), leaky port (purity), edited original (source drift), waivers that cover an exact diff (and are refused by `--strict`), a changed wrong output (waiver no longer matches), a waived wrong port with held-out enabled (held-out refuses), and a fixed port (waiver holds nothing; `unwaive --stale` cleans it) |
| `blood-anything report` | Writes `blood-port/REPORT.md` and prints the port's state: unit, language, pin vs installed compiler, source drift, recording seal, `verified`, waivers table, guards, per-function cases/throws |
| `blood-anything analyze [PATH]` | Static, no-model plan of a repository: candidate files ranked by bridgeable functions, skipped counts, readiness (risk deductions for prints, I/O, network, time/random, async, environment, threads/traps) and a "start here" suggestion |
| `blood-anything bench` | Batch comparison on the recorded successful cases: original (one recorder process per function) vs a generated Blood driver binary (built beforehand); process start-up included, with the usual caveat: a batch comparison, not a microbenchmark |
| `blood-anything app record <dir> ...` | Whole-app black-box recording from docs `$ ...` examples and `--inputs` rows (`--fresh`, `--normalize`, `--name`, `--timeout`) |
| `blood-anything app replay <dir> [--build CMD] [--case NAME] [--redact]` | Replay against the original, any build, or the Blood front door; deterministic `app-cases/replay-report.md` with fallback rate and distinct differences |
| `blood-anything app front-door <dir>` | Scaffold `blood-app/` (a Blood front door that passes everything to the original), build and replay it (100% pass at 100% fallback) |
| `blood-anything app wire <unit> [--dir DIR] --command NAME [--skip-gate]` | Gate the unit, copy its port, write glue once, route the command (or the app's own name), rebuild and replay |
| `blood-anything app lift <dir>` | Strict gates + no `TODO(glue)` + 0% fallback, then lift on a copy with the original files hidden, commit the pure Blood app and write `blood-app/lift.json` |
| `blood-anything app drift <dir> [--build CMD]` | Classify every case as unchanged, port regression, original-changed or both-differ in `app-cases/drift-report.md` |
| `blood-anything mcp` | Stdio MCP server (JSON-RPC 2.0) exposing the CLI as tools: `status`, `record`, `diff`, `waive`, `unwaive`, `migrate`, `gate`, `fuzz`, `report`, `analyze`, `app_record`, `app_replay`, `app_front_door`, `app_wire`, `app_lift`, `app_drift` |
| `blood-anything setup [--remove]` | Writes project-local agent integration: `.mcp.json` (merging into an existing one) and the skill under `.claude/skills/blood-anything/` and `.agents/skills/blood-anything/`; `--remove` undoes it |

`--root DIR` (or `BLOOD_ANYTHING_HOME`) picks the toolchain/cache directory; the default is `./.blood-anything`.
Project state lives next to the code in `blood-port/` (units) and `app-cases/` + `blood-app/` (whole apps).

## How it works

1. **Record** — a language plugin reads the unit's signatures into one shared type model
   (`types.rs`: `str`, `f64`, `bool`, `i64`, `Vec<T>`, `Option<T>`, records/structs, string-literal
   enums), then deterministic inputs are generated per type (boundary strings incl. unicode, a quote
   and a `$`; integers, negatives, zero, fractions; arrays incl. empty and duplicates; optionals incl.
   `null`; enum variants; structures; cartesian products up to 64 combinations, evenly sampled
   beyond) and run through the language's recorder (Node, Python, `rustc`, `javac`, `gcc`, `go build`,
   `ruby`, `php`, `dotnet build`, `kotlinc`, `pwsh`, `swiftc`; WSL on Windows where needed). Returns,
   thrown messages and skipped outcomes land in `blood-port/cases.jsonl`.
2. **Port** — `blood-port/src/port.blood` is scaffolded with generated `@derive(Eq, Show)` structs and
   `@derive(Copy, Eq, Show)` enums for the recorded types, plus one stub per function marked
   `TODO(bridge)`. A function with a recorded throw is declared `fails { PortFault }` so error
   behavior is part of the contract. The agent edits only this file.
3. **Replay** — `diff` renders `blood-port/src/replay.blood`: one Blood `test "case_NNNN"` per case
   (`let got = f(args); assert got == expected` for every type, including `Vec`, `Option`, structs
   and enums; a `try/catch` on `PortFault { message }` for throws), then runs `blood --json check`
   and `blood --json test`. Blood's own cache makes unchanged cases instant. Mismatches covered by an
   exact waiver are printed as `WAIVED` and counted.
4. **Gate** — pinned compiler, original unchanged, stubs, check, lint, cases, waivers, held-out. Exit
   code 0 only when all pass; the pass is recorded as `verified: { blood_version, cases, at, waived }`
   in `port.json`.

`blood-port/package.blood` pins the compiler (`toolchain: "<version>"`), so a port is always replayed
by the Blood it was written for. A `toolchain:` mismatch makes `diff`/`gate` refuse with the exact
next command instead of running the wrong compiler.

On Windows, Blood is run inside **WSL** (its Linux compiler links out of the box; native Windows
needs VS Build Tools). `update` installs the verified Linux archive into WSL (`~/.blood-anything`) and
stores a `Wsl { distro }` runner in `<root>/config.json`; elsewhere the native compiler is used. The
front door, wire, lift and replay build and run the Blood binary through the same runner (WSL paths
are translated), while the recorded original command runs on the host.

## Staying on the latest Blood

| Piece | Source of truth | How Blood-Anything follows it |
| --- | --- | --- |
| Compiler | GitHub releases (`anomalyco/blood`, several per day: v0.0.24 → v0.0.28 in 4 days) | `update`: latest release, SHA-256 from the release's `SHA256SUMS.txt`, installed |
| Dialect | The compiler itself | 15-construct probe corpus compiled with `blood --json check` on every update; manifest per version in `<root>/dialect/v<version>.json`, drift reported against the previous one |
| Migrations | `share/migrations/to-*.blood`, `UPGRADE.md`, `api-diff.txt` bundled inside every toolchain archive | `migrate`: `BLOOD_TOOLCHAIN=local blood --json rewrite --to <installed> --from <pinned> --apply --allow-dirty` in `blood-port/`; reports which migrations ran and which files changed, bumps the pin, clears `verified`, replays all cases |
| Original drift | SHA-256 of the unit stored at `record` | `diff` warns and `gate` fails when the original changed after recording; `record` refreshes it; `app drift` checks whole apps |
| Stdlib surface | `blood map --sig`, `blood show --docs`, `blood guide std` | query the installed compiler instead of hard-coding signatures |

When a new Blood release lands:

```sh
blood-anything update     # install it, verify sha256, re-probe the dialect
blood-anything migrate    # in a project: bundled migrations -> bump pin -> replay every case
blood-anything gate       # re-verify; port.json now records the new blood_version
```

`migrate` is atomic per Blood's rules: `.Rename` migrations refuse without writing when a move is
blocked, and any case that fails after a migration is reported with its expected/got values so the
agent fixes `src/port.blood`. An exact `dev` commit needs building the self-hosting compiler from
source; releases track `dev` within hours, so the release channel is the default.

## Languages and types

Every source language is a small plugin (signature reader + recorder template) over the same type
model, input generator, Blood code generator and gate. Supported today:

| Language | Runtime | Type mapping | Stays in the source language |
| --- | --- | --- | --- |
| TypeScript / JavaScript | Node (`.ts` via type stripping; plain `.js` via JSDoc `@param {type}` / `@returns {type}`) | `string`→`str`, `number`→`f64`, `boolean`→`bool`, `T[]`/`Array<T>`→`Vec<T>`, `{ a: string; b?: number }`, `interface`, `type`→`struct`, `T \| null`/`undefined`/optional→`Option<T>`, `"a" \| "b"`→`enum`, `void`→unit | arrow-function and `async` exports, rest/default-untyped params, generics, mixed unions, unknown named types (each listed with its reason) |
| Python | `python3` (WSL on Windows) | `str`→`str`, `int`→`i64`, `float`→`f64`, `bool`→`bool`, `list[T]`/`List[T]`→`Vec<T>`, `Optional[T]`/`T \| None`/`Union[T, None]`→`Option<T>`, `-> None`→unit | `async`, decorated functions, `*args`/`**kwargs`/keyword-only params, unannotated functions, `dict`/`set`/`tuple`/dataclasses (each listed with its reason) |
| Rust | `rustc` (generated literal-args recorder, compiled per function) | `&str` params→`str`, `String`/`&str` returns→`str`, `f64`→`f64`, `i64`→`i64`, `bool`→`bool`, `Vec<String>/<f64>/<i64>/<bool>`→`Vec<T>`, `Option<scalar>`→`Option<T>`; panics are recorded as exceptions (the port `fail`s `PortFault` with the same message) | `String` parameters (take `&str`), generics, `where` clauses, other numeric types (`u32`, `usize`, ...), structs/enums, methods (each listed with its reason) |
| Java | `javac` + the matching `java` of the same JDK (generated `Recorder.java` compiled per method) | `int`→`i64`, `double`→`f64`, `boolean`→`bool`, `String`→`str`, `int[]`/`double[]`/`boolean[]`/`String[]`→`Vec<T>`; `Exception`s are recorded as throws with `getMessage()` (the port `fail`s `PortFault` with the same message) | instance methods, `long`/boxed types, generics, enums/records, `throws` methods, varargs (each listed with its reason) |
| C | `gcc`/`clang`/`cc` (generated recorder `#include`s a copy of the unit) | `const char *`→`str`, `double`→`f64`, `int`/`long long`/`int64_t`→`i64`, `bool`/`_Bool`→`bool`, `void`→unit; C has no exceptions, every outcome is a return value | arrays/pointers, structs, other types, multi-line signatures (each listed with its reason) |
| Go | `go build` in WSL (generated `main.go`, unit copied as `package main`) | `string`→`str`, `float64`→`f64`, `int`/`int64`→`i64`, `bool`→`bool`, slices of those→`Vec<T>` (grouped params `a, b float64` supported); non-finite float results recorded as skipped | multiple/named results, error returns, generics, structs, pointers, variadics (each listed with its reason) |
| Ruby | `ruby` in WSL; types from YARD comments directly above each top-level `def` | `@param name [String]`, `@return [Integer]` etc.: `String`→`str`, `Integer`→`i64`, `Float`→`f64`, `Boolean`→`bool`, `Array<T>`→`Vec<T>`, `T, nil`→`Option<T>`; exceptions recorded with `e.message` | defs without YARD types, varargs/keywords/blocks, `?`/`!` methods, classes (each listed with its reason) |
| PHP | `php` in WSL (generated recorder requires the unit) | native typed functions: `string`→`str`, `int`→`i64`, `float`→`f64`, `bool`→`bool`, `: void`→unit; exceptions recorded with `getMessage()` | untyped or nullable params, defaults, variadics, arrays, return types other than the four scalars (each listed with its reason) |
| C# | .NET SDK (`dotnet build` + `dotnet recorder.dll`; finds an SDK on PATH or in `%LOCALAPPDATA%\dotnet-sdk`) | `public static` methods: `int`→`i64`, `double`→`f64`, `bool`→`bool`, `string`→`str`, arrays of those→`Vec<T>`; exceptions recorded with `e.Message` | instance methods, `long`/boxed types, generics, records/structs, `async` (each listed with its reason) |
| Kotlin | `kotlinc` + `java` in WSL (unit compiled with a reflective JVM dispatcher jar, cached per unit hash) | top-level `fun`: `Double`→`f64`, `Long`/`Int`→`i64`, `String`→`str`, `Boolean`→`bool`, `List<T>`→`Vec<T>`; exceptions recorded with `message` | labelled/default/generic/inline/`async`/multi-line functions, other types, classes/objects (each listed with its reason) |
| PowerShell | `pwsh` 7 in WSL (dot-sources the unit; generated `recorder.ps1`) | top-level `function` with a `# @return [type]` annotation in the comment block above it and typed `param([double]$n, ...)`: `[double]`→`f64`, `[int]`/`[int32]`/`[int64]`/`[long]`→`i64`, `[string]`→`str`, `[bool]`→`bool`, arrays of those→`Vec<T>`, `[void]`→unit; `throw` recorded with `Exception.Message` | functions without the annotation, defaults, attributes/`[switch]`, `[hashtable]`/other .NET types, filters/blocks/pipelines (each listed with its reason) |
| Swift | `swiftc` in WSL (unit + generated `main.swift` JSON driver; `JSONDecoder`, per-case resume after a runtime trap) | top-level `func` with `_` argument labels: `Double`→`f64`, `Int`/`Int64`/`Int32`→`i64`, `String`→`str`, `Bool`→`bool`, arrays of those→`Vec<T>`, `Void`→unit; `throws` recorded with the error's description; runtime traps (overflow, `fatalError`, force unwrap) recorded as skipped `trapped` | labelled/default/generic/`async`/`inout`/multi-line functions, dictionaries, optionals, methods/extensions (each listed with its reason) |

## Limits of the current bridge (honest list)

- JS `toLowerCase()`/`toUpperCase()` and Python `.lower()`/`.upper()` are Unicode-aware; the matching
  Blood functions are `std.text.lower`/`std.text.upper`, not `ascii_lower_str`/`ascii_upper_str`. The
  recorded inputs include `CAFÉ` and `ÜBER Straße` so an ASCII-only fold fails `diff`.
- TS `number` is Blood `f64` (no big-integer or `-0` distinction); Python `int` is Blood `i64`
  (inputs stay small; Python's unbounded integers and Blood's checked i64 overflow differ outside
  that range).
- Optional TS parameters map to `Option<T>` with `null` inputs; a function that distinguishes
  `undefined` from `null` would see `null`.
- Recorded throws become `PortFault { message }`; only the message is compared, not the error class.
- Swift functions with argument labels (`func f(n: Double)`) stay in Swift (write `_ n: Double`
  for a positional parameter); a Swift runtime trap is skipped rather than modelled as a throw.
- Whole-app `app` covers **CLIs** (arguments, stdin, env, exit code, stdout/stderr, files written or
  removed) with deterministic docs/`--inputs` cases and normalisers. It does not yet record HTTP
  servers, `curl` examples, side-effect sinks (HTTP/SMTP/database), multi-step `flow` bindings,
  shadow traffic, or derive semantic traps from cases; hand-written cases can be added as
  `app-cases/<name>.json` (a custom case is left alone by re-recording). The lifted app's CI check
  is `blood-anything app replay .` (there is no generated `cargo test`/trycmd equivalent yet).
- The Blood front door runs the original only for fallbacks; original commands run on the host
  (not inside WSL), so a command available only inside WSL needs a host-side wrapper for recording.

## Benchmarks (is Blood actually faster?)

`benchmarks/` holds the same four workloads (`hello`, 50M checked i64 loop, 100M-term float
loop, 50×1 MB string scan) in Blood, C, Rust, Go, Java, C#, JavaScript (Node), Python, Ruby and
PHP, plus `run.py` (runs everything under `/usr/bin/time -f RSS_KB=%M` in WSL, median of 3 runs)
and the generated `RESULTS.md` / `HISTORY.md`. Rerun after every Blood release:

```sh
wsl -d Ubuntu -- python3 benchmarks/run.py   # run from the repository root
```

Latest run (Blood 0.0.28, 2026-12-30, WSL2 Ubuntu, i5-13450HX) — all languages printed identical
checksums (`791590881`, `785398`, `3495300`):

| Workload | Blood | C | Rust | Go | Java | C# | Node | Python | Ruby | PHP |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| hello (ms / MB RSS) | 6.1 / 1.7 | 5.0 / 1.5 | 7.2 / 2.1 | 11.0 / 2.0 | 32.9 / 39.2 | 65.7 / 23.7 | 92.7 / 58.2 | 17.8 / 9.5 | 44.0 / 19.0 | 11.5 / 19.7 |
| int loop 50M (ms) | 190.9 | 162.2 | 184.4 | 169.9 | 195.8 | 248.0 | 632.8 | 1863.6 | 1315.2 | 288.6 |
| float loop 100M (ms) | 94.3 | 97.3 | 97.5 | 103.5 | 506.4 | 160.4 | 192.7 | 5386.6 | 4016.6 | 1920.0 |
| string scan (ms) | 21.3 | 15.4 | 23.6 | 27.1 | 77.8 | 92.1 | 234.0 | 570.8 | 1216.1 | 478.4 |
| build warm (s) | 0.17 | 0.21 | 2.81 | 0.13 | 0.45 | 1.42 | – | – | – | – |
| artifact size | 130 KB | 14 KB | 369 KB | 1.56 MB | 1.6 KB + JVM | 5 KB + .NET | script + Node | script + Python | script + Ruby | script + PHP |

Honest reading: Blood is **at C/Rust/Go speed** on integer and float loops (within ~0–20%, and the
fastest float result here, inside noise), **~1.4× slower than C on byte-by-byte string scanning**,
uses **~1.7 MB RSS** (same class as C/Rust/Go, 5–40× less than Java/C#/Node and 6–12× less than
Python/Ruby/PHP), ships a **130 KB binary** (9× smaller than stripped Rust, 12× smaller than Go,
but C is 9× smaller still), and **builds in 0.17 s** on a warm store (vs 2.8 s Rust). It is *not*
best in every aspect: C is still faster on raw integer/string loops and smaller; dynamic languages
win on ecosystem and developer convenience; and Blood is pre-alpha (no back-compat before 1.0,
unaudited crypto, 4k open issues). See `benchmarks/RESULTS.md` for the full tables and method.

## Next slices

1. **Whole apps beyond CLIs** — HTTP servers (`--http`), curl-example recording, side-effect sinks
   (HTTP/SMTP/database), `flow` create/read/update inputs and shadow traffic, so servers can be
   front-doored and lifted like CLIs; case-file digests so edited cases are refused.
2. **Deeper cheat guards** — literal scanning inside path dependencies, `// SPAWNS`-style markers,
   post-lift CI harness that runs the recorded cases with `blood test`.
3. **Swift traps as first-class outcomes** — record `trapped` as a `PortFault`-like contract instead
   of skipping, and support labelled parameters by generating labelled calls.
