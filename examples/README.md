# Examples

Each example is a complete port with its unit, recording, sealed cases, Blood port, replay tests and gate state. Run any unit example from its folder:

```sh
cd examples/<name>
blood-anything --root ../../.blood-anything gate --held-out-seed 23
```

## Unit ports

| Example | Language | What it shows | Cases |
| --- | --- | --- | ---: |
| [`textkit`](textkit) | TypeScript | The reference toolkit: structs, enums, optionals, arrays, throws | 233 |
| [`pytextkit`](pytextkit) | Python | Type hints, `Optional`, exceptions; `python3` recorder | 159 |
| [`rustkit`](rustkit) | Rust | Panics recorded as exceptions; compiled literal-args recorder | 159 |
| [`javakit`](javakit) | Java 21 | `Exception`s recorded as throws; `javac` recorder | 153 |
| [`ckit`](ckit) | C | Return values only; `gcc` recorder | 124 |
| [`gokit`](gokit) | Go | Slices and basic types; `go build` driver | 130 |
| [`rubykit`](rubykit) | Ruby | Types from YARD tags; `ruby` driver | 153 |
| [`phpkit`](phpkit) | PHP | Native scalar types; `php` driver | 147 |
| [`csharpkit`](csharpkit) | C# | `public static` methods; .NET SDK reflection driver | 153 |
| [`kotlinkit`](kotlinkit) | Kotlin | Top-level `fun`; `kotlinc` with a reflective JVM dispatcher | 153 |
| [`pwshkit`](pwshkit) | PowerShell | `# @return [type]` annotations and typed `param(...)`; `pwsh` driver | 153 |
| [`swiftkit`](swiftkit) | Swift | `_`-labelled top-level functions; `swiftc` driver with `JSONDecoder` | 153 |
| [`ms`](ms) | TypeScript | Real package [`vercel/ms`](https://github.com/vercel/ms) (MIT) vendored verbatim: `parse` and `format` with [`inputs.json`](ms/inputs.json) | 88 |

For `ms`, supply the recorded extra inputs when recording again:

```sh
cd examples/ms
blood-anything --root ../../.blood-anything record src/index.ts --inputs inputs.json
blood-anything --root ../../.blood-anything gate --held-out-seed 23
```

## Whole app

[`apptext`](apptext) is a small Node CLI (`textcli`) that calls the `src/textlib.js` unit. It is recorded, front-doored, wired to the `slugify`, `count` and app-name routes, implemented in `blood-app/src/units/apptext.blood`, and lifted to a pure Blood binary. `glue.blood` holds the implemented glue as a reference fixture.

```sh
cd examples/apptext
blood-anything --root ../../.blood-anything app replay .
blood-anything --root ../../.blood-anything gate --held-out-seed 23
```

`blood-app/bin/` is built locally and ignored by git. `app-cases/` holds the nine recorded cases, `settings.json` and `replay-report.md`; `blood-app/lift.json` records the lift audit.
