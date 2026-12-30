# Commands

Run `blood-anything --help` or `blood-anything <command> --help` for the same list from the installed binary.

Global option: `--root DIR` picks the toolchain and cache directory. It defaults to `$BLOOD_ANYTHING_HOME`, or `./.blood-anything`.

## Toolchain

| Command | Options | What it does |
| --- | --- | --- |
| `update` | `--force`, `--max-age SECS` (default 300) | Fetches the latest Blood release from GitHub (ETag-cached), verifies its SHA-256, installs it (into WSL on Windows) and re-runs the dialect probe |
| `probe` | | Runs the 15-construct dialect corpus against the installed compiler and prints the manifest |
| `doctor` | | Prints the installed compiler, runner, dialect status, latest release, host prerequisites and the WSL recorders found |
| `migrate` | | Applies Blood's bundled release migrations to `blood-port/`, bumps the pin, clears `verified` and replays every case |

## Unit ports

| Command | Options | What it does |
| --- | --- | --- |
| `record <file>` | `--fn NAME` (repeatable), `--inputs FILE`, `--from-tests -- <test command>` | Records the unit's functions, writes `blood-port/cases.jsonl`, `port.json`, `package.blood`, a stub `src/port.blood` and `src/replay.blood` |
| `diff` | `--strict` | Replays every recorded case, prints `FAIL` and `WAIVED` cases and stale-waiver notes; `--strict` refuses every waived diff |
| `waive [CASE...]` | `--fn NAME`, `--all`, `--reason TEXT` (required, at least 8 characters) | Records currently failing cases as exact known-diff waivers in `blood-port/waivers.json` |
| `unwaive [CASE...]` | `--all`, `--stale` | Removes waivers by case, all at once, or only those whose case passes now |
| `gate` | `--held-out-seed N`, `--held-out-cases N` (default 48, `0` disables), `--strict` | Runs every check: source, recording seal, exports, purity, literals, baseline, stubs, check, lint, cases, waivers and held-out inputs. Records `verified` and the baseline on pass |
| `fuzz` | `--seed N`, `--count N` (default 24), `--keep` | Runs fresh random and perturbed inputs through the original and the port; `--keep` appends mismatches to `cases.jsonl` |
| `selftest` | | Builds the demo unit in a temporary folder and proves 14 planted problems are each refused by the intended check |
| `report` | | Writes `blood-port/REPORT.md` and prints the port's state |
| `analyze [PATH]` | | Static ranking of candidate files by bridgeable functions, skipped counts, readiness and risk indicators |

## Whole apps

| Command | Options | What it does |
| --- | --- | --- |
| `app record [DIR]` | `--name NAME`, `--timeout SECS`, `--inputs FILE`, `--fresh PATH` (repeatable), `--normalize RULE` (repeatable), `-- <command...>` (required) | Records docs `$ ...` examples and `--inputs` rows twice per case into `app-cases/` |
| `app replay [DIR]` | `--build "<command>"`, `--case NAME`, `--redact` | Replays the original, a build, or the Blood front door; writes `app-cases/replay-report.md` |
| `app front-door [DIR]` | | Scaffolds `blood-app/`, builds it and replays at 100% fallback. Never overwrites an existing `blood-app/` |
| `app wire <unit>` | `--dir DIR` (default `.`), `--command NAME` (required), `--skip-gate` | Gates the unit, copies its port, writes glue once, routes a command or the app's own name, rebuilds and replays |
| `app lift [DIR]` | | Strict gates, no glue stub, 0% fallback, lift on a copy with the original hidden, commit the pure app and write `blood-app/lift.json` |
| `app drift [DIR]` | `--build "<command>"` | Classifies each case as unchanged, port regression, original changed (port still old) or both differ; writes `app-cases/drift-report.md` |

Every `[DIR]` defaults to the current directory.

## Agents and integration

| Command | Options | What it does |
| --- | --- | --- |
| `bench` | | Batch timing of the original versus a prebuilt Blood driver on the recorded successful cases |
| `mcp` | | Serves the CLI as 16 MCP tools over stdio (JSON-RPC 2.0) |
| `setup` | `--remove` | Writes `.mcp.json` (merging into an existing file) and the skill under `.claude/skills/blood-anything/` and `.agents/skills/blood-anything/` |

### MCP tools

`status`, `record`, `diff`, `waive`, `unwaive`, `migrate`, `gate`, `fuzz`, `report`, `analyze`, `app_record`, `app_replay`, `app_front_door`, `app_wire`, `app_lift`, `app_drift`.

## Environment variables

| Variable | Used by | Effect |
| --- | --- | --- |
| `BLOOD_ANYTHING_HOME` | CLI | Default toolchain and cache root when `--root` is not passed |
| `BLOOD_ANYTHING_FALLBACK_LOG` | Front door | When set, each fallback appends a line to this file; `app replay` sets it and counts the cases that fall back |
| `BLOOD_ANYTHING_UNIT_<UNIT>=original` | Front door (before lift) | Sends a wired unit's commands back to the original |
