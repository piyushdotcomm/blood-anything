# Blood-Anything port report: textkit_port

| Field | Value |
| --- | --- |
| Unit | `src/textkit.ts` (TypeScript/JavaScript) |
| Port | `blood-port/src/port.blood` |
| Compiler pin | Blood v0.0.28 (installed v0.0.28, matches) |
| Source | unchanged since recording |
| Recording | 233 recorded cases intact, sha256 `454b52408bc3ac9a` |
| Verified | Blood v0.0.28, 233 cases, 2026-12-30 17:31:54 UTC |
| Guards | exports ok · purity ok · literals ok · baseline ok |
| Port tests | 0 test(s), 0 assert(s) |

## Functions

| Function | Signature | Cases | Throws |
| --- | --- | ---: | ---: |
| `double` | `double(n: f64) -> f64` | 14 | 0 |
| `clamp` | `clamp(n: f64, lo: f64, hi: f64) -> f64` | 64 | 0 |
| `slugify` | `slugify(text: str) -> str` | 23 | 0 |
| `isBlank` | `isBlank(text: str) -> bool` | 23 | 0 |
| `parsePositive` | `parsePositive(text: str) -> f64` | 23 | 21 |
| `doubleAll` | `doubleAll(xs: Vec<f64>) -> Vec<f64>` | 6 | 0 |
| `firstOrNull` | `firstOrNull(xs: Vec<f64>) -> Option<f64>` | 6 | 0 |
| `modeLabel` | `modeLabel(mode: Mode) -> str` | 2 | 0 |
| `makeUser` | `makeUser(id: f64, name: str, tags: Vec<str>) -> User` | 64 | 0 |
| `displayName` | `displayName(user: User) -> str` | 8 | 0 |
