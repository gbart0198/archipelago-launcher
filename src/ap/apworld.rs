//! Native `.apworld` validation & installation (parity with `LauncherComponents._install_apworld`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::ap::ApInstall;
use crate::ap::archive::ZipArchive;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledApWorld {
    pub module_name: String,
    pub source: PathBuf,
    pub target: PathBuf,
    pub already_existed: bool,
}

/// Validates and installs an `.apworld` file into the AP installation's user worlds folder.
pub fn install_apworld(install: &ApInstall, source_path: &Path) -> Result<InstalledApWorld, String> {
    let source_str = source_path.to_string_lossy();
    if !source_str.ends_with(".apworld") {
        return Err(format!(
            "Wrong file format, looking for .apworld. File identified: {}",
            source_path.display()
        ));
    }

    let stem = source_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();

    let archive = ZipArchive::from_file(source_path)
        .map_err(|_| "Archive appears invalid or damaged.".to_owned())?;

    let directories = archive.top_level_directories();
    let module_name = if directories.len() == 1 && stem.contains(&directories[0]) {
        directories[0].clone()
    } else {
        return Err("APWorld appears to be invalid or damaged. (expected a single directory)".to_owned());
    };

    let init_entry = format!("{module_name}/__init__.py");
    if !archive.contains(&init_entry) {
        return Err("Archive appears to not be an apworld. (missing __init__.py)".to_owned());
    }
    // Verify we can actually read/inflate __init__.py (catches corrupt zip payload)
    archive
        .read_entry(&init_entry)
        .map_err(|_| "Archive appears invalid or damaged.".to_owned())?;

    let user_worlds = install.user_worlds_dir();
    fs::create_dir_all(&user_worlds)
        .map_err(|_| "Custom Worlds directory appears to not be writable.".to_owned())?;

    // Check if source is already the exact same file inside built-in or user worlds
    let src_canon = fs::canonicalize(source_path).ok();
    for check_dir in [install.builtin_worlds_dir(), user_worlds.clone()] {
        if let Ok(entries) = fs::read_dir(&check_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if let (Some(sc), Ok(pc)) = (&src_canon, fs::canonicalize(&p)) {
                    if sc == &pc {
                        return Err(format!("APWorld is already installed at {}.", p.display()));
                    }
                }
            }
        }
    }

    let target = user_worlds.join(format!("{module_name}.apworld"));
    let already_existed = target.exists();
    fs::copy(source_path, &target)
        .map_err(|e| format!("Failed to copy APWorld to '{}': {e}", target.display()))?;

    Ok(InstalledApWorld {
        module_name,
        source: source_path.to_path_buf(),
        target,
        already_existed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ap::InstallMode;
    use crate::ap::archive::write_zip_bytes;

    fn test_install(root: &Path) -> ApInstall {
        fs::create_dir_all(root.join("worlds")).unwrap();
        fs::create_dir_all(root.join("custom_worlds")).unwrap();
        ApInstall {
            root: root.to_path_buf(),
            mode: InstallMode::Source,
            version: "0.6.4".into(),
            user_path: root.to_path_buf(),
            python_exe: None,
        }
    }

    #[test]
    fn installs_valid_apworld_and_rejects_invalid_cases() {
        let tmp = tempfile::tempdir().unwrap();
        let install = test_install(&tmp.path().join("ap"));
        let dl = tmp.path().join("downloads");
        fs::create_dir_all(&dl).unwrap();

        // 1. Wrong extension
        let wrong_ext = dl.join("foo.zip");
        fs::write(&wrong_ext, b"zip").unwrap();
        assert!(install_apworld(&install, &wrong_ext).unwrap_err().contains("Wrong file format"));

        // 2. Multi-dir zip
        let multi = dl.join("mygame.apworld");
        let bytes = write_zip_bytes(&[
            ("mygame/__init__.py", b""),
            ("other/__init__.py", b""),
        ])
        .unwrap();
        fs::write(&multi, bytes).unwrap();
        assert!(install_apworld(&install, &multi).unwrap_err().contains("expected a single directory"));

        // 3. Missing __init__.py
        let no_init = dl.join("mygame.apworld");
        let bytes = write_zip_bytes(&[("mygame/readme.txt", b"hi")]).unwrap();
        fs::write(&no_init, bytes).unwrap();
        assert!(install_apworld(&install, &no_init).unwrap_err().contains("missing __init__.py"));

        // 4. Valid apworld (versioned filename containing dir name)
        let valid = dl.join("mygame_v1.2.apworld");
        let bytes = write_zip_bytes(&[
            ("mygame/__init__.py", b"# world"),
            ("mygame/archipelago.json", br#"{"game":"My Game"}"#),
        ])
        .unwrap();
        fs::write(&valid, bytes).unwrap();
        let res = install_apworld(&install, &valid).unwrap();
        assert_eq!(res.module_name, "mygame");
        assert_eq!(res.target, install.user_worlds_dir().join("mygame.apworld"));
        assert!(res.target.is_file());
        assert!(!res.already_existed);

        // 5. Same-file rejection
        assert!(install_apworld(&install, &res.target).unwrap_err().contains("already installed"));
    }
}
