//! Automatic Archipelago installation discovery, version comparison, and zero-touch update handling.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ap::archive::{ZipArchive, extract_tar_gz};
use crate::ap::persistence::LauncherConfig;
use crate::ap::{ApInstall, ApVersion, InstallMode};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedInstall {
    pub install: ApInstall,
    pub parsed_version: ApVersion,
    pub source_note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryScan {
    pub active: Option<ApInstall>,
    pub all_detected: Vec<DetectedInstall>,
    pub switched_from: Option<(String, PathBuf)>,
    pub extracted_archive: Option<String>,
}

pub fn managed_versions_dir() -> PathBuf {
    dirs::data_local_dir()
        .or_else(dirs::data_dir)
        .unwrap_or_else(std::env::temp_dir)
        .join("archipelago-rune-launcher")
        .join("versions")
}

/// Computes Archipelago's `user_path` for a given installation root and mode, matching `Utils.user_path()`.
pub fn resolve_ap_user_path(root: &Path, mode: InstallMode) -> PathBuf {
    let is_macos_frozen = cfg!(target_os = "macos") && mode != InstallMode::Source;
    if mode == InstallMode::Source && is_dir_writable(root) {
        return root.to_path_buf();
    }
    if mode == InstallMode::Frozen && !is_macos_frozen && is_dir_writable(root) {
        return root.to_path_buf();
    }
    ap_home_data_dir().unwrap_or_else(|| root.to_path_buf())
}

fn ap_home_data_dir() -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs::home_dir().map(|h| h.join(".local").join("share")))?;
        Some(base.join("Archipelago"))
    } else if cfg!(target_os = "macos") {
        dirs::data_dir().map(|d| d.join("Archipelago"))
    } else {
        dirs::data_local_dir().map(|d| d.join("Archipelago"))
    }
}

fn is_dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".ap_rune_write_probe_{}", std::process::id()));
    match fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Inspects a candidate directory or AppImage file to see if it is a valid Archipelago install.
pub fn inspect_install_candidate(path: &Path) -> Option<ApInstall> {
    // 1. Linux AppImage file
    if path.is_file() {
        let name = path.file_name()?.to_string_lossy();
        if name.contains("Archipelago") && name.ends_with(".AppImage") {
            let version = extract_version_from_name(&name)
                .map(|v| v.to_string())
                .unwrap_or_else(|| "0.0.0".into());
            let user_path = resolve_ap_user_path(path, InstallMode::AppImage);
            return Some(ApInstall {
                root: path.to_path_buf(),
                mode: InstallMode::AppImage,
                version,
                user_path,
                python_exe: None,
            });
        }
        return None;
    }

    if !path.is_dir() {
        return None;
    }

    // 2. Frozen installation (Windows / Linux folder / macOS .app bundle)
    let frozen_markers = [
        path.join("ArchipelagoLauncher.exe"),
        path.join("ArchipelagoLauncher"),
        path.join("Contents").join("MacOS").join("ArchipelagoLauncher"),
    ];
    if frozen_markers.iter().any(|p| p.is_file()) {
        let version = read_manifest_version(&path.join("manifest.json"))
            .or_else(|| read_manifest_version(&path.join("Contents").join("Resources").join("manifest.json")))
            .or_else(|| {
                path.file_name()
                    .and_then(|n| extract_version_from_name(&n.to_string_lossy()))
                    .map(|v| v.to_string())
            })
            .unwrap_or_else(|| "0.0.0".into());
        let user_path = resolve_ap_user_path(path, InstallMode::Frozen);
        return Some(ApInstall {
            root: path.to_path_buf(),
            mode: InstallMode::Frozen,
            version,
            user_path,
            python_exe: None,
        });
    }

    // 3. Source checkout (Launcher.py + worlds/LauncherComponents.py + Utils.py)
    if path.join("Launcher.py").is_file()
        && path.join("worlds").join("LauncherComponents.py").is_file()
        && path.join("Utils.py").is_file()
    {
        let version = read_source_utils_version(&path.join("Utils.py"))
            .unwrap_or_else(|| "0.0.0".into());
        let user_path = resolve_ap_user_path(path, InstallMode::Source);
        let python_exe = detect_python_for_source(path);
        return Some(ApInstall {
            root: path.to_path_buf(),
            mode: InstallMode::Source,
            version,
            user_path,
            python_exe,
        });
    }

    None
}

