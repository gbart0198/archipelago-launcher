# Archipelago Rune Launcher

A fast, native, GPU-rendered replacement for the [Archipelago](https://archipelago.gg/) Launcher and Options Creator, built in Rust with [Rune](https://github.com/anomalyco/rune).

## Highlights

- **Instant startup:** Caches discovered components, patch suffixes, icons, and option schemas keyed on a `blake3` filesystem fingerprint so opening the launcher skips Python and `import worlds` completely whenever nothing has changed.
- **Zero-touch Archipelago updates:** Automatically detects both in-place Archipelago upgrades (Windows installer, `git pull`, replaced AppImage/folder) and newly downloaded newer releases, refreshes the cache in the background, and keeps its frozen discovery bridge (`ap_rune_bridge.apworld`) synced automatically.
- **Built-in Options Creator & YAML Editor:** Native editor for all installed games (including custom `.apworld`s) supporting all 9 Archipelago option types (`Toggle`, `Range`, `NamedRange`, `Choice`, `TextChoice`, `FreeText`, `OptionSet`, `OptionList`, `OptionCounter` with valid-key autocomplete), `Random` toggles, presets, option search, lossless `.yaml` import/drag-and-drop (preserving hand-written `triggers`/`plando_items`), and one-click save to `Players/`.
- **Full Launcher parity:** Sidebar category filters & favorites (synced non-destructively with `_persistent_storage.yaml`), type-anywhere search, drag-and-drop `.apworld` & patch routing, Failed World Loads modal with copy-to-clipboard, `archipelago://` URI client chooser, native fast actions (`Open host.yaml`, `Browse Files`, `Open Patch`, `Install APWorld`), desktop shortcuts, and full CLI parity.

## Download (Windows)

Grab the latest `ArchipelagoRuneLauncher-windows-x86_64.exe` from [Releases](../../releases) and place it **outside** `C:\ProgramData\Archipelago` (for example in your user folder or `Desktop`) so Archipelago's own Windows installer never overwrites it.

On first launch, it auto-detects your Archipelago installation (e.g. `C:\ProgramData\Archipelago`), indexes components and game options in the background, and opens instantaneously on every launch afterward.

## Building from Source

Requires Rust (2024 edition).

```bash
cargo test
cargo build --release
```

Run against a specific Archipelago installation or let it auto-detect:

```bash
cargo run --release
cargo run --release -- --ap-path /path/to/archipelago
```
