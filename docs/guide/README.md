# Blood-Anything guides

The [README](../../README.md) covers the loop. These guides hold the details.

| Guide | Covers |
| --- | --- |
| [Unit ports](unit-ports.md) | `record`, `diff`, `waive`, `unwaive`, `gate`, `fuzz`, `migrate`, `report`, `analyze`, `bench`, `selftest`, the trust checks and the MCP tools |
| [Whole apps](whole-apps.md) | `app record`, `app replay`, `app front-door`, `app wire`, `app lift`, `app drift`, the case format and the limits |
| [Commands](commands.md) | Every CLI command and option, and the MCP tool list |
| [Languages](languages.md) | The type mapping for each of the twelve source languages, what stays in the source language, and the recorder mechanics |

## How the loop works

1. **Record** runs the original unit's exported or top-level functions on generated inputs (boundary strings, numbers, arrays, optionals, structs, enums) through a recorder for that language. Returns, thrown messages and skipped outcomes land in `blood-port/cases.jsonl`, and a SHA-256 seal covers the recorded lines.
2. **Port** scaffolds `blood-port/src/port.blood` with generated types and one `TODO(bridge)` stub per function. A function with a recorded throw is declared `fails { PortFault }`, so its error message is part of the contract. The agent edits only this file.
3. **Replay** renders `blood-port/src/replay.blood`, one Blood `test` per recorded case, then runs `blood --json check` and `blood --json test`. `diff` prints each failing case and each waived known difference.
4. **Gate** runs every trust check, replays the cases, and generates fresh held-out inputs from the unit's types, records them against the original and runs them against the port. The passing gate is recorded in `blood-port/port.json`.

`blood-port/package.blood` pins the compiler with `toolchain: "<version>"`, so a port always replays under the Blood it was written for. A pin mismatch makes `diff` and `gate` refuse with the exact next command.

## Terms

| Term | Meaning |
| --- | --- |
| Unit | One source file whose functions are recorded and ported |
| Recording | `blood-port/cases.jsonl` plus the seal and source hash in `blood-port/port.json` |
| Port | `blood-port/src/port.blood`, the hand-written Blood code the agent edits |
| Gate | The definition-of-done command: static guards, check, lint, replay and held-out inputs |
| Waiver | A written decision in `blood-port/waivers.json` that accepts one exact difference on one recorded case |
| Front door | `blood-app/`, a Blood package that routes commands to wired units and logs every fallback to the original |
| Glue | `blood-app/src/units/<unit>.blood`, the per-unit code that answers a command from the port functions |
| Lift | Removing the fallback path after strict gates and a 0% fallback replay, then proving the pure app with the original hidden |

## Roadmap

1. **Whole apps beyond CLIs:** HTTP servers (`--http`), curl-example recording, side-effect sinks (HTTP, SMTP, database), `flow` create/read/update inputs and shadow traffic, so servers can be front-doored and lifted like CLIs. Case-file digests so edited cases are refused.
2. **Deeper cheat guards:** literal scanning inside path dependencies, `// SPAWNS`-style markers, and a post-lift test file that runs the recorded cases under `blood test`.
3. **Swift traps as first-class outcomes:** record `trapped` as a contract instead of skipping it, and support labelled parameters by generating labelled calls.