/// Parses `"version": [0, 6, 4]` or `"version": "0.6.4"` from Archipelago's `manifest.json`.
pub fn read_manifest_version(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&text).ok()?;
    match val.get("version")? {
        serde_json::Value::Array(arr) if arr.len() >= 2 => {
            let major = arr.first()?.as_u64()? as u32;
            let minor = arr.get(1)?.as_u64()? as u32;
            let patch = arr.get(2).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            Some(ApVersion::new(major, minor, patch).to_string())
        }
        serde_json::Value::String(s) => ApVersion::parse(s).map(|v| v.to_string()),
        _ => None,
    }
}

/// Parses `version_tuple = Version(0, 6, 4)` or `__version__ = "0.6.4"` from `Utils.py`.
pub fn read_source_utils_version(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines().take(120) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("version_tuple") {
            if let Some(idx) = rest.find("Version(") {
                let inner = &rest[idx + 8..];
                let end = inner.find(')').unwrap_or(inner.len());
                let nums: Vec<u32> = inner[..end]
                    .split(',')
                    .filter_map(|p| p.trim().parse::<u32>().ok())
                    .collect();
                if nums.len() >= 2 {
                    return Some(
                        ApVersion::new(nums[0], nums[1], nums.get(2).copied().unwrap_or(0))
                            .to_string(),
                    );
                }
            }
        }
        if let Some(rest) = trimmed.strip_prefix("__version__") {
            if let Some(eq) = rest.find('=') {
                let rhs = rest[eq + 1..].trim().trim_matches(|c| c == '"' || c == '\'');
                if let Some(v) = ApVersion::parse(rhs) {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

/// Extracts version tuple from filenames like `Archipelago_0.6.4_linux-x86_64.AppImage`.
pub fn extract_version_from_name(name: &str) -> Option<ApVersion> {
    let lower = name.to_ascii_lowercase();
    if !lower.contains("archipelago") {
        return None;
    }
    // Look for first digit sequence resembling X.Y or X.Y.Z
    for (idx, ch) in name.char_indices() {
        if ch.is_ascii_digit() {
            if let Some(v) = ApVersion::parse(&name[idx..]) {
                return Some(v);
            }
        }
    }
    None
}

/// Locates the best usable Python interpreter for a source checkout (checking `.venv` / `venv` first).
/// On Windows, skips the Microsoft Store `WindowsApps` app-execution alias stubs that exit 9009.
pub fn detect_python_for_source(root: &Path) -> Option<PathBuf> {
    let venv_candidates = if cfg!(target_os = "windows") {
        [
            root.join(".venv").join("Scripts").join("python.exe"),
            root.join("venv").join("Scripts").join("python.exe"),
        ]
    } else {
        [
            root.join(".venv").join("bin").join("python3"),
            root.join("venv").join("bin").join("python3"),
        ]
    };
    for p in venv_candidates {
        if p.is_file() && is_usable_python(&p) {
            return Some(p);
        }
    }
    let bins: &[&str] = if cfg!(target_os = "windows") {
        &["python.exe", "python3.exe"]
    } else {
        &["python3", "python"]
    };
    for bin in bins {
        for candidate in find_all_on_path(bin) {
            if is_usable_python(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn is_usable_python(path: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let lower = path.to_string_lossy().to_ascii_lowercase();
        if lower.contains(r"\microsoft\windowsapps\") {
            return false;
        }
    }
    let mut cmd = std::process::Command::new(path);
    cmd.arg("--version");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.output().is_ok_and(|o| o.status.success())
}

pub fn find_all_on_path(bin: &str) -> Vec<PathBuf> {
    let Some(path_var) = std::env::var_os("PATH") else {
        return Vec::new();
    };
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(bin))
        .filter(|candidate| candidate.is_file())
        .collect()
}

pub fn find_on_path(bin: &str) -> Option<PathBuf> {
    find_all_on_path(bin).into_iter().next()
}

/// Default directories scanned for side-by-side / newly downloaded Archipelago installations.
pub fn default_watch_dirs(active_root: Option<&Path>, extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs_out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push = |p: PathBuf| {
        if p.is_dir() {
            let key = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
            if seen.insert(key) {
                dirs_out.push(p);
            }
        }
    };

    if let Some(root) = active_root {
        if let Some(parent) = root.parent() {
            push(parent.to_path_buf());
        }
    }
    for p in extra {
        push(p.clone());
    }
    push(managed_versions_dir());

    if cfg!(target_os = "windows") {
        push(PathBuf::from(r"C:\ProgramData\Archipelago"));
        push(PathBuf::from(r"C:\Program Files\Archipelago"));
    }
    if cfg!(target_os = "macos") {
        push(PathBuf::from("/Applications"));
    }
    if let Some(home) = dirs::home_dir() {
        push(home.join("Applications"));
        push(home.join("Archipelago"));
    }
    if let Some(dl) = dirs::download_dir() {
        push(dl);
    }
    dirs_out
}

/// Checks if a filename looks like an incomplete browser download that must be skipped.
pub fn is_incomplete_download(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".part")
        || lower.ends_with(".crdownload")
        || lower.ends_with(".download")
        || lower.ends_with(".tmp")
}

/// Scans `watch_dirs` for newly downloaded Archipelago release archives (`.zip` / `.tar.gz` / `.tgz`)
/// with a strictly newer version than `current_version`, safely extracting them into `managed_dir`.
pub fn maybe_extract_newer_archive(
    watch_dirs: &[PathBuf],
    managed_dir: &Path,
    current_version: &ApVersion,
) -> Option<(DetectedInstall, String)> {
    let mut best_archive: Option<(ApVersion, PathBuf, String)> = None;

    for dir in watch_dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_incomplete_download(&name) {
                continue;
            }
            let lower = name.to_ascii_lowercase();
            let is_archive = lower.starts_with("archipelago")
                && (lower.ends_with(".zip") || lower.ends_with(".tar.gz") || lower.ends_with(".tgz"));
            if !is_archive {
                continue;
            }
            let Some(ver) = extract_version_from_name(&name) else {
                continue;
            };
            if ver <= *current_version {
                continue;
            }
            let better = best_archive.as_ref().is_none_or(|(b, _, _)| ver > *b);
            if better {
                best_archive = Some((ver, path, name));
            }
        }
    }

    let (ver, archive_path, archive_name) = best_archive?;
    let target_dir = managed_dir.join(ver.to_string());

    // Already extracted?
    if let Some(existing) = find_install_in_extracted_dir(&target_dir) {
        return Some((
            DetectedInstall {
                parsed_version: existing.parsed_version(),
                install: existing,
                source_note: format!("Managed ({archive_name})"),
            },
            archive_name,
        ));
    }

    let tmp_extract = managed_dir.join(format!(".extract-{}-{}", ver, std::process::id()));
    let _ = fs::remove_dir_all(&tmp_extract);
    let lower = archive_name.to_ascii_lowercase();
    let extract_res = if lower.ends_with(".zip") {
        ZipArchive::from_file(&archive_path).and_then(|z| z.extract_to(&tmp_extract))
    } else {
        extract_tar_gz(&archive_path, &tmp_extract)
    };

    if extract_res.is_err() {
        let _ = fs::remove_dir_all(&tmp_extract);
        return None;
    }

    let _ = fs::create_dir_all(managed_dir);
    if target_dir.exists() {
        let _ = fs::remove_dir_all(&target_dir);
    }
    if fs::rename(&tmp_extract, &target_dir).is_err() {
        let _ = fs::remove_dir_all(&tmp_extract);
        return None;
    }

    let install = find_install_in_extracted_dir(&target_dir)?;
    ensure_executable_if_needed(&install);
    Some((
        DetectedInstall {
            parsed_version: install.parsed_version(),
            install,
            source_note: format!("Extracted {archive_name}"),
        },
        archive_name,
    ))
}

fn find_install_in_extracted_dir(dir: &Path) -> Option<ApInstall> {
    if let Some(inst) = inspect_install_candidate(dir) {
        return Some(inst);
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(inst) = inspect_install_candidate(&entry.path()) {
                return Some(inst);
            }
        }
    }
    None
}

/// Ensures executable bit (`0o755`) is set on newly detected AppImage or frozen launcher binaries.
pub fn ensure_executable_if_needed(install: &ApInstall) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(exe) = install.launcher_executable() {
            if let Ok(meta) = fs::metadata(&exe) {
                let mode = meta.permissions().mode();
                if mode & 0o111 == 0 {
                    let _ = fs::set_permissions(&exe, fs::Permissions::from_mode(mode | 0o755));
                }
            }
        }
    }
    let _ = install;
}

