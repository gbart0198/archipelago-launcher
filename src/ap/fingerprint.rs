//! Fast (<2ms) metadata-only `blake3` filesystem fingerprinting for cache validity.

use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::ap::{ApInstall, CACHE_SCHEMA_VERSION, InstallMode};

/// Computes a deterministic blake3 hex fingerprint for an Archipelago installation and its worlds.
pub fn compute_fingerprint(install: &ApInstall) -> String {
    let mut hasher = blake3::Hasher::new();

    hasher.update(b"ap-rune-fp-v1\0");
    hasher.update(&CACHE_SCHEMA_VERSION.to_le_bytes());
    hasher.update(install.root.to_string_lossy().as_bytes());
    hasher.update(b"\0");
    hasher.update(install.mode.label().as_bytes());
    hasher.update(b"\0");
    hasher.update(install.user_path.to_string_lossy().as_bytes());
    hasher.update(b"\0");

    // Core version indicators
    match install.mode {
        InstallMode::Frozen => {
            hash_file_contents_or_meta(&mut hasher, &install.root.join("manifest.json"));
            hash_file_contents_or_meta(
                &mut hasher,
                &install.root.join("Contents").join("Resources").join("manifest.json"),
            );
            if let Some(exe) = install.launcher_executable() {
                hash_file_meta(&mut hasher, &exe);
            }
        }
        InstallMode::AppImage => {
            hash_file_meta(&mut hasher, &install.root);
        }
        InstallMode::Source => {
            hash_file_meta(&mut hasher, &install.root.join("Utils.py"));
            hash_file_meta(&mut hasher, &install.root.join("worlds").join("LauncherComponents.py"));
            hash_file_meta(&mut hasher, &install.root.join("worlds").join("__init__.py"));
            hash_git_head(&mut hasher, &install.root);
        }
    }

    // Sorted directory listings for built-in and custom worlds
    hasher.update(b"builtin-worlds\0");
    hash_dir_entries(&mut hasher, &install.builtin_worlds_dir());

    hasher.update(b"user-worlds\0");
    hash_dir_entries(&mut hasher, &install.user_worlds_dir());

    hasher.finalize().to_hex().to_string()
}

fn hash_file_contents_or_meta(hasher: &mut blake3::Hasher, path: &Path) {
    hasher.update(b"file-content:");
    hasher.update(path.to_string_lossy().as_bytes());
    hasher.update(b"\0");
    if let Ok(bytes) = fs::read(path) {
        hasher.update(b"present:");
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    } else {
        hasher.update(b"missing");
    }
    hasher.update(b"\0");
}

fn hash_file_meta(hasher: &mut blake3::Hasher, path: &Path) {
    hasher.update(b"meta:");
    hasher.update(path.to_string_lossy().as_bytes());
    hasher.update(b"\0");
    match fs::metadata(path) {
        Ok(meta) => {
            hasher.update(&meta.len().to_le_bytes());
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0u128, |d| d.as_nanos());
            hasher.update(&mtime.to_le_bytes());
            hasher.update(&[u8::from(meta.is_dir())]);
        }
        Err(_) => {
            hasher.update(b"missing");
        }
    }
    hasher.update(b"\0");
}

fn hash_git_head(hasher: &mut blake3::Hasher, root: &Path) {
    let git_dir = root.join(".git");
    let head_path = git_dir.join("HEAD");
    hasher.update(b"git-head\0");
    if let Ok(head) = fs::read_to_string(&head_path) {
        let trimmed = head.trim();
        hasher.update(trimmed.as_bytes());
        hasher.update(b"\0");
        if let Some(ref_rel) = trimmed.strip_prefix("ref: ") {
            let ref_file = git_dir.join(ref_rel.trim());
            if let Ok(commit) = fs::read_to_string(&ref_file) {
                hasher.update(commit.trim().as_bytes());
            } else {
                hash_file_meta(hasher, &git_dir.join("packed-refs"));
            }
        }
    }
    hasher.update(b"\0");
}

fn hash_dir_entries(hasher: &mut blake3::Hasher, dir: &Path) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        hasher.update(b"dir-missing\0");
        return;
    };
    let mut entries: Vec<(String, u64, u128, bool)> = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "__pycache__" {
            continue;
        }
        // Ignore our own internal bridge apworld so provisioning it doesn't thrash cache loops
        if name == "ap_rune_bridge.apworld" {
            continue;
        }
        let (size, mtime, is_dir) = match entry.metadata() {
            Ok(meta) => {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0u128, |d| d.as_nanos());
                (meta.len(), mtime, meta.is_dir())
            }
            Err(_) => (0, 0, false),
        };
        entries.push((name, size, mtime, is_dir));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    hasher.update(&(entries.len() as u64).to_le_bytes());
    for (name, size, mtime, is_dir) in entries {
        hasher.update(name.as_bytes());
        hasher.update(b"\0");
        hasher.update(&size.to_le_bytes());
        hasher.update(&mtime.to_le_bytes());
        hasher.update(&[u8::from(is_dir)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_deterministic_and_invalidates_on_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        fs::write(root.join("manifest.json"), br#"{"version":[0,6,2]}"#).unwrap();
        fs::create_dir_all(root.join("lib").join("worlds")).unwrap();
        fs::create_dir_all(root.join("custom_worlds")).unwrap();

        let install = ApInstall {
            root: root.clone(),
            mode: InstallMode::Frozen,
            version: "0.6.2".into(),
            user_path: root.clone(),
            python_exe: None,
        };

        let fp1 = compute_fingerprint(&install);
        let fp2 = compute_fingerprint(&install);
        assert_eq!(fp1, fp2);

        // Changing manifest.json invalidates fingerprint
        fs::write(root.join("manifest.json"), br#"{"version":[0,6,3]}"#).unwrap();
        let fp3 = compute_fingerprint(&install);
        assert_ne!(fp1, fp3);

        // Adding a custom .apworld invalidates fingerprint
        fs::write(root.join("custom_worlds").join("cool_game.apworld"), b"fakezip").unwrap();
        let fp4 = compute_fingerprint(&install);
        assert_ne!(fp3, fp4);

        // Provisioning ap_rune_bridge.apworld does not churn fingerprint
        fs::write(root.join("custom_worlds").join("ap_rune_bridge.apworld"), b"bridge").unwrap();
        let fp5 = compute_fingerprint(&install);
        assert_eq!(fp4, fp5);
    }
}
