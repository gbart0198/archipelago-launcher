//! Dual-mode discovery bridge:
//! - Source mode: spawns Python inline exporter with `cwd = ap_root`.
//! - Frozen / AppImage mode: auto-provisions `ap_rune_bridge.apworld` in user worlds and invokes
//!   `ArchipelagoLauncher "Rune Launcher Bridge Export" -- <out.json> <icons_dir>`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use crate::ap::archive::write_zip_bytes;
use crate::ap::cache::atomic_write_bytes;
use crate::ap::fingerprint::compute_fingerprint;
use crate::ap::options::{GameOptionsSchema, OptionsSchemaCache, save_options_schema};
use crate::ap::{ApInstall, CACHE_SCHEMA_VERSION, CachedIndex, ComponentEntry, ComponentType, InstallMode};

pub const BRIDGE_APWORLD_FILENAME: &str = "ap_rune_bridge.apworld";
pub const BRIDGE_COMPONENT_NAME: &str = "Rune Launcher Bridge Export";

const BRIDGE_MANIFEST_JSON: &str = include_str!("../../assets/bridge_apworld/archipelago.json");
const BRIDGE_INIT_PY: &str = include_str!("../../assets/bridge_apworld/__init__.py");

/// Builds the deterministic bytes of `ap_rune_bridge.apworld`.
pub fn build_bridge_apworld_bytes() -> Result<Vec<u8>, String> {
    write_zip_bytes(&[
        ("ap_rune_bridge/archipelago.json", BRIDGE_MANIFEST_JSON.as_bytes()),
        ("ap_rune_bridge/__init__.py", BRIDGE_INIT_PY.as_bytes()),
    ])
}

/// Ensures `ap_rune_bridge.apworld` exists and matches the current embedded version in `user_worlds_dir`.
pub fn ensure_bridge_apworld(install: &ApInstall) -> Result<PathBuf, String> {
    let user_worlds = install.user_worlds_dir();
    fs::create_dir_all(&user_worlds)
        .map_err(|e| format!("Failed to create user worlds dir '{}': {e}", user_worlds.display()))?;
    let target = user_worlds.join(BRIDGE_APWORLD_FILENAME);

    let desired = build_bridge_apworld_bytes()?;
    let desired_hash = blake3::hash(&desired);

    if let Ok(existing) = fs::read(&target) {
        if blake3::hash(&existing) == desired_hash {
            return Ok(target);
        }
    }

    atomic_write_bytes(&target, &desired)
        .map_err(|e| format!("Failed to install bridge apworld '{}': {e}", target.display()))?;
    Ok(target)
}

/// Inline Python exporter script for Source mode (reuses the exact same serialization logic as the APWorld).
pub fn source_exporter_script() -> String {
    let body = BRIDGE_INIT_PY
        .split("if not any(c.display_name == BRIDGE_COMPONENT_NAME")
        .next()
        .unwrap_or(BRIDGE_INIT_PY)
        .replace("from __future__ import annotations", "");
    format!(
        r#"from __future__ import annotations
import sys, os
sys.path.insert(0, os.getcwd())
import worlds
import Utils
from worlds.LauncherComponents import components, icon_paths, SuffixIdentifier
{body}
export_index(*sys.argv[1:])
"#
    )
}