/// Scans `watch_dirs` (plus explicit/CWD/parent candidates) for all valid Archipelago installations.
pub fn scan_installations(
    explicit_path: Option<&Path>,
    current: Option<&ApInstall>,
    cfg: &LauncherConfig,
) -> DiscoveryScan {
    let mut detected = Vec::new();
    let mut seen_roots = BTreeSet::new();

    fn push_install(
        detected: &mut Vec<DetectedInstall>,
        seen_roots: &mut BTreeSet<PathBuf>,
        inst: ApInstall,
        note: String,
    ) {
        let key = fs::canonicalize(&inst.root).unwrap_or_else(|_| inst.root.clone());
        if seen_roots.insert(key) {
            detected.push(DetectedInstall {
                parsed_version: inst.parsed_version(),
                install: inst,
                source_note: note,
            });
        }
    }

    let add_candidate = |detected: &mut Vec<DetectedInstall>,
                         seen_roots: &mut BTreeSet<PathBuf>,
                         p: &Path,
                         note: &str| {
        if let Some(inst) = inspect_install_candidate(p) {
            push_install(detected, seen_roots, inst, note.to_owned());
        }
    };

    // 1. Explicit CLI/env path
    if let Some(p) = explicit_path {
        add_candidate(&mut detected, &mut seen_roots, p, "Explicit");
    }
    if let Ok(env_path) = std::env::var("ARCHIPELAGO_PATH") {
        if !env_path.trim().is_empty() {
            add_candidate(&mut detected, &mut seen_roots, Path::new(&env_path), "ARCHIPELAGO_PATH");
        }
    }

    // 2. Pinned & current & saved active path
    if let Some(pinned) = &cfg.pinned_ap_path {
        add_candidate(&mut detected, &mut seen_roots, pinned, "Pinned");
    }
    if let Some(cur) = current {
        add_candidate(&mut detected, &mut seen_roots, &cur.root, "Active");
    }
    if let Some(saved) = &cfg.active_ap_path {
        add_candidate(&mut detected, &mut seen_roots, saved, "Saved");
    }

    // 3. Current working directory and its parent (great for running inside an AP repo!)
    if let Ok(cwd) = std::env::current_dir() {
        add_candidate(&mut detected, &mut seen_roots, &cwd, "Workspace");
        if let Some(parent) = cwd.parent() {
            add_candidate(&mut detected, &mut seen_roots, parent, "Parent workspace");
        }
    }

    // 4. Watched directories
    let active_root = current
        .map(|c| c.root.as_path())
        .or(cfg.active_ap_path.as_deref());
    let watch_dirs = default_watch_dirs(active_root, &cfg.watch_dirs);

    for dir in &watch_dirs {
        add_candidate(&mut detected, &mut seen_roots, dir, "Watched");
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if is_incomplete_download(&name) {
                    continue;
                }
                if name.to_ascii_lowercase().contains("archipelago") || dir == &managed_versions_dir() {
                    if let Some(inst) = inspect_install_candidate(&path) {
                        push_install(&mut detected, &mut seen_roots, inst, dir.display().to_string());
                    } else if path.is_dir() && dir == &managed_versions_dir() {
                        if let Some(inst) = find_install_in_extracted_dir(&path) {
                            push_install(&mut detected, &mut seen_roots, inst, "Managed".to_owned());
                        }
                    }
                }
            }
        }
    }

    // Sort newest version first
    detected.sort_by(|a, b| b.parsed_version.cmp(&a.parsed_version));

    // Determine initial active selection
    let explicit_override = explicit_path
        .and_then(inspect_install_candidate)
        .or_else(|| {
            std::env::var("ARCHIPELAGO_PATH")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .and_then(|s| inspect_install_candidate(Path::new(&s)))
        });

    let is_pinned = explicit_override.is_some() || cfg.pinned_ap_path.is_some();

    let mut active = explicit_override
        .or_else(|| cfg.pinned_ap_path.as_deref().and_then(inspect_install_candidate))
        .or_else(|| current.cloned())
        .or_else(|| cfg.active_ap_path.as_deref().and_then(inspect_install_candidate))
        .or_else(|| detected.first().map(|d| d.install.clone()));

    let mut extracted_archive = None;
    let mut switched_from = None;

    // Auto-extract newer release archive if enabled and not pinned
    if !is_pinned && cfg.auto_extract_archives {
        let cur_ver = active
            .as_ref()
            .map(ApInstall::parsed_version)
            .unwrap_or(ApVersion::ZERO);
        if let Some((new_det, archive_name)) =
            maybe_extract_newer_archive(&watch_dirs, &managed_versions_dir(), &cur_ver)
        {
            let key = fs::canonicalize(&new_det.install.root)
                .unwrap_or_else(|_| new_det.install.root.clone());
            if seen_roots.insert(key) {
                detected.push(new_det);
                detected.sort_by(|a, b| b.parsed_version.cmp(&a.parsed_version));
            }
            extracted_archive = Some(archive_name);
        }
    }

    // Auto-switch to strictly newer version if enabled and not pinned
    if !is_pinned && cfg.auto_switch_newer {
        if let (Some(cur), Some(newest)) = (active.clone(), detected.first()) {
            let cur_ver = cur.parsed_version();
            if newest.parsed_version > cur_ver && newest.install.root != cur.root {
                ensure_executable_if_needed(&newest.install);
                switched_from = Some((cur.version.clone(), cur.root.clone()));
                active = Some(newest.install.clone());
            }
        }
    }

    DiscoveryScan {
        active,
        all_detected: detected,
        switched_from,
        extracted_archive,
    }
}

