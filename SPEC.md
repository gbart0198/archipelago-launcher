# Archipelago Rune Launcher — Architecture Notes

- **UI Framework:** [`anomalyco/rune`](https://github.com/anomalyco/rune) + `rune-kit` pinned to `rev = d37ff4664f4116fa7161daf5202e0c0ecb8c0d1e` (with required `[patch.crates-io]` overrides).
- **Instant Cached Startup:** Sub-2ms `blake3` metadata fingerprinting over Archipelago's install files (`manifest.json`, `ArchipelagoLauncher`, `Utils.py`, built-in & custom worlds directories) with atomic JSON caching (`cache.json` + lazily loaded `options_schema.json`).
- **Dual-Mode Discovery Bridge (v2):** Inline Python exporter for source checkouts and an auto-provisioned, hash-verified `ap_rune_bridge.apworld` (registers a single `Type.HIDDEN` component with no `World` subclass) for frozen/AppImage installs, extracting `ap:` icons, `failed_world_loads`, and per-game option schemas in one pass.
- **Zero-Touch Updates:** Automatically detects in-place Archipelago updates and newly downloaded versions in watched directories, auto-switches unless pinned, keeps `ap_rune_bridge.apworld` up to date, and refreshes the cache in the background without blocking the UI.
- **Built-in Options Creator & YAML Editor:** Native 120Hz editor supporting all 9 Archipelago option types, `Random` toggles, presets, collapsible option groups, valid-key autocomplete, lossless `.yaml` import/export (preserving `triggers`/`plando_items`/`requires`), and `Players/` integration.
- **Verification:** `cargo test` (unit + headless `rune::Runtime` UI tests) and headless `--snap` PNG visual verification.
