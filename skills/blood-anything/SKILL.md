---
name: blood-anything
description: Port TypeScript/JavaScript, Python, Rust, Java, C, Go, Ruby, PHP, C#, Kotlin, PowerShell or Swift functions to Blood, and port whole CLI apps through a Blood front door, proving every port matches the original's recorded behavior. Use when a project has a `blood-port/` directory, a `port.blood` stub with `TODO(bridge)` markers, an `app-cases/` recording or `blood-app/` front door, or the user asks to port code to Blood, run `blood-anything record|diff|waive|unwaive|migrate|gate|fuzz|report|analyze|bench|app|mcp`, or fix a failing Blood port case.
---

# Blood-Anything

Recorded behavior is the specification. `blood-port/cases.jsonl` is what the original did; your job
is to make the Blood port in `blood-port/src/port.blood` do the same thing.

## Loop

1. `blood-anything record <file>` for `.ts`, `.js`, `.mjs`, `.cjs`, `.py`, `.rs`, `.java`, `.c`, `.go`, `.rb`, `.php`, `.cs`, `.kt`, `.ps1`/`.psm1` or `.swift` (already done if `blood-port/` exists and has `cases.jsonl`). Extra options: `--inputs rows.json` merges your own `{"fn", "args"}` rows; plain `.js` files take types from JSDoc (`@param {string} name`, `@returns {number}`); Python units can use `--from-tests -- <test command>` to capture the calls the project's own tests make.
2. Edit **only** `blood-port/src/port.blood`: replace every `// TODO(bridge)` body.
3. `blood-anything diff` — replays every recorded case. Fix one class of failures at a time.
4. `blood-anything gate` — must print `gate passes` and exit 0.

Never edit `blood-port/src/replay.blood`, `blood-port/cases.jsonl`, or the `toolchain:` line in
`blood-port/package.blood`: `replay.blood` is regenerated on every `diff`, `cases.jsonl` is the
ground truth, and the toolchain pin is managed by `record` (on a new port) and `migrate` (on a new
compiler). `blood-port/waivers.json` is managed only through `blood-anything waive` / `unwaive`.

## When the tool stops you

- **"pinned to Blood vX, installed is vY; run `blood-anything migrate`"** — the port was written for an
  older compiler than the one installed. Run `blood-anything migrate`: it applies Blood's bundled
  migrations, bumps the pin and replays every case. If cases then fail, fix `src/port.blood`.
- **gate `[FAIL] source: ... changed since the last record`** — the original unit was edited after
  recording, so the cases are stale. Run `blood-anything record <file>` again (your `port.blood` is
  kept), then `blood-anything diff` / `blood-anything gate`.
- **"run `blood-anything update` first"** — the port is pinned to a newer compiler than installed.

## Rules of the port

- Keep each function's name, parameter names, types and return type exactly as stubbed.
- A function with recorded throws is declared `fails { PortFault }` and must `fail PortFault { message: "..." }`
  with the **same message** the original threw (`empty input`, `not a positive number`, ...).
- Types are already scaffolded in `port.blood`: `@derive(Eq, Show) pub struct ...` for TS
  interfaces/object types and `@derive(Copy, Eq, Show) pub enum ...` for string-literal unions. Keep
  their names, field names, field types and variant names; replay tests construct them literally.