/// Checks if the user opted into URI/file handler ownership and an external AP installer may have reset it.
/// Returns `true` when the launcher should show a non-blocking re-registration banner.
pub fn check_handler_reset_needed(cfg: &LauncherConfig) -> bool {
    if !cfg.uri_handlers_opted_in {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = std::process::Command::new("xdg-mime")
            .args(["query", "default", "x-scheme-handler/archipelago"])
            .output()
        {
            let handler = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            return !handler.is_empty() && !handler.contains("rune");
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(out) = std::process::Command::new("reg")
            .args(["query", r"HKCR\archipelago\shell\open\command", "/ve"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            let stdout = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
            return stdout.contains("archipelagolauncher.exe") && !stdout.contains("rune");
        }
    }
    false
}

/// Pure helper used by tests and scan logic to pick whether a candidate supersedes current install.
pub fn select_newer_install<'a>(
    current: &'a ApInstall,
    candidates: &'a [DetectedInstall],
    pinned: bool,
    auto_switch: bool,
) -> Option<&'a DetectedInstall> {
    if pinned || !auto_switch {
        return None;
    }
    let cur_ver = current.parsed_version();
    candidates
        .iter()
        .filter(|c| c.parsed_version > cur_ver && c.install.root != current.root)
        .max_by(|a, b| a.parsed_version.cmp(&b.parsed_version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ap::archive::write_zip_bytes;

    #[test]
    fn version_parsing_and_newer_install_selection() {
        assert_eq!(ApVersion::parse("0.6.4"), Some(ApVersion::new(0, 6, 4)));
        assert_eq!(
            extract_version_from_name("Archipelago_0.6.5_linux-x86_64.AppImage"),
            Some(ApVersion::new(0, 6, 5))
        );
        assert!(ApVersion::new(0, 6, 5) > ApVersion::new(0, 6, 4));
        assert!(ApVersion::new(0, 7, 0) > ApVersion::new(0, 6, 99));

        let current = ApInstall {
            root: PathBuf::from("/opt/ap-0.6.3"),
            mode: InstallMode::Frozen,
            version: "0.6.3".into(),
            user_path: PathBuf::from("/opt/ap-0.6.3"),
            python_exe: None,
        };
        let candidates = vec![
            DetectedInstall {
                install: ApInstall {
                    root: PathBuf::from("/opt/ap-0.6.2"),
                    mode: InstallMode::Frozen,
                    version: "0.6.2".into(),
                    user_path: PathBuf::from("/opt/ap-0.6.2"),
                    python_exe: None,
                },
                parsed_version: ApVersion::new(0, 6, 2),
                source_note: "old".into(),
            },
            DetectedInstall {
                install: ApInstall {
                    root: PathBuf::from("/opt/ap-0.6.5"),
                    mode: InstallMode::AppImage,
                    version: "0.6.5".into(),
                    user_path: PathBuf::from("/home/u/.local/share/Archipelago"),
                    python_exe: None,
                },
                parsed_version: ApVersion::new(0, 6, 5),
                source_note: "Downloads".into(),
            },
        ];

        // Auto-switch picks 0.6.5
        let picked = select_newer_install(&current, &candidates, false, true).unwrap();
        assert_eq!(picked.install.version, "0.6.5");

        // Pinned suppresses switch
        assert!(select_newer_install(&current, &candidates, true, true).is_none());

        // Auto-switch disabled suppresses switch
        assert!(select_newer_install(&current, &candidates, false, false).is_none());
    }

    #[test]
    fn managed_archive_extraction_skips_incomplete_and_extracts_newer() {
        let tmp = tempfile::tempdir().unwrap();
        let watch = tmp.path().join("downloads");
        let managed = tmp.path().join("managed");
        fs::create_dir_all(&watch).unwrap();

        // Incomplete download must be ignored
        fs::write(watch.join("Archipelago_0.9.0.zip.crdownload"), b"partial").unwrap();

        // Valid newer release zip
        let zip_bytes = write_zip_bytes(&[
            ("Archipelago/ArchipelagoLauncher", b"#!/bin/sh\necho hi\n"),
            ("Archipelago/manifest.json", br#"{"version":[0,6,8]}"#),
        ])
        .unwrap();
        fs::write(watch.join("Archipelago_0.6.8_macos.zip"), zip_bytes).unwrap();

        let (det, name) =
            maybe_extract_newer_archive(&[watch], &managed, &ApVersion::new(0, 6, 4)).unwrap();
        assert_eq!(name, "Archipelago_0.6.8_macos.zip");
        assert_eq!(det.parsed_version, ApVersion::new(0, 6, 8));
        assert_eq!(det.install.mode, InstallMode::Frozen);
    }

    #[test]
    fn detects_real_repo_source_install() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        if repo.join("Launcher.py").is_file() {
            let inst = inspect_install_candidate(repo).expect("should detect parent Archipelago repo");
            assert_eq!(inst.mode, InstallMode::Source);
            assert!(inst.parsed_version() > ApVersion::ZERO, "version parsed: {}", inst.version);
        } else {
            // Standalone build outside the AP source tree: verify source detection on a temp fixture
            let tmp = tempfile::tempdir().unwrap();
            let worlds = tmp.path().join("worlds");
            fs::create_dir_all(&worlds).unwrap();
            fs::write(tmp.path().join("Launcher.py"), b"").unwrap();
            fs::write(worlds.join("LauncherComponents.py"), b"").unwrap();
            fs::write(tmp.path().join("Utils.py"), b"version_tuple = Version(0, 6, 8)\n").unwrap();
            let inst = inspect_install_candidate(tmp.path()).expect("should detect fixture source repo");
            assert_eq!(inst.mode, InstallMode::Source);
            assert_eq!(inst.parsed_version(), ApVersion::new(0, 6, 8));
        }
    }
}
