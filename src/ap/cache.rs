//! Atomic JSON cache read/write with schema versioning and corrupt-cache recovery.

use std::fs;
use std::path::{Path, PathBuf};

use crate::ap::{CACHE_SCHEMA_VERSION, CachedIndex};

pub fn default_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("archipelago-rune-launcher")
}

pub fn default_cache_file() -> PathBuf {
    default_cache_dir().join("cache.json")
}

pub fn default_options_schema_file() -> PathBuf {
    default_cache_dir().join("options_schema.json")
}

pub fn default_icons_dir() -> PathBuf {
    default_cache_dir().join("icons")
}

/// Atomically writes `bytes` to `path` using a sibling temp file + rename (Windows-safe).
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create dir '{}': {e}", parent.display()))?;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("tmp");
    let tmp_path = path.with_extension(format!("{ext}.tmp.{}", std::process::id()));
    fs::write(&tmp_path, bytes)
        .map_err(|e| format!("Failed to write temp file '{}': {e}", tmp_path.display()))?;
    #[cfg(target_os = "windows")]
    {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed to rename file into '{}': {e}", path.display())
    })?;
    Ok(())
}

/// Reads and validates the cached index. Returns `None` if missing, corrupt, or schema mismatched.
pub fn load_cache(path: &Path) -> Option<CachedIndex> {
    let text = fs::read_to_string(path).ok()?;
    let parsed: CachedIndex = serde_json::from_str(&text).ok()?;
    if parsed.schema_version != CACHE_SCHEMA_VERSION {
        return None;
    }
    Some(parsed)
}

/// Atomically writes `index` to `path` using a sibling temp file + rename.
pub fn save_cache(path: &Path, index: &CachedIndex) -> Result<(), String> {
    let json = serde_json::to_string_pretty(index)
        .map_err(|e| format!("Failed to serialize cache: {e}"))?;
    atomic_write_bytes(path, json.as_bytes())
}

/// Removes the cache file if present.
pub fn invalidate_cache(path: &Path) {
    let _ = fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ap::{ApInstall, ComponentEntry, ComponentType, InstallMode};
    use std::collections::BTreeMap;

    #[test]
    fn cache_roundtrip_and_corrupt_fallback() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_path = tmp.path().join("cache.json");

        let index = CachedIndex {
            schema_version: CACHE_SCHEMA_VERSION,
            fingerprint: "abc123".into(),
            ap_install: ApInstall {
                root: PathBuf::from("/tmp/ap"),
                mode: InstallMode::Source,
                version: "0.6.4".into(),
                user_path: PathBuf::from("/tmp/ap"),
                python_exe: Some(PathBuf::from("/usr/bin/python3")),
            },
            indexed_at_unix: 1_700_000_000,
            components: vec![ComponentEntry {
                display_name: "Text Client".into(),
                description: "Connect to a multiworld using the text client.".into(),
                component_type: ComponentType::Client,
                script_name: Some("CommonClient".into()),
                frozen_name: Some("ArchipelagoTextClient".into()),
                cli: false,
                icon_key: "icon".into(),
                icon_path: None,
                game_name: None,
                supports_uri: false,
                suffixes: vec![],
                has_custom_file_identifier: false,
                has_func: true,
            }],
            failed_world_loads: BTreeMap::from([("broken".into(), "Traceback...".into())]),
        };

        save_cache(&cache_path, &index).unwrap();
        let loaded = load_cache(&cache_path).expect("valid cache should load");
        assert_eq!(loaded, index);

        // Corrupt JSON falls back cleanly to None
        fs::write(&cache_path, b"{ not valid json").unwrap();
        assert!(load_cache(&cache_path).is_none());

        // Wrong schema version falls back cleanly to None
        let mut wrong = index.clone();
        wrong.schema_version = 999;
        save_cache(&cache_path, &wrong).unwrap();
        assert!(load_cache(&cache_path).is_none());
    }
}
