pub mod apworld;
pub mod archive;
pub mod bridge;
pub mod cache;
pub mod discovery;
pub mod fingerprint;
pub mod generate;
pub mod launch;
pub mod options;
pub mod persistence;
pub mod uri;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const CACHE_SCHEMA_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ComponentType {
    Client,
    Tool,
    Adjuster,
    Misc,
    Hidden,
}

impl ComponentType {
    pub fn as_ap_name(self) -> &'static str {
        match self {
            Self::Client => "CLIENT",
            Self::Tool => "TOOL",
            Self::Adjuster => "ADJUSTER",
            Self::Misc => "MISC",
            Self::Hidden => "HIDDEN",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Client => "Client",
            Self::Tool => "Tool",
            Self::Adjuster => "Adjuster",
            Self::Misc => "Misc",
            Self::Hidden => "Hidden",
        }
    }

    pub fn from_ap_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "CLIENT" => Some(Self::Client),
            "TOOL" => Some(Self::Tool),
            "ADJUSTER" => Some(Self::Adjuster),
            "MISC" => Some(Self::Misc),
            "HIDDEN" => Some(Self::Hidden),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentEntry {
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    pub component_type: ComponentType,
    #[serde(default)]
    pub script_name: Option<String>,
    #[serde(default)]
    pub frozen_name: Option<String>,
    #[serde(default)]
    pub cli: bool,
    #[serde(default = "default_icon_key")]
    pub icon_key: String,
    #[serde(default)]
    pub icon_path: Option<PathBuf>,
    #[serde(default)]
    pub game_name: Option<String>,
    #[serde(default)]
    pub supports_uri: bool,
    #[serde(default)]
    pub suffixes: Vec<String>,
    #[serde(default)]
    pub has_custom_file_identifier: bool,
    #[serde(default)]
    pub has_func: bool,
}

fn default_icon_key() -> String {
    "icon".to_owned()
}

impl ComponentEntry {
    pub fn matches_suffix(&self, path: &str) -> bool {
        let lower = path.to_ascii_lowercase();
        self.suffixes
            .iter()
            .any(|s| path.ends_with(s) || lower.ends_with(&s.to_ascii_lowercase()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallMode {
    Source,
    Frozen,
    AppImage,
}

impl InstallMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Source => "Source",
            Self::Frozen => "Frozen",
            Self::AppImage => "AppImage",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ApVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl ApVersion {
    pub const ZERO: Self = Self { major: 0, minor: 0, patch: 0 };

    pub fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self { major, minor, patch }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let trimmed = s.trim().trim_start_matches(|c: char| !c.is_ascii_digit());
        let mut nums = Vec::new();
        let mut current = String::new();
        for ch in trimmed.chars() {
            if ch.is_ascii_digit() {
                current.push(ch);
            } else if ch == '.' || ch == '_' || ch == '-' {
                if !current.is_empty() {
                    if let Ok(n) = current.parse::<u32>() {
                        nums.push(n);
                    }
                    current.clear();
                    if nums.len() == 3 {
                        break;
                    }
                }
            } else {
                break;
            }
        }
        if !current.is_empty() && nums.len() < 3 {
            if let Ok(n) = current.parse::<u32>() {
                nums.push(n);
            }
        }
        if nums.len() >= 2 {
            Some(Self {
                major: nums[0],
                minor: nums[1],
                patch: nums.get(2).copied().unwrap_or(0),
            })
        } else {
            None
        }
    }
}

impl fmt::Display for ApVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApInstall {
    pub root: PathBuf,
    pub mode: InstallMode,
    pub version: String,
    pub user_path: PathBuf,
    #[serde(default)]
    pub python_exe: Option<PathBuf>,
}

impl ApInstall {
    pub fn parsed_version(&self) -> ApVersion {
        ApVersion::parse(&self.version).unwrap_or(ApVersion::ZERO)
    }

    /// Directory where user-installed `.apworld` files live (parity with `worlds/__init__.py`).
    pub fn user_worlds_dir(&self) -> PathBuf {
        if self.user_path == self.root {
            self.user_path.join("custom_worlds")
        } else {
            self.user_path.join("worlds")
        }
    }

    /// Directory where built-in worlds live.
    pub fn builtin_worlds_dir(&self) -> PathBuf {
        match self.mode {
            InstallMode::Source => self.root.join("worlds"),
            InstallMode::Frozen => {
                let lib_worlds = self.root.join("lib").join("worlds");
                if lib_worlds.is_dir() {
                    lib_worlds
                } else {
                    self.root.join("worlds")
                }
            }
            InstallMode::AppImage => self.root.parent().unwrap_or(&self.root).join("worlds"),
        }
    }

    /// Path to `ArchipelagoLauncher(.exe)` or `.AppImage` executable, if frozen/appimage.
    pub fn launcher_executable(&self) -> Option<PathBuf> {
        match self.mode {
            InstallMode::AppImage => Some(self.root.clone()),
            InstallMode::Frozen => {
                let candidates = if cfg!(target_os = "windows") {
                    ["ArchipelagoLauncher.exe", "ArchipelagoLauncherDebug.exe"]
                } else {
                    ["ArchipelagoLauncher", "ArchipelagoLauncherDebug"]
                };
                for name in candidates {
                    let p = self.root.join(name);
                    if p.is_file() {
                        return Some(p);
                    }
                }
                // macOS .app bundle layout
                let macos_bin = self.root.join("Contents").join("MacOS").join("ArchipelagoLauncher");
                if macos_bin.is_file() {
                    return Some(macos_bin);
                }
                None
            }
            InstallMode::Source => None,
        }
    }

    /// Path to `data/icon.png` inside this installation if present.
    pub fn default_icon_path(&self) -> Option<PathBuf> {
        let direct = self.root.join("data").join("icon.png");
        if direct.is_file() {
            return Some(direct);
        }
        let mac_res = self.root.join("Contents").join("Resources").join("data").join("icon.png");
        if mac_res.is_file() {
            return Some(mac_res);
        }
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedIndex {
    pub schema_version: u32,
    pub fingerprint: String,
    pub ap_install: ApInstall,
    pub indexed_at_unix: u64,
    pub components: Vec<ComponentEntry>,
    #[serde(default)]
    pub failed_world_loads: BTreeMap<String, String>,
}

/// Identifies a file or component name against cached components (parity with `LauncherComponents.identify`).
pub fn identify_target<'a>(
    components: &'a [ComponentEntry],
    input: &str,
) -> (Option<String>, Option<&'a ComponentEntry>) {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return (None, None);
    }
    for comp in components {
        if comp.matches_suffix(trimmed) {
            return (Some(trimmed.to_owned()), Some(comp));
        }
        if trimmed == comp.display_name || comp.script_name.as_deref() == Some(trimmed) {
            return (None, Some(comp));
        }
    }
    (None, None)
}

/// Checks if any cached component declares a custom (non-SuffixIdentifier) file identifier.
pub fn has_any_custom_file_identifier(components: &[ComponentEntry]) -> bool {
    components.iter().any(|c| c.has_custom_file_identifier)
}

/// Returns all unique file extensions (without leading dot) handled by CLIENT `SuffixIdentifier`s.
pub fn client_patch_extensions(components: &[ComponentEntry]) -> Vec<String> {
    let mut exts = Vec::new();
    for c in components {
        if c.component_type == ComponentType::Client {
            for s in &c.suffixes {
                let clean = s.trim_start_matches('.').to_owned();
                if !clean.is_empty() && !exts.contains(&clean) {
                    exts.push(clean);
                }
            }
        }
    }
    exts
}

pub fn file_display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}