#[derive(Debug, Deserialize)]
struct BridgeExportPayload {
    version: String,
    #[serde(default)]
    local_path: Option<String>,
    #[serde(default)]
    user_path: Option<String>,
    indexed_at_unix: u64,
    components: Vec<BridgeComponentRaw>,
    #[serde(default)]
    failed_world_loads: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct BridgeComponentRaw {
    display_name: String,
    #[serde(default)]
    description: String,
    component_type: String,
    #[serde(default)]
    script_name: Option<String>,
    #[serde(default)]
    frozen_name: Option<String>,
    #[serde(default)]
    cli: bool,
    #[serde(default)]
    icon_key: String,
    #[serde(default)]
    icon_path: Option<String>,
    #[serde(default)]
    game_name: Option<String>,
    #[serde(default)]
    supports_uri: bool,
    #[serde(default)]
    suffixes: Vec<String>,
    #[serde(default)]
    has_custom_file_identifier: bool,
    #[serde(default)]
    has_func: bool,
}

#[derive(Debug, Deserialize)]
struct BridgeOptionsRawPayload {
    #[serde(default)]
    ap_version: String,
    #[serde(default)]
    games: Vec<GameOptionsSchema>,
}

/// Executes discovery against `install`, extracting icons into `icons_dir`, and returns a fresh `CachedIndex`.
pub fn run_discovery(install: &ApInstall, icons_dir: &Path) -> Result<CachedIndex, String> {
    run_discovery_with_options(install, icons_dir, None)
}

/// Executes discovery against `install`, extracting icons into `icons_dir`, and optionally
/// writing the cached options schema atomically to `options_schema_path` during the exact same pass.
pub fn run_discovery_with_options(
    install: &ApInstall,
    icons_dir: &Path,
    options_schema_path: Option<&Path>,
) -> Result<CachedIndex, String> {
    fs::create_dir_all(icons_dir)
        .map_err(|e| format!("Failed to create icons dir '{}': {e}", icons_dir.display()))?;

    let tmp_parent = icons_dir.parent().unwrap_or(icons_dir);
    let out_json = tmp_parent.join(format!("discovery-{}.json", std::process::id()));
    let _ = fs::remove_file(&out_json);

    let out_options_tmp = options_schema_path
        .map(|_| tmp_parent.join(format!("discovery-options-{}.json", std::process::id())));
    if let Some(ref p) = out_options_tmp {
        let _ = fs::remove_file(p);
    }

    let output = match install.mode {
        InstallMode::Source => {
            let py = install
                .python_exe
                .clone()
                .ok_or_else(|| "No Python interpreter found for source Archipelago install.".to_owned())?;
            let script = source_exporter_script();
            let mut cmd = Command::new(&py);
            cmd.current_dir(&install.root)
                .arg("-c")
                .arg(&script)
                .arg(&out_json)
                .arg(icons_dir);
            if let Some(ref opt_tmp) = out_options_tmp {
                cmd.arg(opt_tmp);
            }
            configure_background_cmd(&mut cmd);
            cmd.output()
                .map_err(|e| format!("Failed to spawn Python discovery ({}): {e}", py.display()))?
        }
        InstallMode::Frozen | InstallMode::AppImage => {
            ensure_bridge_apworld(install)?;
            let exe = install
                .launcher_executable()
                .ok_or_else(|| format!("ArchipelagoLauncher executable not found in '{}'", install.root.display()))?;
            let mut cmd = Command::new(&exe);
            if install.mode == InstallMode::Frozen {
                cmd.current_dir(&install.root);
            }
            cmd.arg(BRIDGE_COMPONENT_NAME)
                .arg("--")
                .arg(&out_json)
                .arg(icons_dir);
            if let Some(ref opt_tmp) = out_options_tmp {
                cmd.arg(opt_tmp);
            }
            configure_background_cmd(&mut cmd);
            cmd.output()
                .map_err(|e| format!("Failed to spawn frozen discovery ({}): {e}", exe.display()))?
        }
    };

    if !output.status.success() {
        let _ = fs::remove_file(&out_json);
        if let Some(ref p) = out_options_tmp {
            let _ = fs::remove_file(p);
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if !stderr.trim().is_empty() {
            stderr.trim().to_owned()
        } else {
            stdout.trim().to_owned()
        };
        return Err(format!(
            "Archipelago discovery failed (exit {:?}): {}",
            output.status.code(),
            truncate_err(&detail, 600)
        ));
    }

    let raw_json = fs::read_to_string(&out_json)
        .map_err(|e| format!("Discovery did not produce '{}': {e}", out_json.display()))?;
    let _ = fs::remove_file(&out_json);

    let index = parse_bridge_payload(&raw_json, install)?;

    if let (Some(target_path), Some(opt_tmp)) = (options_schema_path, out_options_tmp) {
        if let Ok(raw_opts) = fs::read_to_string(&opt_tmp) {
            if let Ok(parsed_opts) = serde_json::from_str::<BridgeOptionsRawPayload>(&raw_opts) {
                let schema_cache = OptionsSchemaCache {
                    schema_version: CACHE_SCHEMA_VERSION,
                    fingerprint: index.fingerprint.clone(),
                    ap_version: if parsed_opts.ap_version.is_empty() {
                        index.ap_install.version.clone()
                    } else {
                        parsed_opts.ap_version
                    },
                    games: parsed_opts.games,
                };
                let _ = save_options_schema(target_path, &schema_cache);
            }
        }
        let _ = fs::remove_file(&opt_tmp);
    }

    Ok(index)
}

/// Runs `ArchipelagoLauncher --update_settings` (or `python Launcher.py --update_settings`) to migrate `host.yaml`.
pub fn run_update_settings(install: &ApInstall) -> Result<i32, String> {
    let mut cmd = match install.mode {
        InstallMode::Source => {
            let py = install
                .python_exe
                .as_ref()
                .ok_or_else(|| "No Python interpreter found for --update_settings".to_owned())?;
            let mut c = Command::new(py);
            c.current_dir(&install.root)
                .arg(install.root.join("Launcher.py"))
                .arg("--update_settings");
            c
        }
        InstallMode::Frozen | InstallMode::AppImage => {
            let exe = install
                .launcher_executable()
                .ok_or_else(|| "ArchipelagoLauncher executable not found".to_owned())?;
            let mut c = Command::new(exe);
            if install.mode == InstallMode::Frozen {
                c.current_dir(&install.root);
            }
            c.arg("--update_settings");
            c
        }
    };
    configure_background_cmd(&mut cmd);
    let status = cmd
        .status()
        .map_err(|e| format!("Failed to run --update_settings: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

fn parse_bridge_payload(raw_json: &str, base_install: &ApInstall) -> Result<CachedIndex, String> {
    let payload: BridgeExportPayload =
        serde_json::from_str(raw_json).map_err(|e| format!("Invalid bridge JSON: {e}"))?;

    let mut updated_install = base_install.clone();
    if !payload.version.trim().is_empty() {
        updated_install.version = payload.version;
    }
    if let Some(up) = payload.user_path.filter(|s| !s.trim().is_empty()) {
        updated_install.user_path = PathBuf::from(up);
    }
    let _ = payload.local_path;

    let components = payload
        .components
        .into_iter()
        .map(|c| ComponentEntry {
            display_name: c.display_name,
            description: c.description,
            component_type: ComponentType::from_ap_name(&c.component_type)
                .unwrap_or(ComponentType::Misc),
            script_name: c.script_name,
            frozen_name: c.frozen_name,
            cli: c.cli,
            icon_key: if c.icon_key.is_empty() { "icon".into() } else { c.icon_key },
            icon_path: c.icon_path.filter(|p| !p.is_empty()).map(PathBuf::from),
            game_name: c.game_name,
            supports_uri: c.supports_uri,
            suffixes: c.suffixes,
            has_custom_file_identifier: c.has_custom_file_identifier,
            has_func: c.has_func,
        })
        .collect();

    let fingerprint = compute_fingerprint(&updated_install);
    Ok(CachedIndex {
        schema_version: CACHE_SCHEMA_VERSION,
        fingerprint,
        ap_install: updated_install,
        indexed_at_unix: payload.indexed_at_unix,
        components,
        failed_world_loads: payload.failed_world_loads,
    })
}

fn configure_background_cmd(cmd: &mut Command) {
    #[cfg(target_os = "linux")]
    {
        cmd.env_remove("LD_LIBRARY_PATH");
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = cmd;
}

fn truncate_err(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_owned()
    } else {
        format!("{}…", &s[..max])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ap::archive::ZipArchive;
    use crate::ap::discovery::detect_python_for_source;

    #[test]
    fn bridge_apworld_zip_is_valid_and_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let install = ApInstall {
            root: tmp.path().to_path_buf(),
            mode: InstallMode::Frozen,
            version: "0.6.4".into(),
            user_path: tmp.path().to_path_buf(),
            python_exe: None,
        };

        let path = ensure_bridge_apworld(&install).unwrap();
        assert!(path.is_file());
        let archive = ZipArchive::from_file(&path).unwrap();
        assert_eq!(archive.top_level_directories(), vec!["ap_rune_bridge".to_owned()]);
        assert!(archive.contains("ap_rune_bridge/__init__.py"));
        assert!(archive.contains("ap_rune_bridge/archipelago.json"));

        let manifest: serde_json::Value =
            serde_json::from_slice(&archive.read_entry("ap_rune_bridge/archipelago.json").unwrap())
                .unwrap();
        assert_eq!(manifest["game"].as_str(), Some("Rune Launcher Bridge"));
        assert_eq!(manifest["compatible_version"].as_u64(), Some(7));

        // Second call is an idempotent no-op
        let mtime1 = fs::metadata(&path).unwrap().modified().unwrap();
        let path2 = ensure_bridge_apworld(&install).unwrap();
        assert_eq!(path, path2);
        let mtime2 = fs::metadata(&path2).unwrap().modified().unwrap();
        assert_eq!(mtime1, mtime2);
    }

    #[test]
    fn source_exporter_extracts_components_failed_worlds_and_ap_icons() {
        let Some(py) = detect_python_for_source(Path::new(".")) else {
            return;
        };

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("mock_ap");
        let worlds_dir = root.join("worlds");
        let fake_world = worlds_dir.join("kh2");
        fs::create_dir_all(&fake_world).unwrap();
        fs::create_dir_all(root.join("data")).unwrap();

        // 1x1 valid PNG bytes
        let png_bytes: &[u8] = &[
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        fs::write(root.join("data").join("icon.png"), png_bytes).unwrap();
        fs::write(fake_world.join("kh2_icon.png"), png_bytes).unwrap();
        fs::write(fake_world.join("__init__.py"), b"").unwrap();

        fs::write(
            root.join("Utils.py"),
            r#"import os
__version__ = "0.6.4"
def local_path(*p): return os.path.join(os.path.dirname(os.path.abspath(__file__)), *p)
def user_path(*p): return local_path(*p)
"#,
        )
        .unwrap();

        fs::write(
            worlds_dir.join("LauncherComponents.py"),
            r#"from enum import Enum
import Utils

class Type(str, Enum):
    TOOL = "TOOL"
    MISC = "MISC"
    CLIENT = "CLIENT"
    ADJUSTER = "ADJUSTER"
    HIDDEN = "HIDDEN"

class SuffixIdentifier:
    def __init__(self, *args):
        self.suffixes = args

class Component:
    def __init__(self, display_name, script_name=None, frozen_name=None, cli=False, icon="icon",
                 component_type=None, func=None, file_identifier=None, game_name=None,
                 supports_uri=False, description=""):
        self.display_name = display_name
        self.script_name = script_name
        self.frozen_name = frozen_name
        self.cli = cli
        self.icon = icon
        self.type = component_type or Type.CLIENT
        self.func = func
        self.file_identifier = file_identifier
        self.game_name = game_name
        self.supports_uri = supports_uri
        self.description = description

icon_paths = {
    "icon": Utils.local_path("data", "icon.png"),
    "kh2": "ap:worlds.kh2/kh2_icon.png",
}

components = [
    Component("Text Client", "CommonClient", "ArchipelagoTextClient", func=lambda: None,
              component_type=Type.CLIENT, description="Text client"),
    Component("Host", "MultiServer", "ArchipelagoServer", cli=True,
              component_type=Type.MISC, file_identifier=SuffixIdentifier(".archipelago", ".zip"),
              description="Host multiworld"),
    Component("KH2 Client", icon="kh2", func=lambda: None, component_type=Type.CLIENT,
              game_name="Kingdom Hearts 2", supports_uri=True, description="KH2"),
    Component("Custom Tool", func=lambda: None, component_type=Type.TOOL,
              file_identifier=lambda p: p.endswith(".custom"), description="Custom"),
]
"#,
        )
        .unwrap();

        fs::write(
            worlds_dir.join("__init__.py"),
            r#"from . import LauncherComponents
failed_world_loads = {"broken_world": "Traceback (most recent call last):\n  ImportError: boom"}
"#,
        )
        .unwrap();

        let install = ApInstall {
            root: root.clone(),
            mode: InstallMode::Source,
            version: "0.0.0".into(),
            user_path: root.clone(),
            python_exe: Some(py),
        };
        let icons_dir = tmp.path().join("icons");
        let index = run_discovery(&install, &icons_dir).expect("source bridge should succeed");

        assert_eq!(index.ap_install.version, "0.6.4");
        assert_eq!(index.components.len(), 4);
        assert_eq!(
            index.failed_world_loads.get("broken_world").map(String::as_str),
            Some("Traceback (most recent call last):\n  ImportError: boom")
        );

        let kh2 = index.components.iter().find(|c| c.display_name == "KH2 Client").unwrap();
        assert!(kh2.supports_uri);
        assert_eq!(kh2.game_name.as_deref(), Some("Kingdom Hearts 2"));
        let extracted_icon = kh2.icon_path.as_ref().expect("ap: icon should be extracted");
        assert!(extracted_icon.starts_with(&icons_dir));
        assert!(extracted_icon.is_file());

        let custom = index.components.iter().find(|c| c.display_name == "Custom Tool").unwrap();
        assert!(custom.has_custom_file_identifier);
    }

    #[test]
    fn source_exporter_exports_all_option_types_groups_presets_and_external_url() {
        use crate::ap::options::{OptionKind, OptionsPage, load_options_schema};

        let Some(py) = detect_python_for_source(Path::new(".")) else {
            return;
        };

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("mock_ap_opts");
        let worlds_dir = root.join("worlds");
        fs::create_dir_all(&worlds_dir).unwrap();
        fs::create_dir_all(root.join("data")).unwrap();

        fs::write(
            root.join("Utils.py"),
            r#"import os
__version__ = "0.6.4"
def local_path(*p): return os.path.join(os.path.dirname(os.path.abspath(__file__)), *p)
def user_path(*p): return local_path(*p)
"#,
        )
        .unwrap();

        fs::write(
            root.join("Options.py"),
            r#"import enum
import typing
from dataclasses import dataclass

class Visibility(enum.IntFlag):
    none = 0b0000
    template = 0b0001
    simple_ui = 0b0010
    complex_ui = 0b0100
    spoiler = 0b1000
    all = 0b1111

class Option:
    default = None
    visibility = Visibility.all
    supports_weighting = True
    name_lookup = {}
    @classmethod
    def get_option_name(cls, value):
        return cls.name_lookup.get(value, str(value)).replace("_", " ").title()

class Toggle(Option):
    default = 0

class Choice(Option):
    default = 0

class TextChoice(Choice):
    default = 0

class FreeText(Option):
    default = ""

class Range(Option):
    range_start = 0
    range_end = 10
    default = 5

class NamedRange(Range):
    special_range_names = {}

class OptionSet(Option):
    default = frozenset()
    supports_weighting = False
    valid_keys = []
    verify_item_name = False
    verify_location_name = False
    convert_name_groups = False

class ItemSet(OptionSet):
    verify_item_name = True
    convert_name_groups = True

class OptionList(Option):
    default = ()
    supports_weighting = False
    valid_keys = []
    verify_item_name = False
    verify_location_name = False
    convert_name_groups = False

class OptionCounter(Option):
    default = {}
    supports_weighting = False
    valid_keys = []
    verify_item_name = False
    verify_location_name = False
    convert_name_groups = False
    min = None
    max = None

class ItemDict(OptionCounter):
    verify_item_name = True

class OptionGroup(typing.NamedTuple):
    name: str
    options: list
    start_collapsed: bool = False
"#,
        )
        .unwrap();

        fs::write(
            worlds_dir.join("LauncherComponents.py"),
            r#"from enum import Enum
class Type(str, Enum):
    TOOL = "TOOL"
    MISC = "MISC"
    CLIENT = "CLIENT"
    ADJUSTER = "ADJUSTER"
    HIDDEN = "HIDDEN"
class SuffixIdentifier:
    def __init__(self, *args): self.suffixes = args
class Component:
    def __init__(self, display_name, **kw):
        self.display_name = display_name
        self.type = kw.get("component_type", Type.MISC)
        self.file_identifier = None
        self.icon = "icon"
        self.description = kw.get("description", "")
icon_paths = {}
components = []
"#,
        )
        .unwrap();

        fs::write(
            worlds_dir.join("AutoWorld.py"),
            r#"from Options import (
    Choice, FreeText, ItemDict, ItemSet, NamedRange, Option, OptionGroup,
    OptionList, Range, TextChoice, Toggle, Visibility,
)

class ProgBalancing(NamedRange):
    """Balance progression items."""
    display_name = "Progression Balancing"
    range_start = 0
    range_end = 99
    default = 50
    special_range_names = {"disabled": 0, "normal": 50, "extreme": 99}

class Crystals(Range):
    """Crystals for tower."""
    display_name = "Crystals"
    range_start = 0
    range_end = 7
    default = 7

class DeathLink(Toggle):
    """Share deaths."""
    display_name = "Death Link"
    default = 0

class Mode(Choice):
    """World state."""
    display_name = "World State"
    name_lookup = {0: "standard", 1: "open"}
    default = 1

class BossShuffle(TextChoice):
    """Boss shuffle mode."""
    display_name = "Boss Shuffle"
    name_lookup = {0: "none", 1: "full"}
    default = 0

class SeedNote(FreeText):
    """Custom note."""
    display_name = "Seed Note"
    default = "hello"

class LocalItems(ItemSet):
    """Local items."""
    display_name = "Local Items"
    default = frozenset(["Sword"])

class PriorityTags(OptionList):
    """Ordered tags."""
    display_name = "Priority Tags"
    valid_keys = ["Early", "Late"]
    default = ["Early"]

class StartInv(ItemDict):
    """Starting items."""
    display_name = "Start Inventory"
    min = 0
    max = 99
    default = {"Bow": 1}

class CustomUnsupported(Option):
    """Exotic custom option."""
    display_name = "Custom Exotic"
    visibility = Visibility.template | Visibility.complex_ui
    supports_weighting = False
    default = {"a": 1}

class HiddenRemoved(FreeText):
    visibility = Visibility.none
    default = ""

class MockOptionsDC:
    type_hints = {
        "progression_balancing": ProgBalancing,
        "crystals": Crystals,
        "death_link": DeathLink,
        "mode": Mode,
        "boss_shuffle": BossShuffle,
        "seed_note": SeedNote,
        "local_items": LocalItems,
        "priority_tags": PriorityTags,
        "start_inventory": StartInv,
        "custom_exotic": CustomUnsupported,
        "removed_opt": HiddenRemoved,
    }

class MockWeb:
    options_page = True
    option_groups = [
        OptionGroup("Item & Location Options", [LocalItems, PriorityTags, StartInv], True)
    ]
    options_presets = {
        "Fast": {"crystals": 3, "death_link": True}
    }

class MockVersion:
    def as_simple_string(self): return "1.2.3"

class RichWorld:
    hidden = False
    game = "Rich Test Game"
    world_version = MockVersion()
    web = MockWeb()
    options_dataclass = MockOptionsDC
    item_name_to_id = {"Sword": 1, "Bow": 2, "Shield": 3}
    item_name_groups = {"Weapons": {"Sword", "Bow"}}
    location_name_to_id = {"Chest A": 1, "Boss Room": 2}
    location_name_groups = {"Dungeons": {"Boss Room"}}

class ExternalWeb:
    options_page = "games/ExternalGame/player-options"
    option_groups = []
    options_presets = {}

class ExternalWorld:
    hidden = False
    game = "External Web Game"
    world_version = None
    web = ExternalWeb()
    options_dataclass = None
    item_name_to_id = {}
    item_name_groups = {}
    location_name_to_id = {}
    location_name_groups = {}

class HiddenWorld:
    hidden = True
    game = "Secret Hidden"

class AutoWorldRegister:
    world_types = {
        "Rich Test Game": RichWorld,
        "External Web Game": ExternalWorld,
        "Secret Hidden": HiddenWorld,
    }
"#,
        )
        .unwrap();

        fs::write(
            worlds_dir.join("__init__.py"),
            "from . import LauncherComponents, AutoWorld\nfailed_world_loads = {}\n",
        )
        .unwrap();

        let install = ApInstall {
            root: root.clone(),
            mode: InstallMode::Source,
            version: "0.0.0".into(),
            user_path: root.clone(),
            python_exe: Some(py),
        };
        let icons_dir = tmp.path().join("icons");
        let options_path = tmp.path().join("options_schema.json");
        let index = run_discovery_with_options(&install, &icons_dir, Some(&options_path))
            .expect("discovery with options schema should succeed");

        let schema = load_options_schema(&options_path).expect("options_schema.json must load");
        assert_eq!(schema.schema_version, CACHE_SCHEMA_VERSION);
        assert_eq!(schema.fingerprint, index.fingerprint);
        assert_eq!(schema.games.len(), 2, "HiddenWorld must be skipped");

        let ext = schema.find_game("External Web Game").unwrap();
        assert_eq!(
            ext.options_page,
            OptionsPage::ExternalUrl("https://archipelago.gg/games/ExternalGame/player-options".into())
        );

        let rich = schema.find_game("Rich Test Game").unwrap();
        assert_eq!(rich.options_page, OptionsPage::BuiltIn);
        assert_eq!(rich.world_version.as_deref(), Some("1.2.3"));
        assert_eq!(rich.items, vec!["Bow", "Shield", "Sword"]);
        assert_eq!(rich.item_groups, vec!["Weapons"]);
        assert_eq!(rich.locations, vec!["Boss Room", "Chest A"]);
        assert_eq!(rich.location_groups, vec!["Dungeons"]);
        assert!(rich.presets.contains_key("Fast"));

        // Groups: Game Options first, then Item & Location Options
        assert_eq!(rich.groups.len(), 2);
        assert_eq!(rich.groups[0].name, "Game Options");
        assert_eq!(rich.groups[1].name, "Item & Location Options");
        assert!(rich.groups[1].start_collapsed);

        // Verify all 9 option kinds + Unsupported, and HiddenRemoved skipped
        assert!(rich.find_option("removed_opt").is_none());
        assert!(matches!(rich.find_option("progression_balancing").unwrap().kind, OptionKind::NamedRange { default_int: 50, .. }));
        assert!(matches!(rich.find_option("crystals").unwrap().kind, OptionKind::Range { range_start: 0, range_end: 7, default: 7 }));
        assert!(matches!(rich.find_option("death_link").unwrap().kind, OptionKind::Toggle { default: false }));
        assert!(matches!(rich.find_option("mode").unwrap().kind, OptionKind::Choice { .. }));
        assert!(matches!(rich.find_option("boss_shuffle").unwrap().kind, OptionKind::TextChoice { .. }));
        let seed_note = rich.find_option("seed_note").unwrap();
        assert!(!seed_note.can_randomize, "FreeText cannot be randomized");
        assert!(matches!(seed_note.kind, OptionKind::FreeText { ref default } if default == "hello"));
        assert!(matches!(rich.find_option("local_items").unwrap().kind, OptionKind::OptionSet { verify_item_name: true, convert_name_groups: true, .. }));
        assert!(matches!(rich.find_option("priority_tags").unwrap().kind, OptionKind::OptionList { .. }));
        assert!(matches!(rich.find_option("start_inventory").unwrap().kind, OptionKind::OptionCounter { verify_item_name: true, min: Some(0), max: Some(99), .. }));
        let exotic = rich.find_option("custom_exotic").unwrap();
        assert!(!exotic.visibility_simple_ui);
        assert!(exotic.visibility_complex_ui);
        assert!(matches!(exotic.kind, OptionKind::Unsupported { ref type_name, .. } if type_name == "CustomUnsupported"));
    }
}
