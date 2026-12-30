# Benchmark history

Blood-Anything benchmark runs over time (full tables live in RESULTS.md; rerun with
`wsl -d Ubuntu -- python3 benchmarks/run.py`).

## 2026-12-30 19:13 UTC — Blood 0.0.28 (#de7e0ab5), WSL2 Ubuntu, i5-13450HX

| Workload | Blood | Fastest compiled | Notes |
| --- | ---: | --- | --- |
| hello start-up | 6.1 ms, 1.7 MB RSS | C 5.0 ms | Blood binary 130 KB, C 14 KB, Rust 369 KB, Go 1.56 MB |
| int loop 50M (checked i64) | 190.9 ms | C 162.2 ms | Rust 184.4, Go 169.9, Java 195.8, C# 248.0, PHP 288.6, Node 632.8, Ruby 1315.2, Python 1863.6 |
| float loop 100M | 94.3 ms | Blood 94.3 ms (C 97.3, Rust 97.5, Go 103.5) | within noise of C/Rust |
| string scan 50x1MB | 21.3 ms | C 15.4 ms | Rust 23.6, Go 27.1, Java 77.8, C# 92.1, Node 234.0, PHP 478.4, Python 570.8, Ruby 1216.1 |
| build (warm) | 0.17 s | Go 0.13 s | C 0.21, Java 0.45, C# 1.42, Rust 2.81 |

All languages produced identical checksums: int 791590881, float 785398, string 3495300.
