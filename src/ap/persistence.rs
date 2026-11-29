//! Persistence parity with Archipelago's `_persistent_storage.yaml` and launcher-specific `state.json`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_yaml::{Mapping, Value};

use crate::ap::ComponentType;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FilterCategory {
    #[default]
    All,
    Client,
    Tool,
    Adjuster,
    Misc,
    Favorites,
}

impl FilterCategory {
    pub const ALL_CATEGORIES: [FilterCategory; 6] = [
        FilterCategory::All,
        FilterCategory::Client,
        FilterCategory::Tool,
        FilterCategory::Adjuster,
        FilterCategory::Misc,
        FilterCategory::Favorites,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Client => "Client",
            Self::Tool => "Tool",
            Self::Adjuster => "Adjuster",
            Self::Misc => "Misc",
            Self::Favorites => "Favorites",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::All => "filter-all",
            Self::Client => "filter-client",
            Self::Tool => "filter-tool",
            Self::Adjuster => "filter-adjuster",
            Self::Misc => "filter-misc",
            Self::Favorites => "filter-favorites",
        }
    }

    /// Serializes to exact Archipelago `_persistent_storage.yaml` `launcher.filter` format.
    pub fn to_ap_filter_string(self) -> &'static str {
        match self {
            Self::All => "CLIENT, TOOL, ADJUSTER, MISC",
            Self::Client => "CLIENT",
            Self::Tool => "TOOL",
            Self::Adjuster => "ADJUSTER",
            Self::Misc => "MISC",
            Self::Favorites => "favorites",
        }
    }

    /// Parses Archipelago's `_persistent_storage.yaml` `launcher.filter` value.
    pub fn from_ap_filter_string(raw: &str) -> Self {
        let parts: Vec<&str> = raw.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        if parts.is_empty() || parts.len() > 1 {
            return Self::All;
        }
        match parts[0] {
            "favorites" => Self::Favorites,
            other => match ComponentType::from_ap_name(other) {
                Some(ComponentType::Client) => Self::Client,
                Some(ComponentType::Tool) => Self::Tool,
                Some(ComponentType::Adjuster) => Self::Adjuster,
                Some(ComponentType::Misc) => Self::Misc,
                _ => Self::All,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ApPersistentLauncherState {
    pub favorites: Vec<String>,
    pub filter: Option<FilterCategory>,
}

/// Launcher-specific persistent config stored in `<config_dir>/archipelago-rune-launcher/state.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherConfig {
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub filter: FilterCategory,
    /// Explicitly pinned AP installation root; if `Some`, auto-switch to newer versions is suppressed.
    #[serde(default)]
    pub pinned_ap_path: Option<PathBuf>,
    /// Last active AP installation root.
    #[serde(default)]
    pub active_ap_path: Option<PathBuf>,
    /// Last seen Archipelago version string (used to detect upgrades & trigger migrations).
    #[serde(default)]
    pub last_seen_version: Option<String>,
    /// Whether to automatically switch to strictly newer detected AP installations.
    #[serde(default = "default_true")]
    pub auto_switch_newer: bool,
    /// Whether to automatically extract newly downloaded Archipelago release archives.
    #[serde(default = "default_true")]
    pub auto_extract_archives: bool,
    /// Extra user-configured watch directories for auto-update discovery.
    #[serde(default)]
    pub watch_dirs: Vec<PathBuf>,
    /// Whether the user opted into OS `archipelago://` / file handler registration.
    #[serde(default)]
    pub uri_handlers_opted_in: bool,
}

fn default_true() -> bool {
    true
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            favorites: Vec::new(),
            filter: FilterCategory::All,
            pinned_ap_path: None,
            active_ap_path: None,
            last_seen_version: None,
            auto_switch_newer: true,
            auto_extract_archives: true,
            watch_dirs: Vec::new(),
            uri_handlers_opted_in: false,
        }
    }
}

pub fn default_config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("archipelago-rune-launcher")
}

pub fn default_state_file() -> PathBuf {
    default_config_dir().join("state.json")
}

pub fn load_launcher_config(path: &Path) -> LauncherConfig {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<LauncherConfig>(&s).ok())
        .unwrap_or_default()
}

pub fn save_launcher_config(path: &Path, cfg: &LauncherConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config dir '{}': {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Failed to serialize launcher config: {e}"))?;
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    fs::write(&tmp, json.as_bytes())
        .map_err(|e| format!("Failed to write temp config '{}': {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to save config '{}': {e}", path.display())
    })?;
    Ok(())
}

