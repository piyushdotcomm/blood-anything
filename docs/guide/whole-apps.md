# Whole apps

`app` proves a whole CLI from the outside and moves its entry point into a Blood binary one command at a time. The app stays runnable at every step: a fresh front door sends every command to the original, `wire` moves commands to gated units, and `lift` removes the fallback path once nothing uses it.

Recorded cases live in `app-cases/`. The front door package lives in `blood-app/`. Keeping them separate lets `app front-door` refuse to overwrite an existing front door while `app record` can refresh cases at any time.

## Record

```sh
blood-anything app record [DIR] [--name NAME] [--timeout SECS] [--inputs FILE]
    [--fresh PATH]... [--normalize RULE]... -- <original command...>
```

`app record` builds its case list from two sources:

- **Documented examples.** Lines starting with `$ ` in Markdown (`.md`, `.markdown`) and shell (`.sh`) files up to four folders deep. A line matches when its words start with the recorded command, or when its first word is the app name. Lines with shell metacharacters (`|`, `>`, `<`, `;`, `&&`, `$`, backticks, globs) or unreadable quoting are skipped and counted.
- **`--inputs FILE`.** JSONL rows, or one JSON array, of `{"name", "args", "stdin", "env", "files", "remove"}`:
  - `name` is optional; it seeds the case file name.
  - `args` is the argument list after the recorded command.
  - `stdin` is piped to the process.
  - `env` sets environment variables for the run.
  - `files` maps relative paths to contents written into the working folder before the run.
  - `remove` lists paths deleted from the working folder after `--fresh` is copied and before the run.

An input that repeats an earlier case (same arguments, stdin, environment and files) is skipped, and the summary names the case it repeats. Case names are `NNN-<slug>`; names and order are deterministic.

Each case runs **twice** from a clean state. The two runs are compared, and anything that differs becomes a wildcard:

- When both outputs have the same number of lines, each differing line becomes `[..]` and its line index is stored in `wildcard_lines`. A literal `[..]` printed by the original on a line that did not differ is compared as text.
- When line counts differ, the field becomes a `...` blob wildcard that matches any content.
- If the exit code differs, `exit_wildcard` accepts any exit code.

### Fresh folders and written files

Without `--fresh` or per-case `files` or `remove`, the original runs in the app folder with the resolved absolute path of any argument that names an existing file or folder (except arguments under a `--fresh` root). With `--fresh data` (repeatable, relative, no `..`, never `blood-app`, `app-cases` or `.blood-anything`), the recorded snapshot lives in `app-cases/files/<path>` and is copied into a fresh temporary folder before every run. Relative arguments under a fresh root stay relative, so they resolve inside that folder.

After each run, files created or changed in the temporary folder are recorded in `files_out`, and input files that disappeared are recorded in `removed`. Files whose two runs differ get the same line or blob wildcards as stdout. Binary files are not recorded as text.

### Normalizers and safety

`--normalize` accepts built-ins and named patterns:

| Rule | Effect |
| --- | --- |
| `timestamps` | ISO 8601 dates and times become `<TIMESTAMP>` |
| `uuids` | UUIDs become `<UUID>` |
| `key-order` | Each line that parses as JSON is re-serialized with sorted keys |
| `NAME=REGEX` | Every regex match becomes `<NAME>` uppercase |

Normalizers apply to stdout, stderr, written file contents and written file names, before wildcarding and again on replay.

`app record` refuses to write a case when its output, arguments or written files contain the value of an environment variable whose name looks secret (`TOKEN`, `PASSWORD`, `SECRET`, `API_KEY`, `APIKEY`, `PRIVATE_KEY`, value of 8+ characters). Run with `env -u NAME` when a program prints such a value. A timeout fails the recording with the case name. When every case fails with the same non-zero exit code and the same stderr, `app record` warns that the command may never reach the app and quotes the last stderr line.

Each case is a JSON file in `app-cases/`:

```json
{
  "name": "001-slugify-no-text",
  "args": ["slugify"],
  "stdin": "",
  "env": {},
  "exit": 2,
  "stdout": "",
  "stderr": "usage: textcli slugify <text>\n",
  "source": "inputs:1"
}
```

`app-cases/settings.json` stores `name`, `run`, `timeout_secs`, `fresh`, `normalizers` and the list of generated case names (`recorded`). Re-recording removes generated cases that no longer exist and leaves a hand-added `app-cases/<name>.json` alone. A modified `run` after `app front-door` does not rewrite `blood-app/src/original.blood`; edit that file too, or delete `blood-app/` and scaffold again.