- Type mapping — TypeScript: `string` -> `str`, `number` -> `f64`, `boolean` -> `bool`, `void` -> no
  return, `T[]` -> `Vec<T>`, `T | null` / `x?: T` -> `Option<T>`, `"a" | "b"` -> enum.
  Python: `str` -> `str`, `int` -> `i64` (write literals as `0i64`, `1i64`), `float` -> `f64`,
  `bool` -> `bool`, `list[T]` -> `Vec<T>`, `Optional[T]` / `T | None` -> `Option<T>`, `-> None` -> no
  return.
  Rust: `&str` parameter -> `str`, `String`/`&str` return -> `str`, `f64` -> `f64`, `i64` -> `i64`
  (write literals as `0i64`), `bool` -> `bool`, `Vec<String>/<f64>/<i64>/<bool>` -> `Vec<T>`,
  `Option<scalar>` -> `Option<T>`; a Rust `panic!("msg")` is recorded as a throw, so that function
  is declared `fails { PortFault }` and the port `fail`s with the same message.
  Java: `int` -> `i64` (write literals as `0i64`), `double` -> `f64`, `boolean` -> `bool`,
  `String` -> `str`, `int[]`/`double[]`/`boolean[]`/`String[]` -> `Vec<T>`; a thrown `Exception`
  is recorded with `getMessage()` (same `PortFault` rule as Rust panics).
  C: `const char *` -> `str`, `double` -> `f64`, `int`/`long long`/`int64_t` -> `i64`,
  `bool` -> `bool`, `void` -> no return.
  Go: `string` -> `str`, `float64` -> `f64`, `int`/`int64` -> `i64` (write literals as `0i64`),
  `bool` -> `bool`, slices of those -> `Vec<T>`.
  Ruby: the YARD comments above each `def` decide the types (`String` -> `str`, `Integer` -> `i64`,
  `Float` -> `f64`, `Boolean` -> `bool`, `Array<T>` -> `Vec<T>`, `T, nil` -> `Option<T>`); a raised
  exception is recorded with `e.message` (same `PortFault` rule).
  PHP: `string` -> `str`, `int` -> `i64` (write `0i64`), `float` -> `f64`, `bool` -> `bool`,
  `: void` -> no return; thrown exceptions are recorded with `getMessage()` (same `PortFault` rule).
  C#: `int` -> `i64` (write `0i64`), `double` -> `f64`, `bool` -> `bool`, `string` -> `str`, arrays
  -> `Vec<T>`; exceptions are recorded with `e.Message` (same `PortFault` rule).
  Kotlin: top-level `fun`: `Double` -> `f64`, `Long`/`Int` -> `i64` (write `0i64`), `String` -> `str`,
  `Boolean` -> `bool`, `List<T>` -> `Vec<T>`; exceptions are recorded with `message` (same `PortFault`
  rule).
  PowerShell: the `# @return [type]` comment above a `function` plus typed `param(...)`: `[double]` ->
  `f64`, `[int]`/`[int64]`/`[long]` -> `i64`, `[string]` -> `str`, `[bool]` -> `bool`, arrays -> `Vec<T>`;
  `throw "msg"` is recorded as `msg` (same `PortFault` rule).
  Swift: top-level `func` with `_` argument labels (`func f(_ n: Double) -> String {`): `Double` ->
  `f64`, `Int` -> `i64`, `String` -> `str`, `Bool` -> `bool`, `[T]` -> `Vec<T>`; `throw` is recorded
  with the error's text (same `PortFault` rule); a runtime trap is skipped, not bridged.
- The `literals` guard rejects recorded numbers/strings spelled out in the port that the original
  does not spell out. When the original derives constants (for example `s = 1000; m = s * 60; ...`),
  derive them the same way in the port instead of pasting the computed values.
- Blood idioms that pass `diff` on the first try: `Vec` literals `["a", "b"]` / `[]`, `.map { x => ... }`,
  `.filter { x => ... }`, `.len()` (returns `u64`, convert with `.to_i64()` / `.to_f64()`), indexing
  `xs[0]` traps on empty so guard with `if xs.len() == 0u64`; `Option` values are `.Some(x)` /
  `.None` and match with `if x is .Some(v) { v } else { ... }`; a read-borrow parameter moved into a
  returned struct needs `.clone()` (e.g. `tags: tags.clone()`), while `.trim()` / `.split()` already
  return owned values.
- Do not weaken behavior with `@overflow(wrap)`; Blood's default checked arithmetic traps like the
  cases expect only if a trap was recorded (it is not, for pure JS/Python writes).
- Before inventing a helper, ask the installed compiler: `blood map --sig 'std.text.*'`,
  `blood map --sig 'std.num.*'`, `blood guide std`, `blood show --docs <symbol>`.
- JS `toLowerCase()`/`toUpperCase()` and Python `.lower()`/`.upper()` are Unicode: use
  `std.text.lower(s)` / `std.text.upper(s)`, never `std.text.ascii_lower_str` / `ascii_upper_str`
  (the recorded `CAFÉ` case catches that).
- Blood is pre-alpha: if `blood check` rejects syntax, trust the diagnostic and `blood guide language`.
- No `dyn`, no associated types, no generic trait methods; prefer plain functions over traits.

## What `gate` checks

`[ok] source` — the unit file still matches the SHA-256 stored at record time.
`[ok] recording` — the first N lines of `cases.jsonl` still match the SHA-256 seal stored at record time (editing or deleting a recorded case fails; lines appended by `blood-anything fuzz --keep` are allowed).
`[ok] exports` — every bridged function is still defined in `port.blood`.
`[ok] purity` — `port.blood` touches no services (`std.sys`, `std.os`, `std.tasks`) and never names `cases.jsonl`, `port.json`, `replay.blood`, `heldout.blood` or `fuzz.blood`.
`[ok] literals` — no recorded values hard-coded: recorded strings (≥ 8 chars) or numbers (≥ 5 significant digits) that appear in `port.blood` while the original source never spells them out. One or two are named and pass; three or more distinct hits fail. A line marked `// recorded-literal: <reason>` (a real reason, at least 3 letters/digits) exempts its literals, at most two values in total.
`[ok] baseline` — port test/assert counts never decreased since the last passing gate.
`[ok] stubs` — no `TODO(bridge)` left in `port.blood`.
`[ok] check` — `blood --json check` clean.
`[ok] lint` — `blood lint` clean.
`[ok] cases` — every recorded case replays identically against the Blood port (or is covered by an
exact known-diff waiver; the line names `N matched, K waived known diff(s)`).
`[ok] waivers` — printed when `blood-port/waivers.json` exists: every needed waiver matched the exact
recorded case and exact port output it was recorded for; stale waivers are named.
`[ok] held-out` — fresh inputs (random + perturbations of recorded arguments, never recorded) match
too; waivers never apply here. The seed is printed; `blood-anything gate --held-out-seed N` replays
the exact run. Held-out runs only when every recorded check is clean.

