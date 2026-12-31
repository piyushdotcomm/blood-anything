# Vendored browser files

These files are copied unmodified from their upstream packages. The site build never fetches them at build time.

| File | Source | License | Notes |
| --- | --- | --- | --- |
| `blood-tap.min.js` | [anomalyco/blood-web](https://github.com/anomalyco/blood-web), commit `d5d25260af615e9b89a0fa253ca4464e964dcb0c` | MIT (`LICENSE-blood-web.txt`) | Tier 1 tap runtime (tabs, copy buttons) |
| `blood-boot.min.js` | same | MIT | Island boot runtime |
| `blood-motion.min.js` | same | MIT | Lazy motion helpers |
| `blood-net.min.js` | same | MIT | Lazy fetch helpers |
| `three.module.min.js` | npm `three@0.169.0`, `build/three.module.min.js` (SHA-256 `f7cee3c7533449a1505cc12cb5128b89e3d4fd3d7ea62b05f9f5464a217472ee`) | MIT (`LICENSE-three.txt`) | Loaded on demand by `site/scripts/instruments.js` |
| `LICENSE-blood-web.txt` | blood-web | MIT | Runtime license |
| `LICENSE-three.txt` | three.js | MIT | Library license |

The fonts under `site/public/fonts/` come from `@fontsource-variable/jetbrains-mono@6.0.2` and `@fontsource-variable/oswald@6.0.2` (SIL OFL 1.1); their license texts sit beside the woff2 files.