/// Reads `launcher.favorites` and `launcher.filter` from `<user_path>/_persistent_storage.yaml`.
pub fn read_ap_persistent_storage(yaml_path: &Path) -> ApPersistentLauncherState {
    let Ok(content) = fs::read_to_string(yaml_path) else {
        return ApPersistentLauncherState::default();
    };
    let Ok(Value::Mapping(root)) = serde_yaml::from_str::<Value>(&content) else {
        return ApPersistentLauncherState::default();
    };
    let Some(Value::Mapping(launcher)) = root.get(Value::String("launcher".into())) else {
        return ApPersistentLauncherState::default();
    };

    let favorites = match launcher.get(Value::String("favorites".into())) {
        Some(Value::Sequence(seq)) => seq
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    };

    let filter = launcher
        .get(Value::String("filter".into()))
        .and_then(Value::as_str)
        .map(FilterCategory::from_ap_filter_string);

    ApPersistentLauncherState { favorites, filter }
}

/// Non-destructively updates ONLY `launcher.favorites` and `launcher.filter` in
/// `_persistent_storage.yaml`, preserving every other top-level and `launcher.*` key.
pub fn write_ap_persistent_storage(
    yaml_path: &Path,
    favorites: &[String],
    filter: FilterCategory,
) -> Result<(), String> {
    let mut root_map = if yaml_path.is_file() {
        let content = fs::read_to_string(yaml_path)
            .map_err(|e| format!("Failed to read '{}': {e}", yaml_path.display()))?;
        match serde_yaml::from_str::<Value>(&content) {
            Ok(Value::Mapping(map)) => map,
            Ok(Value::Null) => Mapping::new(),
            Ok(_) => Mapping::new(),
            Err(e) => {
                return Err(format!(
                    "Refusing to overwrite unparseable _persistent_storage.yaml '{}': {e}",
                    yaml_path.display()
                ));
            }
        }
    } else {
        Mapping::new()
    };

    let launcher_key = Value::String("launcher".into());
    let mut launcher_map = match root_map.get(&launcher_key) {
        Some(Value::Mapping(m)) => m.clone(),
        _ => Mapping::new(),
    };

    let fav_seq = Value::Sequence(
        favorites
            .iter()
            .map(|f| Value::String(f.clone()))
            .collect(),
    );
    launcher_map.insert(Value::String("favorites".into()), fav_seq);
    launcher_map.insert(
        Value::String("filter".into()),
        Value::String(filter.to_ap_filter_string().to_owned()),
    );
    root_map.insert(launcher_key, Value::Mapping(launcher_map));

    let serialized = serde_yaml::to_string(&Value::Mapping(root_map))
        .map_err(|e| format!("Failed to serialize _persistent_storage.yaml: {e}"))?;

    if let Some(parent) = yaml_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create dir '{}': {e}", parent.display()))?;
    }
    let tmp = yaml_path.with_extension(format!("yaml.tmp.{}", std::process::id()));
    fs::write(&tmp, serialized.as_bytes())
        .map_err(|e| format!("Failed to write temp yaml '{}': {e}", tmp.display()))?;
    fs::rename(&tmp, yaml_path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to replace '{}': {e}", yaml_path.display())
    })?;
    Ok(())
}

/// Merges `_persistent_storage.yaml` into `LauncherConfig` on startup if config has no favorites yet.
pub fn sync_from_ap_storage(cfg: &mut LauncherConfig, ap_user_path: &Path) {
    let yaml_path = ap_user_path.join("_persistent_storage.yaml");
    let ap_state = read_ap_persistent_storage(&yaml_path);
    if cfg.favorites.is_empty() && !ap_state.favorites.is_empty() {
        cfg.favorites = ap_state.favorites;
    }
    if cfg.filter == FilterCategory::All {
        if let Some(f) = ap_state.filter {
            cfg.filter = f;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persistent_yaml_non_destructive_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let yaml_path = tmp.path().join("_persistent_storage.yaml");

        // Pre-populate with unrelated AP client data and an existing launcher key
        let initial = r#"
client:
  last_server: archipelago.gg:38281
  window_size:
    - 1024
    - 768
launcher:
  custom_flag: true
  favorites:
    - Text Client
  filter: CLIENT
"#;
        fs::write(&yaml_path, initial).unwrap();

        let loaded = read_ap_persistent_storage(&yaml_path);
        assert_eq!(loaded.favorites, vec!["Text Client".to_owned()]);
        assert_eq!(loaded.filter, Some(FilterCategory::Client));

        // Update favorites and filter
        write_ap_persistent_storage(
            &yaml_path,
            &["Text Client".into(), "Host".into()],
            FilterCategory::Favorites,
        )
        .unwrap();

        // Reload raw YAML and verify unrelated sections & keys were preserved
        let raw = fs::read_to_string(&yaml_path).unwrap();
        let val: Value = serde_yaml::from_str(&raw).unwrap();
        assert_eq!(
            val["client"]["last_server"].as_str(),
            Some("archipelago.gg:38281")
        );
        assert_eq!(val["launcher"]["custom_flag"].as_bool(), Some(true));

        let reloaded = read_ap_persistent_storage(&yaml_path);
        assert_eq!(reloaded.favorites, vec!["Text Client".to_owned(), "Host".to_owned()]);
        assert_eq!(reloaded.filter, Some(FilterCategory::Favorites));
    }
}