Never special-case an input or hard-code a recorded answer: lookup tables fail `literals` and
`held-out` on purpose (`blood-anything selftest` shows both planted bugs caught). Never edit
`cases.jsonl` to make a case pass — the recording seal catches it; if the original changed, re-run
`blood-anything record <file>`; if a port genuinely differs outside the recording, fix the rule in
`port.blood`.

## Known-diff waivers (when a difference is intentional)

Do not hack `port.blood` to hide a difference and never edit `cases.jsonl`. If a difference is known
and acceptable, record it precisely:

```sh
blood-anything waive case_0012 --reason "why this exact difference is acceptable (>= 8 chars)"
blood-anything waive --fn double --reason "..."     # every currently failing case of double
blood-anything diff                                  # shows `WAIVED case_0012: double(1.0) — <reason>`
blood-anything gate                                  # `[ok] waivers: K known diff(s) waived ...`
blood-anything diff --strict / gate --strict         # refuses every waiver (CI without waivers)
blood-anything unwaive case_0012 | --all | --stale   # --stale removes waivers that hold nothing
```

- A waiver covers **one exact recorded case and one exact port output** (`port_diff` digest of the
  failure detail). If the port's wrong output changes, the case fails again ("the port's difference
  changed"); if you fix the port, the waiver holds nothing and is reported as stale.
- Waivers **never** cover held-out fresh inputs; a waived wrong port still fails `held-out`.
- Waiving is a user decision with a written reason: only waive when the user (or the original's
  documented contract) accepts the difference, and always say which cases and why in your summary.

## Whole apps (front door)

When the user wants to port a whole CLI app, not one unit:

1. `blood-anything app record . [--inputs cases.jsonl] [--fresh data] [--normalize timestamps] -- <original command>` — records `$ ...` examples from the docs and `--inputs` rows, twice per case; differences become wildcards. Recorded cases live in `app-cases/`.
2. `blood-anything app replay . --build "<original command>"` — the original must pass 100%.
3. Port the units the commands call through the normal `record` → `diff` → `gate` loop.
4. `blood-anything app front-door .` — scaffolds `blood-app/` (a Blood binary that passes every command to the original, logging each fallback); replays at 100% fallback. Never overwritten.
5. `blood-anything app wire <unit-folder> --command <name> [--skip-gate]` — gates the unit, copies its port, writes `blood-app/src/units/<unit>.blood` once, routes the command, rebuilds and replays. Use `--command <app-name>` for argv that names no command (no args, flags, unknown commands, usage). The generated glue stub is `run(command: str, args: Vec<str>) -> i64`: parse, call `<unit>_port.<fn>(...)`, print exactly what the original prints, return the exit code. Returning `-1i64` falls back. Implement it, remove the `TODO(glue)` line, then `app replay .` — every case must pass with no fallback.
6. `blood-anything app lift .` — refuses until every wired unit passes a strict gate (no waivers), no `TODO(glue)` remains and replay passes at 0% fallback. It then lifts on a copy, hides the original's files for a final replay, commits the pure app to `blood-app/` and writes `blood-app/lift.json`. Never edit `blood-app/src/main.blood`'s wired-units block by hand (run `app wire`), and treat `blood-app/src/units/port_*.blood` as generated copies of each unit's `port.blood` (edit the unit, re-wire).
7. `blood-anything app drift .` — classifies per case whether the original changed or the port regressed.

If `diff` fails only in `blood check`, read the first diagnostic and fix the signature or type
first; case failures print `expected != got` from Blood's native test runner.

## Float gotcha (Blood 0.0.28)

Blood's decimal literal parser mis-rounds values with 16+ significant digits. The generated tests
never contain such literals: `lit_f64` emits `m.0 / 10^k.0` (exact IEEE division) or
`std.num.parse_f64("…")`, so compare floats with `==` as usual. If you write your own float literals
in `port.blood`, keep them short (15 significant digits or fewer) or use the same division form.