## Replay

```sh
blood-anything app replay [DIR] [--build "<command>"] [--case NAME] [--redact]
```

Without `--build`, `app replay` builds `blood-app/` with the installed Blood compiler and runs the front door in WSL when the runner is WSL. With `--build`, the given command line (split with shell quoting) runs instead. `--case` reruns one case by name or unique name prefix and prints its result without rewriting the report.

Every case gets the same fresh folder, input files, stdin and environment as at record time. Outputs, exit code, written files and removed files are compared. For the Blood front door, replay sets `BLOOD_ANYTHING_FALLBACK_LOG` to a temporary file; each case that appends to it counts as a fallback.

`app replay` writes `app-cases/replay-report.md`. It contains:

- The build label and `Cases: **passed/total passed**`, with failures and the fallback rate when there are any.
- A **Distinct differences** table grouped by field and kind, with a stable 8-character id and a count:

  ```markdown
  | id | cases | field | kind | first location |
  | --- | ---: | --- | --- | --- |
  | `41ce8430` | 1 | `stdout` | `line` | line 1, col 1 |
  ```

- Per failing case: the command, then each differing field with its first difference (`line 1, col 1: expected ...`, a missing or extra line, an exit code change, a missing or unexpected file).

The report has no timings and no temporary paths, so two replays of the same build write the same file. Commit it and check `git diff --exit-code app-cases/replay-report.md` in CI.

With `--redact`, the report and the terminal output keep shapes only: field, kind, line, column, lengths and the distinct id, with no outputs, arguments, command lines or file paths. Failing cases are numbered (`case 01`) instead of named. Use it for reports that leave your machine.

## Front door

```sh
blood-anything app front-door [DIR]
```

`app front-door` refuses when `blood-app/` already exists. Otherwise it creates:

| Path | Contents |
| --- | --- |
| `blood-app/package.blood` | Package manifest for `<name>_app`, pinned to the installed Blood version |
| `blood-app/src/main.blood` | Entry point. Between the wired-units markers sits the dispatch block that `app wire` regenerates; the rest is yours |
| `blood-app/src/original.blood` | Runs the recorded command with inherited stdin, stdout and stderr, logs one line per fallback to `$BLOOD_ANYTHING_FALLBACK_LOG`, returns its exit code |
| `blood-app/wiring.json` | Wired commands with their unit module and unit folder |

Arguments in the recorded command that name files inside the app are stored as absolute WSL paths when the runner is WSL, so the fallback works from every case folder. The scaffold then builds the front door and replays it: a fresh front door passes 100% of cases at a 100% fallback rate.

## Wire

```sh
blood-anything app wire <unit-folder> [--dir DIR] --command <name> [--skip-gate]
```

`<unit-folder>` is the folder that holds a `blood-port/` (use `.` when the unit lives in the app folder). `--command` names one CLI command; pass the app's own name for argv that names no command (no arguments, flags, unknown commands, usage errors). Explicit commands are matched first, and the app-name route answers everything left.

`app wire` then:

1. Runs `gate` on the unit unless `--skip-gate` is passed. A unit with known-diff waivers passes `wire` but cannot pass the strict gate at `lift`.
2. Derives the unit module name from the unit folder (or the package name when the unit is the app folder), refuses collisions with another wired folder or a command already wired to another unit, and copies `port.blood` to `blood-app/src/units/port_<unit>.blood` with its namespace renamed to `<unit>_port`.
3. Writes the glue file `blood-app/src/units/<unit>.blood` once and never overwrites it. If the unit is wired to several commands, the existing glue is kept.
4. Adds the route to `wiring.json` and regenerates the wired-units block in `src/main.blood`.
5. Rebuilds the front door and replays it.

The glue signature is:

```blood
pub fn run(command: str, args: Vec<str>) -> i64
    needs { std.sys.Stdio, std.sys.Env, std.sys.Fs, std.sys.Process }
    fails { std.sys.IoError }
```

`command` is the wired command name. For the app-name route it is the first argument of argv, or `""` when there are none, and `args` is the full argv. For a named command, `args` holds the arguments after the command. Return the exit code, or `-1i64` to fall back to the original.

The generated stub contains `TODO(glue)` and `BLOOD_ANYTHING_GLUE_STUB` and returns `-1i64`, so a freshly wired command still passes every case while falling back. The implemented glue in `examples/apptext` shows the pattern:

```blood
namespace glue_apptext

pub fn run(command: str, args: Vec<str>) -> i64 needs { std.sys.Stdio, std.sys.Env, std.sys.Fs, std.sys.Process } fails { std.sys.IoError } {
    if command == "slugify" {
        if args.len() == 0u64 {
            std.sys.Stdio.eprintln("usage: textcli slugify <text>")
            return 2i64
        }
        let text: str = std.text.join(args, " ")
        let out: str = apptext_port.slugify(text)
        std.sys.Stdio.write_out("${out}\n")?
        return 0i64
    }
    if command == "count" {
        if args.len() == 0u64 {
            std.sys.Stdio.eprintln("usage: textcli count <text>")
            return 2i64
        }
        let text: str = std.text.join(args, " ")
        let n: i64 = apptext_port.countWords(text).to_i64()
        std.sys.Stdio.write_out("${n}\n")?
        return 0i64
    }
    if command == "--version" {
        std.sys.Stdio.write_out("textcli 0.1.0\n")?
        return 0i64
    }
    std.sys.Stdio.eprintln("usage: textcli <slugify|count> <text>")
    2i64
}
```

While a unit is wired, `BLOOD_ANYTHING_UNIT_<UNIT>=original` (for example `BLOOD_ANYTHING_UNIT_APPTEXT=original`) sends its commands back to the original. The switches exist only before `lift`.

Editing a unit's `port.blood` does not update the front door copy by itself: wire the unit again, or `app lift` will fail the strict gate if the unit no longer passes.

## Lift

```sh
blood-anything app lift [DIR]
```

`app lift` changes nothing while any of these blockers holds:

- `wiring.json` has no units.
- A `*.blood-anything-hidden` path is left over from an interrupted lift.
- A wired unit's glue file is missing, still contains `TODO(glue)` or `BLOOD_ANYTHING_GLUE_STUB`, or references `original_runner`.
- A wired unit fails a strict `gate` (waivers count as a failure; fix the port or run `blood-anything unwaive --all` in the unit).
- The front door replay fails a case, or any case still falls back.

When the checks pass, `lift` works on a copy first:

1. Copies `blood-app/` and `app-cases/` into a temporary folder.
2. Regenerates `main.blood` from the wiring without the fallback path, without the `original_runner` call and without the `BLOOD_ANYTHING_UNIT_*` switches. Unhandled commands print an error and exit 2.
3. Deletes `src/original.blood` from the copy and builds the lifted package.
4. Renames each top-level file or folder that the recorded command names (for `node cli.mjs`, `cli.mjs`; for `node src/cli.js`, `src`) to `<path>.blood-anything-hidden`, replays the lifted copy with them hidden, and always puts them back, even on error.
5. Only when the hidden-original replay passes does it copy the lifted `src/` into `blood-app/`, rebuild the front door in place, replay again and write `blood-app/lift.json` with the timestamp, Blood version, case count, `"fallback": 0`, the unit modules and the hidden paths.

If the rebuild or replay after commit fails, `lift` restores the previous `src/` and rebuilds it. A failed lift before commit leaves the repo untouched.

An already lifted app can be lifted again: its `main.blood` no longer calls `original_runner`, the wiring is unchanged, and the replay still passes at 0% fallback.

## Drift

```sh
blood-anything app drift [DIR] [--build "<command>"]
```

`app drift` replays the original and the build against the recording and classifies every case:

| Original | Build | Class |
| --- | --- | --- |
| passes | passes | unchanged |
| passes | fails | port regression |
| fails | passes | original changed, port still old |
| fails | fails | both differ from the recording |

It prints the counts and names, writes `app-cases/drift-report.md` (deterministic, with one list per class) and exits 0 only when both sides match every case. `app-cases/replay-report.md` is restored to its previous contents afterwards.

## Limits

- `app` covers CLIs. Arguments, stdin, environment, exit code, stdout, stderr and files are recorded; HTTP servers, `curl` examples, HTTP/SMTP/database side-effect sinks, multi-step `flow` inputs and shadow traffic are not.
- Documented examples are read as argv, not run through a shell. Lines with shell syntax are skipped.
- Semantic trap inputs are not generated from cases. Add inputs yourself with `--inputs` or as hand-written `app-cases/<name>.json` files.
- Binary output is compared through stdout and stderr as lossy UTF-8; binary written files are not recorded.
- Recorded whole-app commands run on the host. A command that exists only inside WSL needs a host-side wrapper for recording.
- A lifted app's CI check is `blood-anything app replay .`; `lift` does not generate a Blood test file yet.
- Case files carry no digest; editing a recorded case JSON by hand is accepted by replay, and re-recording is the supported way to refresh generated cases.
