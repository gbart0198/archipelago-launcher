//! Application state, filtering, type-anywhere search, background sync, toasts, and actions.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use rune::{
    FileDialogOptions, Image, ImageCache, Key, KeyEvent, PointerPress, TextEdit, Tx, Waker,
};

use crate::ap::apworld::install_apworld;
use crate::ap::bridge::{
    ensure_bridge_apworld, run_discovery_with_options, run_update_settings,
};
use crate::ap::cache::{
    default_cache_file, default_icons_dir, default_options_schema_file, invalidate_cache,
    load_cache, save_cache,
};
use crate::ap::discovery::{
    DetectedInstall, check_handler_reset_needed, scan_installations,
};
use crate::ap::fingerprint::compute_fingerprint;
use crate::ap::generate::{
    GenerateConfig, GenerateEvent, OutputZipEntry, YamlRollResult, list_output_zips,
    multiserver_component_entry, run_yaml_validation_roll, spawn_generate_job,
};
use crate::ap::launch::{
    NativeAction, classify_native_action, create_desktop_shortcut, ensure_host_yaml_path,
    launch_component, launch_unidentified_file_fallback, open_path_os,
};
use crate::ap::options::{
    GameOptionsSchema, OptionKind, OptionValue, OptionsDocument, OptionsSchemaCache,
    ValidationIssue, apply_preset, demo_options_schema, list_player_yamls, load_options_schema,
    parse_player_yaml, parse_single_value_from_key, safe_yaml_filename, save_player_yaml_file,
    serialize_player_yaml, validate_options_document,
};
use crate::ap::persistence::{
    FilterCategory, LauncherConfig, default_state_file, load_launcher_config,
    save_launcher_config, sync_from_ap_storage, write_ap_persistent_storage,
};
use crate::ap::uri::UriResolution;
use crate::ap::{
    ApInstall, CachedIndex, ComponentEntry, ComponentType, InstallMode, client_patch_extensions,
    file_display_name, has_any_custom_file_identifier, identify_target,
};
use crate::ui::theme::{AP_ICON_PNG, DISCORD_ICON_PNG};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppView {
    Launcher,
    OptionsEditor,
    GenerateHost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionsLeftTab {
    Games,
    Players,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CollectionKind {
    Set,
    List,
    Counter { min: Option<i64>, max: Option<i64> },
}

#[derive(Clone, Debug)]
pub struct CollectionEditorState {
    pub option_name: String,
    pub display_name: String,
    pub doc: String,
    pub kind: CollectionKind,
    pub valid_keys: Vec<String>,
    pub input: TextEdit,
    pub validation_error: Option<String>,
    pub list_items: Vec<String>,
    pub counter_items: BTreeMap<String, i64>,
}

impl CollectionEditorState {
    /// Returns up to `limit` autocomplete suggestions matching `self.input.text`, prioritizing
    /// prefix matches and excluding already-added keys for Set/Counter.
    pub fn suggestions(&self, limit: usize) -> Vec<String> {
        if self.valid_keys.is_empty() {
            return Vec::new();
        }
        let query = self.input.text.trim().to_ascii_lowercase();
        let is_present = |k: &str| match &self.kind {
            CollectionKind::Set => self.list_items.iter().any(|x| x == k),
            CollectionKind::List => false,
            CollectionKind::Counter { .. } => self.counter_items.contains_key(k),
        };

        let mut prefix_matches = Vec::new();
        let mut sub_matches = Vec::new();
        for key in &self.valid_keys {
            if is_present(key) {
                continue;
            }
            if query.is_empty() {
                prefix_matches.push(key.clone());
                if prefix_matches.len() >= limit {
                    break;
                }
            } else {
                let lower = key.to_ascii_lowercase();
                if lower.starts_with(&query) {
                    prefix_matches.push(key.clone());
                } else if lower.contains(&query) {
                    sub_matches.push(key.clone());
                }
            }
        }
        prefix_matches.extend(sub_matches);
        prefix_matches.truncate(limit);
        prefix_matches
    }
}

pub struct OptionsEditorState {
    pub schema: Option<OptionsSchemaCache>,
    pub selected_game: Option<String>,
    pub document: Option<OptionsDocument>,
    pub left_tab: OptionsLeftTab,
    pub game_search: TextEdit,
    pub option_search: TextEdit,
    pub player_name_edit: TextEdit,
    pub description_edit: TextEdit,
    pub show_description: bool,
    pub show_advanced: bool,
    pub selected_preset: Option<String>,
    pub collapsed_groups: BTreeSet<String>,
    pub open_select: Option<String>,
    pub option_text_edits: HashMap<String, TextEdit>,
    pub player_yamls: Vec<PathBuf>,
    pub pending_yaml_path: Option<PathBuf>,
}

impl Default for OptionsEditorState {
    fn default() -> Self {
        Self {
            schema: None,
            selected_game: None,
            document: None,
            left_tab: OptionsLeftTab::Games,
            game_search: TextEdit::new(""),
            option_search: TextEdit::new(""),
            player_name_edit: TextEdit::new(""),
            description_edit: TextEdit::new(""),
            show_description: false,
            show_advanced: false,
            selected_preset: None,
            collapsed_groups: BTreeSet::new(),
            open_select: None,
            option_text_edits: HashMap::new(),
            player_yamls: Vec::new(),
            pending_yaml_path: None,
        }
    }
}

impl OptionsEditorState {
    pub fn current_game_schema(&self) -> Option<&GameOptionsSchema> {
        let name = self.selected_game.as_deref()?;
        self.schema.as_ref()?.find_game(name)
    }

    pub fn sync_text_edits_from_doc(&mut self, game: &GameOptionsSchema) {
        self.option_text_edits.clear();
        if let Some(ref doc) = self.document {
            self.player_name_edit = TextEdit::new(&doc.player_name);
            self.description_edit = TextEdit::new(&doc.description);
            for opt in game.all_options() {
                if matches!(opt.kind, OptionKind::FreeText { .. } | OptionKind::TextChoice { .. }) {
                    let text_val = doc
                        .values
                        .get(&opt.name)
                        .and_then(|e| match &e.value {
                            OptionValue::String(s) => Some(s.as_str()),
                            _ => None,
                        })
                        .unwrap_or("");
                    self.option_text_edits
                        .insert(opt.name.clone(), TextEdit::new(text_val));
                }
            }
        }
    }

    pub fn init_collapsed_groups(&mut self, game: &GameOptionsSchema) {
        self.collapsed_groups.clear();
        for g in &game.groups {
            if g.start_collapsed && g.name != "Game Options" {
                self.collapsed_groups.insert(g.name.clone());
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncStatus {
    Idle,
    ColdLoading,
    BackgroundSyncing,
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToastItem {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub detail: Option<String>,
    pub due: f64,
}

#[derive(Clone, Debug)]
pub struct WeightsEditorState {
    pub option_name: String,
    pub display_name: String,
    pub doc: String,
    pub kind: OptionKind,
    /// Map of YAML key -> non-negative weight.
    pub entries: BTreeMap<String, u64>,
    /// Optional human-readable label per key (e.g. Choice display labels).
    pub labels: BTreeMap<String, String>,
    /// Quick-add candidates `(key, label)` for one-click adding.
    pub quick_keys: Vec<(String, String)>,
    /// Whether the user can type custom keys (Range, NamedRange, TextChoice, FreeText).
    pub allow_custom_key: bool,
    pub custom_input: TextEdit,
    pub validation_error: Option<String>,
}

impl WeightsEditorState {
    pub fn total_weight(&self) -> u64 {
        self.entries.values().sum()
    }

    pub fn label_for(&self, key: &str) -> String {
        self.labels
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_owned())
    }
}

#[derive(Default)]
pub struct YamlValidationState {
    pub issues: Vec<ValidationIssue>,
    pub roll_running: bool,
    pub roll_result: Option<YamlRollResult>,
    pub roll_rx: Option<mpsc::Receiver<YamlRollResult>>,
}

pub struct GenerateHostState {
    pub player_yamls: Vec<PathBuf>,
    pub selected_yamls: BTreeSet<PathBuf>,
    pub seed_edit: TextEdit,
    /// 0 = None, 1 = Settings Only, 2 = Playthrough, 3 = Full.
    pub spoiler: u8,
    pub spoiler_open: bool,
    pub race: bool,
    pub skip_prog_balancing: bool,
    pub running: bool,
    pub log_lines: Vec<String>,
    pub last_success: Option<bool>,
    pub last_error: Option<String>,
    pub last_output_zip: Option<PathBuf>,
    pub output_zips: Vec<OutputZipEntry>,
    pub gen_rx: Option<mpsc::Receiver<GenerateEvent>>,
    pub cancel_flag: Option<Arc<AtomicBool>>,
}

impl Default for GenerateHostState {
    fn default() -> Self {
        Self {
            player_yamls: Vec::new(),
            selected_yamls: BTreeSet::new(),
            seed_edit: TextEdit::new(""),
            spoiler: 3,
            spoiler_open: false,
            race: false,
            skip_prog_balancing: false,
            running: false,
            log_lines: Vec::new(),
            last_success: None,
            last_error: None,
            last_output_zip: None,
            output_zips: Vec::new(),
            gen_rx: None,
            cancel_flag: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModalKind {
    FailedWorldLoads,
    UriChooser(UriResolution),
    InstallManager,
    OptionCollectionEditor,
    OptionWeightsEditor,
    YamlValidation,
}

#[derive(Clone, Debug)]
pub struct ContextMenuState {
    pub component_name: String,
    /// Window coordinates if opened via right-click; `None` if anchored to the card's `⋯` button.
    pub point: Option<PointerPress>,
}

#[derive(Debug)]
pub enum BgEvent {
    SyncFinished {
        index: CachedIndex,
        detected: Vec<DetectedInstall>,
        switched_from: Option<(String, PathBuf)>,
        version_changed_from: Option<String>,
        extracted_archive: Option<String>,
    },
    UpToDate {
        detected: Vec<DetectedInstall>,
    },
    SyncFailed {
        error: String,
        detected: Vec<DetectedInstall>,
    },
}

pub struct LauncherState {
    pub ap_install: Option<ApInstall>,
    pub detected_installs: Vec<DetectedInstall>,
    pub components: Vec<ComponentEntry>,
    pub failed_world_loads: BTreeMap<String, String>,
    pub favorites: Vec<String>,
    pub active_filter: FilterCategory,
    pub search: TextEdit,
    pub config: LauncherConfig,
    pub explicit_ap_path: Option<PathBuf>,

    pub cache_path: PathBuf,
    pub options_schema_path: PathBuf,
    pub icons_dir: PathBuf,
    pub state_path: PathBuf,

    pub active_view: AppView,
    pub options_editor: OptionsEditorState,
    pub collection_editor: Option<CollectionEditorState>,
    pub weights_editor: Option<WeightsEditorState>,
    pub yaml_validation: YamlValidationState,
    pub generate_host: GenerateHostState,

    pub sync_status: SyncStatus,
    pub indexed_at_unix: Option<u64>,
    pub sync_rx: Option<mpsc::Receiver<BgEvent>>,
    pub waker: Option<Waker>,
    pub last_focus_check: f64,
    pub clock: f64,

    pub open_modal: Option<ModalKind>,
    pub context_menu: Option<ContextMenuState>,
    pub toasts: Vec<ToastItem>,
    next_toast_id: u64,

    pub drop_hover: bool,
    pub drop_preview: Vec<PathBuf>,
    pub handler_reset_banner: bool,
    pub exit_after_uri_launch: bool,
    pub list_revision: u64,

    // Icon cache & decoded textures
    pub icon_cache: Option<ImageCache>,
    pub loaded_icons: HashMap<String, Image>,
    pub fallback_ap_icon: Option<Image>,
    pub fallback_discord_icon: Option<Image>,

    // Test harness hooks (unused in normal production runs)
    pub disable_process_spawn: bool,
    pub test_launched: Vec<(String, Vec<String>)>,
}

impl LauncherState {
    /// Initializes launcher state synchronously in <5ms from cache (zero Python on startup!).
    pub fn bootstrap(
        explicit_ap_path: Option<PathBuf>,
        force_refresh: bool,
        initial_uri_modal: Option<UriResolution>,
        exit_after_uri_launch: bool,
    ) -> Self {
        Self::bootstrap_with_options(
            explicit_ap_path,
            force_refresh,
            initial_uri_modal,
            exit_after_uri_launch,
            false,
            None,
        )
    }

    /// Initializes launcher state with optional initial Options Editor view or `.yaml` file to open.
    pub fn bootstrap_with_options(
        explicit_ap_path: Option<PathBuf>,
        force_refresh: bool,
        initial_uri_modal: Option<UriResolution>,
        exit_after_uri_launch: bool,
        start_in_options_editor: bool,
        initial_yaml_path: Option<PathBuf>,
    ) -> Self {
        let cache_path = default_cache_file();
        let options_schema_path = default_options_schema_file();
        let icons_dir = default_icons_dir();
        let state_path = default_state_file();

        if force_refresh {
            invalidate_cache(&cache_path);
            invalidate_cache(&options_schema_path);
        }

        let mut config = load_launcher_config(&state_path);
        let cached = load_cache(&cache_path);

        let mut ap_install = cached.as_ref().map(|c| c.ap_install.clone());
        let mut components = cached.as_ref().map(|c| c.components.clone()).unwrap_or_default();
        let mut failed_world_loads = cached
            .as_ref()
            .map(|c| c.failed_world_loads.clone())
            .unwrap_or_default();
        let mut indexed_at_unix = cached.as_ref().map(|c| c.indexed_at_unix);

        // If an explicit --ap-path was passed and differs from cached install, clear stale cache view
        if let Some(ref exp) = explicit_ap_path {
            if ap_install.as_ref().is_some_and(|i| &i.root != exp) {
                ap_install = None;
                components.clear();
                failed_world_loads.clear();
                indexed_at_unix = None;
            }
        }

        // Keep startup <1ms with zero directory scanning on the main thread;
        // `setup_runtime` immediately triggers background discovery if needed.
        let detected_installs = Vec::new();
        if ap_install.is_none() {
            if let Some(ref exp) = explicit_ap_path {
                ap_install = crate::ap::discovery::inspect_install_candidate(exp);
            } else if let Some(ref saved) = config.active_ap_path {
                ap_install = crate::ap::discovery::inspect_install_candidate(saved);
            }
        }

        if let Some(ref inst) = ap_install {
            sync_from_ap_storage(&mut config, &inst.user_path);
        }

        let favorites = config.favorites.clone();
        let active_filter = config.filter;
        let handler_reset_banner = check_handler_reset_needed(&config);

        let sync_status = if components.is_empty() {
            SyncStatus::ColdLoading
        } else {
            SyncStatus::Idle
        };

        let open_modal = initial_uri_modal.map(ModalKind::UriChooser);
        let active_view = if start_in_options_editor || initial_yaml_path.is_some() {
            AppView::OptionsEditor
        } else {
            AppView::Launcher
        };

        let mut st = Self {
            ap_install,
            detected_installs,
            components,
            failed_world_loads,
            favorites,
            active_filter,
            search: TextEdit::new(""),
            config,
            explicit_ap_path,
            cache_path,
            options_schema_path,
            icons_dir,
            state_path,
            active_view,
            options_editor: OptionsEditorState::default(),
            collection_editor: None,
            weights_editor: None,
            yaml_validation: YamlValidationState::default(),
            generate_host: GenerateHostState::default(),
            sync_status,
            indexed_at_unix,
            sync_rx: None,
            waker: None,
            last_focus_check: -10.0,
            clock: 0.0,
            open_modal,
            context_menu: None,
            toasts: Vec::new(),
            next_toast_id: 1,
            drop_hover: false,
            drop_preview: Vec::new(),
            handler_reset_banner,
            exit_after_uri_launch,
            list_revision: 1,
            icon_cache: None,
            loaded_icons: HashMap::new(),
            fallback_ap_icon: None,
            fallback_discord_icon: None,
            disable_process_spawn: false,
            test_launched: Vec::new(),
        };

        // Only load options_schema.json eagerly when explicitly launched into Options Editor;
        // normal Launcher startup stays 100% lazy with zero options_schema.json parsing!
        if active_view == AppView::OptionsEditor {
            st.ensure_options_schema_loaded();
            st.refresh_player_yamls();
            if let Some(yaml_path) = initial_yaml_path {
                if st.options_editor.schema.is_some() {
                    let _ = st.load_yaml_file_into_editor(&yaml_path);
                } else {
                    st.options_editor.pending_yaml_path = Some(yaml_path);
                }
            }
        }

        st
    }

    /// Creates a pre-populated deterministic state for headless scenes and UI tests.
    pub fn demo_fixture() -> Self {
        let components = demo_components();
        let install = ApInstall {
            root: PathBuf::from("/Applications/Archipelago"),
            mode: InstallMode::Frozen,
            version: "0.6.4".into(),
            user_path: PathBuf::from("/Users/player/Library/Application Support/Archipelago"),
            python_exe: None,
        };
        let detected = vec![
            DetectedInstall {
                install: install.clone(),
                parsed_version: install.parsed_version(),
                source_note: "/Applications".into(),
            },
            DetectedInstall {
                install: ApInstall {
                    root: PathBuf::from("/Users/player/dev/archipelago"),
                    mode: InstallMode::Source,
                    version: "0.6.3".into(),
                    user_path: PathBuf::from("/Users/player/dev/archipelago"),
                    python_exe: Some(PathBuf::from("/usr/bin/python3")),
                },
                parsed_version: crate::ap::ApVersion::new(0, 6, 3),
                source_note: "Workspace".into(),
            },
        ];
        let failed = BTreeMap::from([
            (
                "custom_zelda_beta".into(),
                "Could not load world WorldSource(custom_zelda_beta.apworld):\nTraceback (most recent call last):\n  File \"worlds/__init__.py\", line 63, in load\n    importlib.import_module(f\".{self.name}\", \"worlds\")\nModuleNotFoundError: No module named 'z3r_helper'".into(),
            ),
            (
                "outdated_metroid".into(),
                "Did not load outdated_metroid.apworld as its maximum core version 0.5.1 is lower than current core version 0.6.4.".into(),
            ),
        ]);

        let mut st = Self {
            ap_install: Some(install),
            detected_installs: detected,
            components,
            failed_world_loads: failed,
            favorites: vec![
                "Text Client".into(),
                "Host".into(),
                "SNI Client".into(),
                "BizHawk Client".into(),
            ],
            active_filter: FilterCategory::All,
            search: TextEdit::new(""),
            config: LauncherConfig {
                favorites: vec![
                    "Text Client".into(),
                    "Host".into(),
                    "SNI Client".into(),
                    "BizHawk Client".into(),
                ],
                ..LauncherConfig::default()
            },
            explicit_ap_path: None,
            cache_path: std::env::temp_dir().join("ap-rune-demo-cache.json"),
            options_schema_path: std::env::temp_dir().join("ap-rune-demo-options.json"),
            icons_dir: std::env::temp_dir().join("ap-rune-demo-icons"),
            state_path: std::env::temp_dir().join("ap-rune-demo-state.json"),
            active_view: AppView::Launcher,
            options_editor: OptionsEditorState {
                schema: Some(demo_options_schema()),
                ..OptionsEditorState::default()
            },
            collection_editor: None,
            weights_editor: None,
            yaml_validation: YamlValidationState::default(),
            generate_host: GenerateHostState::default(),
            sync_status: SyncStatus::Idle,
            indexed_at_unix: Some(1_732_800_000),
            sync_rx: None,
            waker: None,
            last_focus_check: 0.0,
            clock: 0.0,
            open_modal: None,
            context_menu: None,
            toasts: Vec::new(),
            next_toast_id: 1,
            drop_hover: false,
            drop_preview: Vec::new(),
            handler_reset_banner: false,
            exit_after_uri_launch: false,
            list_revision: 1,
            icon_cache: None,
            loaded_icons: HashMap::new(),
            fallback_ap_icon: None,
            fallback_discord_icon: None,
            disable_process_spawn: true,
            test_launched: Vec::new(),
        };
        st.ensure_icons_loaded(Arc::new(|| {}), true);
        st
    }

    pub fn version_string(&self) -> &str {
        self.ap_install
            .as_ref()
            .map(|i| i.version.as_str())
            .filter(|v| !v.is_empty() && *v != "0.0.0")
            .unwrap_or("—")
    }

    pub fn window_title(&self) -> String {
        match self.ap_install.as_ref().map(|i| i.version.as_str()).filter(|v| !v.is_empty() && *v != "0.0.0") {
            Some(v) => format!("Archipelago Launcher {v}"),
            None => "Archipelago Launcher".to_owned(),
        }
    }

    pub fn setup_runtime(&mut self, waker: Waker) {
        self.waker = Some(waker.clone());
        self.ensure_icons_loaded(waker, false);
        if !self.disable_process_spawn {
            self.trigger_background_sync(false, true);
        }
    }

    pub fn ensure_icons_loaded(&mut self, waker: Waker, wait: bool) {
        let cache = self.icon_cache.get_or_insert_with(|| ImageCache::new(waker));
        if self.fallback_ap_icon.is_none() {
            let img = cache.load_scaled(AP_ICON_PNG, 44.0, 2.0);
            if wait {
                let _ = img.wait();
            }
            self.fallback_ap_icon = Some(img);
        }
        if self.fallback_discord_icon.is_none() {
            let img = cache.load_scaled(DISCORD_ICON_PNG, 44.0, 2.0);
            if wait {
                let _ = img.wait();
            }
            self.fallback_discord_icon = Some(img);
        }
        for comp in &self.components {
            if let Some(ref path) = comp.icon_path {
                let key = path.to_string_lossy().into_owned();
                if !self.loaded_icons.contains_key(&key) && path.is_file() {
                    let img = cache.file(path, 44.0, 2.0);
                    if wait {
                        let _ = img.wait();
                    }
                    self.loaded_icons.insert(key, img);
                }
            }
        }
    }

    pub fn icon_for_component(&self, comp: &ComponentEntry) -> Option<&Image> {
        if let Some(ref path) = comp.icon_path {
            let key = path.to_string_lossy();
            if let Some(img) = self.loaded_icons.get(key.as_ref()) {
                if img.size().is_some() {
                    return Some(img);
                }
            }
        }
        if comp.icon_key == "discord" {
            return self.fallback_discord_icon.as_ref().filter(|i| i.size().is_some());
        }
        self.fallback_ap_icon.as_ref().filter(|i| i.size().is_some())
    }

    pub fn is_favorite(&self, display_name: &str) -> bool {
        self.favorites.iter().any(|f| f == display_name)
    }

    /// Components matching the current search query (or active category filter when search is empty).
    pub fn filtered_indices(&self) -> Vec<usize> {
        let query = self.search.text.trim().to_ascii_lowercase();
        if !query.is_empty() {
            return self
                .components
                .iter()
                .enumerate()
                .filter(|(_, c)| {
                    c.component_type != ComponentType::Hidden
                        && (c.display_name.to_ascii_lowercase().contains(&query)
                            || c.description.to_ascii_lowercase().contains(&query))
                })
                .map(|(i, _)| i)
                .collect();
        }

        self.components
            .iter()
            .enumerate()
            .filter(|(_, c)| match self.active_filter {
                FilterCategory::All => matches!(
                    c.component_type,
                    ComponentType::Client
                        | ComponentType::Tool
                        | ComponentType::Adjuster
                        | ComponentType::Misc
                ),
                FilterCategory::Client => c.component_type == ComponentType::Client,
                FilterCategory::Tool => c.component_type == ComponentType::Tool,
                FilterCategory::Adjuster => c.component_type == ComponentType::Adjuster,
                FilterCategory::Misc => c.component_type == ComponentType::Misc,
                FilterCategory::Favorites => {
                    c.component_type != ComponentType::Hidden && self.is_favorite(&c.display_name)
                }
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn category_count(&self, cat: FilterCategory) -> usize {
        self.components
            .iter()
            .filter(|c| match cat {
                FilterCategory::All => matches!(
                    c.component_type,
                    ComponentType::Client
                        | ComponentType::Tool
                        | ComponentType::Adjuster
                        | ComponentType::Misc
                ),
                FilterCategory::Client => c.component_type == ComponentType::Client,
                FilterCategory::Tool => c.component_type == ComponentType::Tool,
                FilterCategory::Adjuster => c.component_type == ComponentType::Adjuster,
                FilterCategory::Misc => c.component_type == ComponentType::Misc,
                FilterCategory::Favorites => {
                    c.component_type != ComponentType::Hidden && self.is_favorite(&c.display_name)
                }
            })
            .count()
    }

    pub fn select_category(&mut self, cat: FilterCategory, tx: &mut Tx) {
        self.active_view = AppView::Launcher;
        self.active_filter = cat;
        self.search.clear();
        self.context_menu = None;
        self.options_editor.open_select = None;
        self.list_revision += 1;
        tx.scroll_to_y("components-scroll", 0.0);
        self.persist_user_prefs();
    }

    pub fn clear_search(&mut self, tx: &mut Tx) {
        self.search.clear();
        self.list_revision += 1;
        tx.scroll_to_y("components-scroll", 0.0);
    }

    pub fn toggle_favorite(&mut self, display_name: &str) {
        if let Some(pos) = self.favorites.iter().position(|f| f == display_name) {
            self.favorites.remove(pos);
        } else {
            self.favorites.push(display_name.to_owned());
        }
        self.list_revision += 1;
        self.persist_user_prefs();
    }

    pub fn persist_user_prefs(&mut self) {
        self.config.favorites = self.favorites.clone();
        self.config.filter = self.active_filter;
        if let Some(ref inst) = self.ap_install {
            self.config.active_ap_path = Some(inst.root.clone());
            self.config.last_seen_version = Some(inst.version.clone());
        }
        if !self.disable_process_spawn {
            let _ = save_launcher_config(&self.state_path, &self.config);
            if let Some(ref inst) = self.ap_install {
                let yaml = inst.user_path.join("_persistent_storage.yaml");
                let _ = write_ap_persistent_storage(&yaml, &self.favorites, self.active_filter);
            }
        }
    }

    pub fn push_toast(&mut self, kind: ToastKind, title: impl Into<String>, detail: Option<String>, tx: &mut Tx) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        let now = tx.clock().max(self.clock);
        let duration = match kind {
            ToastKind::Error | ToastKind::Warning => 4.5,
            ToastKind::Info | ToastKind::Success => 3.0,
        };
        let due = now + duration;
        // Keep at most 3 toasts visible at once
        if self.toasts.len() >= 3 {
            self.toasts.remove(0);
        }
        self.toasts.push(ToastItem {
            id,
            kind,
            title: title.into(),
            detail,
            due,
        });
        tx.wake_at(due);
    }

    pub fn dismiss_toast(&mut self, id: u64) {
        self.toasts.retain(|t| t.id != id);
    }

    /// Global key handler: implements exact type-anywhere search parity and Escape clearing.
    pub fn handle_window_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.open_modal.is_some() || self.context_menu.is_some() {
            return false;
        }
        if self.active_view != AppView::Launcher {
            if ev.key == Key::Escape {
                if self.options_editor.open_select.take().is_some() {
                    return true;
                }
                if self.generate_host.spoiler_open {
                    self.generate_host.spoiler_open = false;
                    return true;
                }
            }
            return false;
        }
        match &ev.key {
            Key::Escape if !self.search.text.is_empty() => {
                self.clear_search(tx);
                return true;
            }
            Key::Text(s) if !self.search.focused && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt => {
                let mut chars = s.chars();
                if let (Some(ch), None) = (chars.next(), chars.next()) {
                    if (0x20..=0x7E).contains(&(ch as u32)) {
                        self.search.focused = true;
                        let mut next = self.search.text.clone();
                        next.push(ch);
                        let end = next.len();
                        self.search.text = next;
                        self.search.focus = end;
                        self.search.anchor = end;
                        self.list_revision += 1;
                        tx.focus("search-input/input", false);
                        tx.scroll_to_y("components-scroll", 0.0);
                        return true;
                    }
                }
            }
            _ => {}
        }
        false
    }

    /// Activates a component card (native fast-path or delegated launch).
    pub fn activate_component(&mut self, display_name: &str, extra_args: &[String], tx: &mut Tx) {
        let Some(comp) = self
            .components
            .iter()
            .find(|c| c.display_name == display_name)
            .cloned()
        else {
            self.push_toast(
                ToastKind::Error,
                format!("Component not found: {display_name}"),
                None,
                tx,
            );
            return;
        };

        if extra_args.is_empty() {
            if comp.display_name == "Options Creator" {
                self.open_options_editor(None, tx);
                return;
            }
            if let Some(native) = classify_native_action(&comp) {
                self.run_native_action(native, tx);
                return;
            }
        } else if comp.display_name == "Install APWorld" {
            self.install_apworld_from_path(PathBuf::from(&extra_args[0]), tx);
            return;
        }

        self.launch_component_external(&comp.display_name, extra_args, tx);
    }

    /// Launches a component as an external process directly (bypassing built-in UI redirects,
    /// used for "Launch Legacy Options Creator" escape hatch and standard launches).
    pub fn launch_component_external(&mut self, display_name: &str, extra_args: &[String], tx: &mut Tx) {
        let Some(comp) = self
            .components
            .iter()
            .find(|c| c.display_name == display_name)
            .cloned()
        else {
            self.push_toast(
                ToastKind::Error,
                format!("Component not found: {display_name}"),
                None,
                tx,
            );
            return;
        };

        if self.disable_process_spawn {
            self.test_launched
                .push((comp.display_name.clone(), extra_args.to_vec()));
            self.push_toast(
                ToastKind::Info,
                "Opening in a new window...",
                Some(comp.display_name.clone()),
                tx,
            );
            return;
        }

        let Some(install) = self.ap_install.clone() else {
            self.push_toast(
                ToastKind::Error,
                "No Archipelago installation found",
                None,
                tx,
            );
            return;
        };

        match launch_component(&install, &comp, extra_args) {
            Ok(outcome) => {
                self.push_toast(
                    ToastKind::Info,
                    outcome.toast_message,
                    Some(comp.display_name),
                    tx,
                );
            }
            Err(err) => {
                self.push_toast(
                    ToastKind::Error,
                    format!("Failed to launch {}", comp.display_name),
                    Some(err),
                    tx,
                );
            }
        }
    }

    fn run_native_action(&mut self, action: NativeAction, tx: &mut Tx) {
        match action {
            NativeAction::OpenUrl(url) => match tx.open_url(url) {
                Ok(()) => self.push_toast(ToastKind::Info, "Opening in a new window...", Some(url.into()), tx),
                Err(e) => self.push_toast(ToastKind::Error, "Failed to open link", Some(e.to_string()), tx),
            },
            NativeAction::BrowseFiles => {
                let Some(ref inst) = self.ap_install else {
                    self.push_toast(ToastKind::Error, "No Archipelago installation found", None, tx);
                    return;
                };
                let target = inst.user_path.clone();
                match tx.open_path(&target) {
                    Ok(()) => self.push_toast(
                        ToastKind::Info,
                        "Opening in a new window...",
                        Some(target.display().to_string()),
                        tx,
                    ),
                    Err(e) => self.push_toast(ToastKind::Error, "Failed to open folder", Some(e.to_string()), tx),
                }
            }
            NativeAction::OpenHostYaml => {
                let Some(ref inst) = self.ap_install else {
                    self.push_toast(ToastKind::Error, "No Archipelago installation found", None, tx);
                    return;
                };
                let host_path = if self.disable_process_spawn {
                    Ok(inst.user_path.join("host.yaml"))
                } else {
                    ensure_host_yaml_path(inst)
                };
                match host_path {
                    Ok(p) => match tx.open_path(&p) {
                        Ok(()) => self.push_toast(
                            ToastKind::Info,
                            "Opening in a new window...",
                            Some("host.yaml".into()),
                            tx,
                        ),
                        Err(e) => self.push_toast(ToastKind::Error, "Failed to open host.yaml", Some(e.to_string()), tx),
                    },
                    Err(e) => self.push_toast(ToastKind::Error, "Could not locate host.yaml", Some(e), tx),
                }
            }
            NativeAction::OpenPatchDialog => {
                let exts = client_patch_extensions(&self.components);
                let ext_refs: Vec<&str> = exts.iter().map(String::as_str).collect();
                let mut opts = FileDialogOptions {
                    title: "Select patch".into(),
                    ..Default::default()
                };
                if !ext_refs.is_empty() {
                    opts = opts.filter("Patches", &ext_refs);
                }
                tx.open_file(opts, |s: &mut LauncherState, res, tx| match res {
                    Ok(Some(path)) => s.handle_dropped_files(&[path], tx),
                    Ok(None) => {}
                    Err(e) => s.push_toast(ToastKind::Error, "Could not open file dialog", Some(e.to_string()), tx),
                });
            }
            NativeAction::InstallApWorldDialog => {
                let opts = FileDialogOptions {
                    title: "Select APWorld file to install".into(),
                    ..Default::default()
                }
                .filter("APWorld", &["apworld"]);
                tx.open_file(opts, |s: &mut LauncherState, res, tx| match res {
                    Ok(Some(path)) => s.install_apworld_from_path(path, tx),
                    Ok(None) => {}
                    Err(e) => s.push_toast(ToastKind::Error, "Could not open file dialog", Some(e.to_string()), tx),
                });
            }
        }
    }

    pub fn install_apworld_from_path(&mut self, path: PathBuf, tx: &mut Tx) {
        let Some(ref inst) = self.ap_install else {
            self.push_toast(ToastKind::Error, "No Archipelago installation found", None, tx);
            return;
        };
        match install_apworld(inst, &path) {
            Ok(installed) => {
                self.push_toast(
                    ToastKind::Success,
                    format!("Installed APWorld: {}", installed.module_name),
                    Some(format!("Copied to {}", installed.target.display())),
                    tx,
                );
                if !self.disable_process_spawn {
                    self.trigger_background_sync(true, false);
                }
            }
            Err(err) => {
                self.push_toast(ToastKind::Error, "APWorld install failed", Some(err), tx);
            }
        }
    }

    /// Routes dropped (or file-dialog-picked) files via `identify()` parity.
    pub fn handle_dropped_files(&mut self, files: &[PathBuf], tx: &mut Tx) {
        self.drop_hover = false;
        self.drop_preview.clear();

        for path in files {
            let path_str = path.to_string_lossy().into_owned();
            let lower = path_str.to_ascii_lowercase();
            if lower.ends_with(".apworld") {
                self.install_apworld_from_path(path.clone(), tx);
                continue;
            }
            if lower.ends_with(".yaml") || lower.ends_with(".yml") {
                self.import_yaml_from_path(path.clone(), tx);
                continue;
            }
            let (matched_file, matched_comp) = identify_target(&self.components, &path_str);
            if let (Some(file_arg), Some(comp)) = (matched_file, matched_comp) {
                let name = comp.display_name.clone();
                self.activate_component(&name, &[file_arg], tx);
            } else if has_any_custom_file_identifier(&self.components) {
                if self.disable_process_spawn {
                    self.test_launched
                        .push(("ArchipelagoLauncher".into(), vec![path_str.clone()]));
                    self.push_toast(
                        ToastKind::Info,
                        "Opening in a new window...",
                        Some(file_display_name(path)),
                        tx,
                    );
                } else if let Some(ref inst) = self.ap_install {
                    match launch_unidentified_file_fallback(inst, path) {
                        Ok(outcome) => self.push_toast(
                            ToastKind::Info,
                            outcome.toast_message,
                            Some(file_display_name(path)),
                            tx,
                        ),
                        Err(e) => self.push_toast(
                            ToastKind::Error,
                            format!("Failed to open {}", file_display_name(path)),
                            Some(e),
                            tx,
                        ),
                    }
                }
            } else {
                self.push_toast(
                    ToastKind::Warning,
                    format!("Unable to identify component for {}", file_display_name(path)),
                    None,
                    tx,
                );
            }
        }
    }

    pub fn create_shortcut_for(&mut self, display_name: &str, tx: &mut Tx) {
        let Some(comp) = self
            .components
            .iter()
            .find(|c| c.display_name == display_name)
            .cloned()
        else {
            return;
        };
        if self.disable_process_spawn {
            self.push_toast(
                ToastKind::Success,
                format!("Created desktop shortcut for {}", comp.display_name),
                None,
                tx,
            );
            return;
        }
        let bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("archipelago-rune-launcher"));
        match create_desktop_shortcut(&comp, &bin) {
            Ok(p) => self.push_toast(
                ToastKind::Success,
                format!("Created desktop shortcut for {}", comp.display_name),
                Some(p.display().to_string()),
                tx,
            ),
            Err(e) => self.push_toast(
                ToastKind::Error,
                "Failed to create desktop shortcut",
                Some(e),
                tx,
            ),
        }
    }

    /// Launches a background thread to scan for updates, verify fingerprint, and run discovery if needed.
    pub fn trigger_background_sync(&mut self, force: bool, check_newer_versions: bool) {
        if self.sync_status == SyncStatus::BackgroundSyncing && !force {
            return;
        }
        if self.components.is_empty() {
            self.sync_status = SyncStatus::ColdLoading;
        } else {
            self.sync_status = SyncStatus::BackgroundSyncing;
        }

        let (tx, rx) = mpsc::channel();
        self.sync_rx = Some(rx);

        let waker = self.waker.clone();
        let explicit = self.explicit_ap_path.clone();
        let current = self.ap_install.clone();
        let config = self.config.clone();
        let cache_path = self.cache_path.clone();
        let options_schema_path = self.options_schema_path.clone();
        let icons_dir = self.icons_dir.clone();

        std::thread::spawn(move || {
            let wake = || {
                if let Some(ref w) = waker {
                    w();
                }
            };

            let scan = if check_newer_versions || current.is_none() {
                scan_installations(explicit.as_deref(), current.as_ref(), &config)
            } else {
                crate::ap::discovery::DiscoveryScan {
                    active: current.clone(),
                    all_detected: Vec::new(),
                    switched_from: None,
                    extracted_archive: None,
                }
            };

            let Some(active) = scan.active else {
                let _ = tx.send(BgEvent::SyncFailed {
                    error: "No Archipelago installation found. Pass --ap-path <DIR> or place Archipelago in a watched folder.".into(),
                    detected: scan.all_detected,
                });
                wake();
                return;
            };

            // Keep ap_rune_bridge.apworld synced for frozen/appimage installs
            if active.mode != InstallMode::Source {
                let _ = ensure_bridge_apworld(&active);
            }

            let fp = compute_fingerprint(&active);
            let cached = load_cache(&cache_path);
            let cache_valid = !force
                && scan.switched_from.is_none()
                && options_schema_path.is_file()
                && cached
                    .as_ref()
                    .is_some_and(|c| c.fingerprint == fp && c.ap_install.root == active.root);

            if cache_valid {
                let _ = tx.send(BgEvent::UpToDate {
                    detected: scan.all_detected,
                });
                wake();
                return;
            }

            let old_version = cached
                .as_ref()
                .map(|c| c.ap_install.version.clone())
                .or_else(|| config.last_seen_version.clone());

            match run_discovery_with_options(&active, &icons_dir, Some(&options_schema_path)) {
                Ok(index) => {
                    let version_changed_from = old_version
                        .filter(|old| !old.is_empty() && old != "0.0.0" && old != &index.ap_install.version);

                    // Ensure host.yaml / user_path migration runs cleanly on version upgrades
                    if version_changed_from.is_some() {
                        let _ = run_update_settings(&index.ap_install);
                    }

                    let _ = save_cache(&cache_path, &index);
                    let _ = tx.send(BgEvent::SyncFinished {
                        index,
                        detected: scan.all_detected,
                        switched_from: scan.switched_from,
                        version_changed_from,
                        extracted_archive: scan.extracted_archive,
                    });
                }
                Err(error) => {
                    let _ = tx.send(BgEvent::SyncFailed {
                        error,
                        detected: scan.all_detected,
                    });
                }
            }
            wake();
        });
    }

    /// Manually switches to a specific detected installation from the Install Manager modal.
    pub fn switch_to_install(&mut self, install: ApInstall, pin: bool, tx: &mut Tx) {
        self.ap_install = Some(install.clone());
        self.config.active_ap_path = Some(install.root.clone());
        if pin {
            self.config.pinned_ap_path = Some(install.root.clone());
        }
        self.persist_user_prefs();
        tx.set_title(self.window_title());
        self.push_toast(
            ToastKind::Info,
            format!("Switched to Archipelago {}", install.version),
            Some(install.root.display().to_string()),
            tx,
        );
        if !self.disable_process_spawn {
            self.trigger_background_sync(true, false);
        }
    }

    /// Applies a completed background discovery result to UI state (also callable in tests).
    pub fn apply_bg_event(&mut self, event: BgEvent, tx: &mut Tx) {
        match event {
            BgEvent::SyncFinished {
                index,
                detected,
                switched_from,
                version_changed_from,
                extracted_archive,
            } => {
                let new_ver = index.ap_install.version.clone();
                if !detected.is_empty() {
                    self.detected_installs = detected;
                }
                self.ap_install = Some(index.ap_install);
                self.components = index.components;
                self.failed_world_loads = index.failed_world_loads;
                self.indexed_at_unix = Some(index.indexed_at_unix);
                self.sync_status = SyncStatus::Idle;
                self.list_revision += 1;

                if let Some(ref waker) = self.waker.clone() {
                    self.ensure_icons_loaded(waker.clone(), false);
                }
                if let Some(ref inst) = self.ap_install {
                    sync_from_ap_storage(&mut self.config, &inst.user_path);
                    if self.favorites.is_empty() && !self.config.favorites.is_empty() {
                        self.favorites = self.config.favorites.clone();
                    }
                }
                self.persist_user_prefs();
                tx.set_title(self.window_title());

                // Refresh options schema if user is already in Options Editor or waiting on a YAML
                if self.active_view == AppView::OptionsEditor
                    || self.options_editor.schema.is_some()
                    || self.options_editor.pending_yaml_path.is_some()
                {
                    if let Some(fresh) = load_options_schema(&self.options_schema_path) {
                        self.options_editor.schema = Some(fresh);
                        self.refresh_player_yamls();
                        if let Some(pending) = self.options_editor.pending_yaml_path.take() {
                            self.import_yaml_from_path(pending, tx);
                        } else if self.options_editor.document.is_none() {
                            self.select_default_options_game();
                        }
                    }
                }

                if let Some((old_ver, _)) = switched_from {
                    let detail = extracted_archive
                        .map(|a| format!("Extracted {a} (was {old_ver})"))
                        .or_else(|| Some(format!("Upgraded from {old_ver}")));
                    self.push_toast(
                        ToastKind::Success,
                        format!("Switched to Archipelago {new_ver}"),
                        detail,
                        tx,
                    );
                } else if let Some(old_ver) = version_changed_from {
                    self.push_toast(
                        ToastKind::Success,
                        format!("Updated for Archipelago {new_ver}"),
                        Some(format!("Refreshed from {old_ver}")),
                        tx,
                    );
                }
            }
            BgEvent::UpToDate { detected } => {
                if !detected.is_empty() {
                    self.detected_installs = detected;
                }
                self.sync_status = SyncStatus::Idle;
            }
            BgEvent::SyncFailed { error, detected } => {
                if !detected.is_empty() {
                    self.detected_installs = detected;
                }
                self.sync_status = SyncStatus::Error(error.clone());
                self.push_toast(ToastKind::Error, "Sync failed", Some(error), tx);
            }
        }
    }

    /// Called on window focus regain (debounced >= 5s) to catch in-place updates & new downloads.
    pub fn on_window_focus(&mut self, focused: bool, tx: &mut Tx) {
        if !focused || self.disable_process_spawn {
            return;
        }
        let now = tx.clock().max(self.clock);
        if now - self.last_focus_check >= 5.0 {
            self.last_focus_check = now;
            self.trigger_background_sync(false, true);
        }
    }

    /// Frame poll hook: drains background sync results and auto-dismisses expired toasts.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        self.clock = now;
        let mut changed = false;

        let mut events = Vec::new();
        if let Some(ref rx) = self.sync_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            self.apply_bg_event(ev, tx);
            changed = true;
        }

        // Drain single-YAML test roll validation result
        let mut roll_done = None;
        if let Some(ref rx) = self.yaml_validation.roll_rx {
            if let Ok(res) = rx.try_recv() {
                roll_done = Some(res);
            }
        }
        if let Some(res) = roll_done {
            self.yaml_validation.roll_running = false;
            self.yaml_validation.roll_rx = None;
            let ok = res.success;
            let summary = res.summary.clone();
            self.yaml_validation.roll_result = Some(res);
            self.push_toast(
                if ok { ToastKind::Success } else { ToastKind::Error },
                if ok { "YAML test roll passed" } else { "YAML test roll failed" },
                Some(summary),
                tx,
            );
            changed = true;
        }

        // Drain live Generate & Host events
        let mut gen_events = Vec::new();
        if let Some(ref rx) = self.generate_host.gen_rx {
            while let Ok(ev) = rx.try_recv() {
                gen_events.push(ev);
            }
        }
        for ev in gen_events {
            changed = true;
            match ev {
                GenerateEvent::Line(line) => {
                    self.generate_host.log_lines.push(line);
                    if self.generate_host.log_lines.len() > 2000 {
                        let excess = self.generate_host.log_lines.len() - 2000;
                        self.generate_host.log_lines.drain(..excess);
                    }
                }
                GenerateEvent::Finished {
                    success,
                    exit_code: _,
                    output_zip,
                    error,
                } => {
                    self.generate_host.running = false;
                    self.generate_host.gen_rx = None;
                    self.generate_host.cancel_flag = None;
                    self.generate_host.last_success = Some(success);
                    self.generate_host.last_error = error.clone();
                    self.generate_host.last_output_zip = output_zip.clone();
                    self.refresh_generate_host_files();
                    if success {
                        let detail = output_zip
                            .as_ref()
                            .map(|p| file_display_name(p))
                            .or_else(|| Some("Generation completed.".to_owned()));
                        self.push_toast(ToastKind::Success, "Multiworld generated", detail, tx);
                    } else {
                        self.push_toast(
                            ToastKind::Error,
                            "Generation failed",
                            error,
                            tx,
                        );
                    }
                }
            }
        }

        let before = self.toasts.len();
        self.toasts.retain(|t| t.due > now + 1e-3);
        if self.toasts.len() != before {
            changed = true;
        }

        if let Some(next_due) = self.toasts.iter().map(|t| t.due).reduce(f64::min) {
            tx.wake_at(next_due);
        }

        changed
    }

    // ── Built-in Options Editor & Collection Modal actions ───────────────────

    /// Lazily loads `options_schema.json` into memory if not yet loaded, and selects a default game.
    pub fn ensure_options_schema_loaded(&mut self) {
        if self.options_editor.schema.is_none() {
            if let Some(loaded) = load_options_schema(&self.options_schema_path) {
                self.options_editor.schema = Some(loaded);
            }
        }
        if self.options_editor.document.is_none() {
            self.select_default_options_game();
        }
    }

    pub fn select_default_options_game(&mut self) {
        let first_name = self
            .options_editor
            .schema
            .as_ref()
            .and_then(|s| s.first_editable_game())
            .map(|g| g.game.clone());
        if let Some(name) = first_name {
            self.select_options_game_inner(&name);
        }
    }

    pub fn refresh_player_yamls(&mut self) {
        if let Some(ref inst) = self.ap_install {
            self.options_editor.player_yamls = list_player_yamls(&inst.user_path);
        } else {
            self.options_editor.player_yamls.clear();
        }
    }

    /// Switches into the built-in Options Editor, lazily loading `options_schema.json` on first open.
    pub fn open_options_editor(&mut self, yaml_to_load: Option<PathBuf>, tx: &mut Tx) {
        self.active_view = AppView::OptionsEditor;
        self.context_menu = None;
        self.options_editor.open_select = None;
        self.ensure_options_schema_loaded();
        self.refresh_player_yamls();

        if let Some(path) = yaml_to_load {
            if self.options_editor.schema.is_some() {
                self.import_yaml_from_path(path, tx);
            } else {
                self.options_editor.pending_yaml_path = Some(path);
                if !self.disable_process_spawn {
                    self.trigger_background_sync(true, false);
                }
            }
        } else if self.options_editor.schema.is_none() && !self.disable_process_spawn {
            self.trigger_background_sync(true, false);
        }
    }

    pub fn select_options_game(&mut self, game_name: &str, tx: &mut Tx) {
        self.select_options_game_inner(game_name);
        tx.scroll_to_y("options-scroll", 0.0);
    }

    pub fn select_options_game_inner(&mut self, game_name: &str) {
        let ap_ver = self.version_string().to_owned();
        let existing_player_name = self
            .options_editor
            .document
            .as_ref()
            .map(|d| d.player_name.clone())
            .unwrap_or_else(|| self.options_editor.player_name_edit.text.clone());

        let Some(game) = self
            .options_editor
            .schema
            .as_ref()
            .and_then(|s| s.find_game(game_name))
            .cloned()
        else {
            return;
        };

        let mut doc = OptionsDocument::from_schema(&game, &ap_ver);
        doc.player_name = existing_player_name;

        self.options_editor.selected_game = Some(game.game.clone());
        self.options_editor.document = Some(doc);
        self.options_editor.selected_preset = None;
        self.options_editor.open_select = None;
        self.options_editor.sync_text_edits_from_doc(&game);
        self.options_editor.init_collapsed_groups(&game);
    }

    pub fn apply_options_preset(&mut self, preset_name: &str, tx: &mut Tx) {
        let Some(game) = self.options_editor.current_game_schema().cloned() else {
            return;
        };
        let Some(ref mut doc) = self.options_editor.document else {
            return;
        };
        match apply_preset(doc, &game, preset_name) {
            Ok(()) => {
                self.options_editor.selected_preset = Some(preset_name.to_owned());
                self.options_editor.open_select = None;
                self.options_editor.sync_text_edits_from_doc(&game);
                self.push_toast(
                    ToastKind::Success,
                    format!("Applied preset: {preset_name}"),
                    Some(game.game),
                    tx,
                );
            }
            Err(err) => {
                self.push_toast(ToastKind::Error, "Could not apply preset", Some(err), tx);
            }
        }
    }

    pub fn reset_options_to_defaults(&mut self, tx: &mut Tx) {
        let Some(game) = self.options_editor.current_game_schema().cloned() else {
            return;
        };
        if let Some(ref mut doc) = self.options_editor.document {
            doc.reset_to_defaults(&game);
        }
        self.options_editor.selected_preset = None;
        self.options_editor.open_select = None;
        self.options_editor.sync_text_edits_from_doc(&game);
        self.push_toast(
            ToastKind::Info,
            "Reset options to defaults",
            Some(game.game),
            tx,
        );
    }

    pub fn toggle_options_group(&mut self, group_name: &str) {
        if !self.options_editor.collapsed_groups.remove(group_name) {
            self.options_editor
                .collapsed_groups
                .insert(group_name.to_owned());
        }
    }

    pub fn open_import_yaml_dialog(&mut self, tx: &mut Tx) {
        let mut opts = FileDialogOptions {
            title: "Import Player YAML".into(),
            ..Default::default()
        }
        .filter("YAML", &["yaml", "yml"]);
        if let Some(ref inst) = self.ap_install {
            let players_dir = inst.user_path.join("Players");
            if players_dir.is_dir() {
                opts.directory = Some(players_dir);
            }
        }
        tx.open_file(opts, |st: &mut LauncherState, res, tx| match res {
            Ok(Some(path)) => st.import_yaml_from_path(path, tx),
            Ok(None) => {}
            Err(e) => st.push_toast(
                ToastKind::Error,
                "Could not open file dialog",
                Some(e.to_string()),
                tx,
            ),
        });
    }

    pub fn load_yaml_file_into_editor(&mut self, path: &std::path::Path) -> Result<String, String> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read '{}': {e}", path.display()))?;
        self.ensure_options_schema_loaded();
        let Some(schema) = self.options_editor.schema.as_ref() else {
            return Err("Options schema is not indexed yet. Re-index Archipelago worlds first.".into());
        };
        let mut doc = parse_player_yaml(&content, schema)?;
        doc.loaded_file_path = Some(path.to_path_buf());
        let game_name = doc.game.clone();
        let game = schema
            .find_game(&game_name)
            .cloned()
            .ok_or_else(|| format!("Game '{game_name}' not found in schema."))?;

        self.active_view = AppView::OptionsEditor;
        self.options_editor.selected_game = Some(game_name.clone());
        self.options_editor.document = Some(doc);
        self.options_editor.selected_preset = None;
        self.options_editor.open_select = None;
        self.options_editor.sync_text_edits_from_doc(&game);
        self.options_editor.init_collapsed_groups(&game);
        Ok(game_name)
    }

    pub fn import_yaml_from_path(&mut self, path: PathBuf, tx: &mut Tx) {
        self.active_view = AppView::OptionsEditor;
        self.context_menu = None;
        match self.load_yaml_file_into_editor(&path) {
            Ok(game_name) => {
                self.refresh_player_yamls();
                tx.scroll_to_y("options-scroll", 0.0);
                self.push_toast(
                    ToastKind::Success,
                    format!("Loaded {}", file_display_name(&path)),
                    Some(game_name),
                    tx,
                );
            }
            Err(err) => {
                self.push_toast(
                    ToastKind::Error,
                    format!("Failed to load {}", file_display_name(&path)),
                    Some(err),
                    tx,
                );
            }
        }
    }

    pub fn generate_current_yaml(&self) -> Result<String, String> {
        let game = self
            .options_editor
            .current_game_schema()
            .ok_or_else(|| "You must select a game to play.".to_owned())?;
        let doc = self
            .options_editor
            .document
            .as_ref()
            .ok_or_else(|| "No options document is open.".to_owned())?;
        serialize_player_yaml(doc, game, self.version_string())
    }

    pub fn copy_options_yaml(&mut self, tx: &mut Tx) {
        match self.generate_current_yaml() {
            Ok(yaml) => {
                tx.copy(yaml);
                self.push_toast(
                    ToastKind::Success,
                    "Copied YAML to clipboard.",
                    self.options_editor.selected_game.clone(),
                    tx,
                );
            }
            Err(err) => {
                self.push_toast(ToastKind::Error, "Cannot export YAML", Some(err), tx);
            }
        }
    }

    pub fn save_options_to_players(&mut self, tx: &mut Tx) {
        let yaml = match self.generate_current_yaml() {
            Ok(y) => y,
            Err(err) => {
                self.push_toast(ToastKind::Error, "Cannot save YAML", Some(err), tx);
                return;
            }
        };

        let target = if let Some(existing) = self
            .options_editor
            .document
            .as_ref()
            .and_then(|d| d.loaded_file_path.clone())
        {
            existing
        } else {
            let Some(ref inst) = self.ap_install else {
                self.push_toast(
                    ToastKind::Error,
                    "No Archipelago installation found",
                    None,
                    tx,
                );
                return;
            };
            let name = self
                .options_editor
                .document
                .as_ref()
                .map(|d| d.player_name.as_str())
                .unwrap_or("Player");
            inst.user_path.join("Players").join(safe_yaml_filename(name))
        };

        match save_player_yaml_file(&target, &yaml) {
            Ok(()) => {
                if let Some(ref mut doc) = self.options_editor.document {
                    doc.loaded_file_path = Some(target.clone());
                    doc.dirty = false;
                }
                self.refresh_player_yamls();
                self.push_toast(
                    ToastKind::Success,
                    format!("Saved {}", file_display_name(&target)),
                    Some(target.display().to_string()),
                    tx,
                );
            }
            Err(err) => {
                self.push_toast(ToastKind::Error, "Could not save YAML file", Some(err), tx);
            }
        }
    }

    pub fn export_options_as(&mut self, tx: &mut Tx) {
        let yaml = match self.generate_current_yaml() {
            Ok(y) => y,
            Err(err) => {
                self.push_toast(ToastKind::Error, "Cannot export YAML", Some(err), tx);
                return;
            }
        };

        let player_name = self
            .options_editor
            .document
            .as_ref()
            .map(|d| d.player_name.clone())
            .unwrap_or_else(|| "Player".into());
        let mut opts = FileDialogOptions {
            title: "Export Options File As...".into(),
            file_name: Some(safe_yaml_filename(&player_name)),
            ..Default::default()
        }
        .filter("YAML", &["yaml", "yml"]);

        if let Some(ref inst) = self.ap_install {
            let players_dir = inst.user_path.join("Players");
            if players_dir.is_dir() {
                opts.directory = Some(players_dir);
            }
        }

        tx.save_file(opts, move |st: &mut LauncherState, res, tx| match res {
            Ok(Some(path)) => match save_player_yaml_file(&path, &yaml) {
                Ok(()) => {
                    if let Some(ref mut doc) = st.options_editor.document {
                        doc.loaded_file_path = Some(path.clone());
                        doc.dirty = false;
                    }
                    st.refresh_player_yamls();
                    st.push_toast(
                        ToastKind::Success,
                        "File saved successfully.",
                        Some(path.display().to_string()),
                        tx,
                    );
                }
                Err(err) => {
                    st.push_toast(ToastKind::Error, "Could not save file.", Some(err), tx);
                }
            },
            Ok(None) => {}
            Err(e) => {
                st.push_toast(
                    ToastKind::Error,
                    "Could not open save dialog",
                    Some(e.to_string()),
                    tx,
                );
            }
        });
    }

    // ── Collection Editor Modal (OptionSet / OptionList / OptionCounter) ─────

    pub fn open_collection_editor(&mut self, option_name: &str) {
        let Some(game) = self.options_editor.current_game_schema().cloned() else {
            return;
        };
        let Some(opt) = game.find_option(option_name) else {
            return;
        };
        let Some(doc) = self.options_editor.document.as_ref() else {
            return;
        };
        let valid_keys = game.resolve_valid_keys(opt);

        let (kind, list_items, counter_items) = match &opt.kind {
            OptionKind::OptionSet { .. } => {
                let items = match doc.values.get(option_name).map(|e| &e.value) {
                    Some(OptionValue::Set(v)) => v.clone(),
                    _ => Vec::new(),
                };
                (CollectionKind::Set, items, BTreeMap::new())
            }
            OptionKind::OptionList { .. } => {
                let items = match doc.values.get(option_name).map(|e| &e.value) {
                    Some(OptionValue::List(v)) => v.clone(),
                    _ => Vec::new(),
                };
                (CollectionKind::List, items, BTreeMap::new())
            }
            OptionKind::OptionCounter { min, max, .. } => {
                let map = match doc.values.get(option_name).map(|e| &e.value) {
                    Some(OptionValue::Counter(m)) => m.clone(),
                    _ => BTreeMap::new(),
                };
                (
                    CollectionKind::Counter {
                        min: *min,
                        max: *max,
                    },
                    Vec::new(),
                    map,
                )
            }
            _ => return,
        };

        self.options_editor.open_select = None;
        self.collection_editor = Some(CollectionEditorState {
            option_name: opt.name.clone(),
            display_name: opt.display_name.clone(),
            doc: opt.doc.clone(),
            kind,
            valid_keys,
            input: TextEdit::new(""),
            validation_error: None,
            list_items,
            counter_items,
        });
        self.open_modal = Some(ModalKind::OptionCollectionEditor);
    }

    pub fn collection_add_item(&mut self, candidate: Option<String>) {
        let Some(ref mut ce) = self.collection_editor else {
            return;
        };
        let raw = candidate.unwrap_or_else(|| ce.input.text.clone());
        let trimmed = raw.trim().to_owned();
        if trimmed.is_empty() {
            return;
        }

        // Enforce valid_keys when non-empty (exact match or unique case-insensitive match)
        let resolved = if !ce.valid_keys.is_empty() {
            if ce.valid_keys.iter().any(|k| k == &trimmed) {
                trimmed
            } else {
                let lower = trimmed.to_ascii_lowercase();
                let ci: Vec<&String> = ce
                    .valid_keys
                    .iter()
                    .filter(|k| k.to_ascii_lowercase() == lower)
                    .collect();
                if ci.len() == 1 {
                    ci[0].clone()
                } else {
                    ce.validation_error =
                        Some("Item must be a valid key for this option.".to_owned());
                    return;
                }
            }
        } else {
            trimmed
        };

        match ce.kind {
            CollectionKind::Set => {
                if ce.list_items.iter().any(|x| x == &resolved) {
                    ce.validation_error = Some("This value is already in the set.".to_owned());
                    return;
                }
                ce.list_items.push(resolved);
                ce.list_items.sort();
            }
            CollectionKind::List => {
                ce.list_items.push(resolved);
            }
            CollectionKind::Counter { min, max } => {
                if ce.counter_items.contains_key(&resolved) {
                    ce.validation_error = Some("This value is already in the set.".to_owned());
                    return;
                }
                let lo = min.unwrap_or(0);
                let hi = max.unwrap_or(i64::MAX);
                let init_val = 1_i64.clamp(lo, hi);
                ce.counter_items.insert(resolved, init_val);
            }
        }

        ce.validation_error = None;
        ce.input.clear();
    }

    pub fn collection_remove_list_index(&mut self, idx: usize) {
        if let Some(ref mut ce) = self.collection_editor {
            if idx < ce.list_items.len() {
                ce.list_items.remove(idx);
                ce.validation_error = None;
            }
        }
    }

    pub fn collection_remove_counter_key(&mut self, key: &str) {
        if let Some(ref mut ce) = self.collection_editor {
            ce.counter_items.remove(key);
            ce.validation_error = None;
        }
    }

    pub fn collection_adjust_counter(&mut self, key: &str, delta: i64) {
        if let Some(ref mut ce) = self.collection_editor {
            let (min, max) = match ce.kind {
                CollectionKind::Counter { min, max } => (min, max),
                _ => return,
            };
            if let Some(val) = ce.counter_items.get_mut(key) {
                let lo = min.unwrap_or(0);
                let hi = max.unwrap_or(100_000);
                *val = val.saturating_add(delta).clamp(lo, hi);
            }
        }
    }

    pub fn collection_clear_all(&mut self) {
        if let Some(ref mut ce) = self.collection_editor {
            ce.list_items.clear();
            ce.counter_items.clear();
            ce.validation_error = None;
        }
    }

    pub fn collection_apply(&mut self) {
        let Some(ce) = self.collection_editor.take() else {
            self.open_modal = None;
            return;
        };
        if let Some(ref mut doc) = self.options_editor.document {
            let new_val = match ce.kind {
                CollectionKind::Set => OptionValue::Set(ce.list_items),
                CollectionKind::List => OptionValue::List(ce.list_items),
                CollectionKind::Counter { .. } => OptionValue::Counter(ce.counter_items),
            };
            doc.set_value(&ce.option_name, new_val);
        }
        self.open_modal = None;
    }

    pub fn collection_cancel(&mut self) {
        self.collection_editor = None;
        self.open_modal = None;
    }

    // ── Weighted Options Editor actions ──────────────────────────────────────

    pub fn open_weights_editor(&mut self, option_name: &str) {
        let Some(game) = self.options_editor.current_game_schema().cloned() else {
            return;
        };
        let Some(opt) = game.find_option(option_name).cloned() else {
            return;
        };
        if !opt.kind.supports_weights() {
            return;
        }

        let entry = self
            .options_editor
            .document
            .as_ref()
            .and_then(|d| d.values.get(option_name))
            .cloned()
            .unwrap_or_else(|| opt.default_entry());

        let mut labels = BTreeMap::new();
        let mut quick_keys: Vec<(String, String)> = Vec::new();
        let mut allow_custom_key = false;
        let mut entries = BTreeMap::new();

        match &opt.kind {
            OptionKind::Toggle { .. } => {
                labels.insert("true".into(), "Enabled (true)".into());
                labels.insert("false".into(), "Disabled (false)".into());
                quick_keys.push(("true".into(), "Enabled (true)".into()));
                quick_keys.push(("false".into(), "Disabled (false)".into()));
                if let OptionValue::Weighted(map) = &entry.value {
                    entries = map.clone();
                } else {
                    let cur_bool = matches!(entry.value, OptionValue::Bool(true));
                    entries.insert("true".into(), if cur_bool { 50 } else { 0 });
                    entries.insert("false".into(), if cur_bool { 0 } else { 50 });
                }
            }
            OptionKind::Choice { choices, .. } => {
                for c in choices {
                    labels.insert(c.key.clone(), c.label.clone());
                    quick_keys.push((c.key.clone(), c.label.clone()));
                }
                if opt.can_randomize {
                    labels.insert("random".into(), "Random".into());
                    quick_keys.push(("random".into(), "Random".into()));
                }
                if let OptionValue::Weighted(map) = &entry.value {
                    entries = map.clone();
                    // Also show any missing known choices with 0 so users can slide them up easily
                    for c in choices {
                        entries.entry(c.key.clone()).or_insert(0);
                    }
                } else {
                    let active_key = entry.value.to_weight_key().unwrap_or_default();
                    for c in choices {
                        let w = if c.key == active_key { 50 } else { 0 };
                        entries.insert(c.key.clone(), w);
                    }
                    if entries.is_empty() && !active_key.is_empty() {
                        entries.insert(active_key, 50);
                    }
                }
            }
            OptionKind::TextChoice { choices, .. } => {
                allow_custom_key = true;
                for c in choices {
                    labels.insert(c.key.clone(), c.label.clone());
                    quick_keys.push((c.key.clone(), c.label.clone()));
                }
                if opt.can_randomize {
                    labels.insert("random".into(), "Random".into());
                    quick_keys.push(("random".into(), "Random".into()));
                }
                if let OptionValue::Weighted(map) = &entry.value {
                    entries = map.clone();
                } else {
                    let active_key = entry.value.to_weight_key().unwrap_or_default();
                    if !active_key.is_empty() {
                        entries.insert(active_key.clone(), 50);
                    }
                    for c in choices {
                        entries.entry(c.key.clone()).or_insert(0);
                    }
                }
            }
            OptionKind::Range {
                range_start,
                range_end,
                default,
            } => {
                allow_custom_key = true;
                quick_keys.push((range_start.to_string(), format!("Min ({range_start})")));
                quick_keys.push((default.to_string(), format!("Default ({default})")));
                quick_keys.push((range_end.to_string(), format!("Max ({range_end})")));
                if opt.can_randomize {
                    quick_keys.push(("random".into(), "random".into()));
                    quick_keys.push(("random-low".into(), "random-low".into()));
                    quick_keys.push(("random-high".into(), "random-high".into()));
                }
                if let OptionValue::Weighted(map) = &entry.value {
                    entries = map.clone();
                } else if let Some(k) = entry.value.to_weight_key() {
                    entries.insert(k, 50);
                }
            }
            OptionKind::NamedRange {
                range_start,
                range_end,
                special_range_names,
                ..
            } => {
                allow_custom_key = true;
                for (sk, sv) in special_range_names {
                    let lbl = format!("{sk} ({sv})");
                    labels.insert(sk.clone(), lbl.clone());
                    quick_keys.push((sk.clone(), lbl));
                }
                quick_keys.push((range_start.to_string(), format!("Min ({range_start})")));
                quick_keys.push((range_end.to_string(), format!("Max ({range_end})")));
                if opt.can_randomize {
                    quick_keys.push(("random".into(), "random".into()));
                    quick_keys.push(("random-low".into(), "random-low".into()));
                    quick_keys.push(("random-high".into(), "random-high".into()));
                }
                if let OptionValue::Weighted(map) = &entry.value {
                    entries = map.clone();
                } else {
                    if let Some(k) = entry.value.to_weight_key() {
                        entries.insert(k, 50);
                    }
                    for sk in special_range_names.keys() {
                        entries.entry(sk.clone()).or_insert(0);
                    }
                }
            }
            OptionKind::FreeText { .. } => {
                allow_custom_key = true;
                if let OptionValue::Weighted(map) = &entry.value {
                    entries = map.clone();
                } else if let Some(k) = entry.value.to_weight_key() {
                    if !k.is_empty() {
                        entries.insert(k, 50);
                    }
                }
            }
            _ => return,
        }

        self.weights_editor = Some(WeightsEditorState {
            option_name: opt.name,
            display_name: opt.display_name,
            doc: opt.doc,
            kind: opt.kind,
            entries,
            labels,
            quick_keys,
            allow_custom_key,
            custom_input: TextEdit::new(""),
            validation_error: None,
        });
        self.options_editor.open_select = None;
        self.open_modal = Some(ModalKind::OptionWeightsEditor);
    }

    pub fn weights_set(&mut self, key: &str, weight: u64) {
        if let Some(ref mut we) = self.weights_editor {
            we.entries.insert(key.to_owned(), weight.min(1000));
            we.validation_error = None;
        }
    }

    pub fn weights_adjust(&mut self, key: &str, delta: i64) {
        if let Some(ref mut we) = self.weights_editor {
            let cur = we.entries.get(key).copied().unwrap_or(0) as i64;
            let next = (cur + delta).clamp(0, 1000) as u64;
            we.entries.insert(key.to_owned(), next);
            we.validation_error = None;
        }
    }

    pub fn weights_add_key(&mut self, candidate: Option<String>) {
        let Some(ref mut we) = self.weights_editor else {
            return;
        };
        let raw = candidate.unwrap_or_else(|| we.custom_input.text.clone());
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            we.validation_error = Some("Enter a value or key to add.".to_owned());
            return;
        }

        // Validate range bounds for Range / NamedRange custom inputs
        let lower = trimmed.to_ascii_lowercase();
        let is_random_expr = lower == "random" || lower.starts_with("random-");
        match &we.kind {
            OptionKind::Range {
                range_start,
                range_end,
                ..
            } if !is_random_expr && !matches!(lower.as_str(), "low" | "high") => {
                match trimmed.parse::<i64>() {
                    Ok(v) if v >= *range_start && v <= *range_end => {}
                    Ok(v) => {
                        we.validation_error = Some(format!(
                            "Value {v} must be between {range_start} and {range_end}."
                        ));
                        return;
                    }
                    Err(_) => {
                        we.validation_error = Some(format!(
                            "Enter an integer between {range_start} and {range_end}, or 'random'."
                        ));
                        return;
                    }
                }
            }
            OptionKind::NamedRange {
                range_start,
                range_end,
                special_range_names,
                ..
            } if !is_random_expr && !matches!(lower.as_str(), "low" | "high") => {
                let is_special = special_range_names
                    .keys()
                    .any(|sk| sk.eq_ignore_ascii_case(trimmed));
                if !is_special {
                    match trimmed.parse::<i64>() {
                        Ok(v) if v >= *range_start && v <= *range_end => {}
                        Ok(v) => {
                            we.validation_error = Some(format!(
                                "Value {v} must be between {range_start} and {range_end}."
                            ));
                            return;
                        }
                        Err(_) => {
                            we.validation_error = Some(format!(
                                "Enter a named preset, integer ({range_start}..={range_end}), or 'random'."
                            ));
                            return;
                        }
                    }
                }
            }
            _ => {}
        }

        let entry = we.entries.entry(trimmed.to_owned()).or_insert(0);
        if *entry == 0 {
            *entry = 50;
        }
        we.custom_input.clear();
        we.validation_error = None;
    }

    pub fn weights_remove_key(&mut self, key: &str) {
        if let Some(ref mut we) = self.weights_editor {
            we.entries.remove(key);
            we.validation_error = None;
        }
    }

    pub fn weights_equalize(&mut self) {
        if let Some(ref mut we) = self.weights_editor {
            let has_positive = we.entries.values().any(|&w| w > 0);
            for w in we.entries.values_mut() {
                if !has_positive || *w > 0 {
                    *w = 50;
                }
            }
            we.validation_error = None;
        }
    }

    pub fn weights_clear_zeros(&mut self) {
        if let Some(ref mut we) = self.weights_editor {
            we.entries.retain(|_, w| *w > 0);
            we.validation_error = None;
        }
    }

    pub fn weights_convert_to_single(&mut self, tx: &mut Tx) {
        let Some(we) = self.weights_editor.take() else {
            self.open_modal = None;
            return;
        };
        let best_key = we
            .entries
            .iter()
            .max_by_key(|(_, w)| **w)
            .map(|(k, _)| k.clone());
        let opt_schema = self
            .options_editor
            .current_game_schema()
            .and_then(|g| g.find_option(&we.option_name))
            .cloned();
        if let (Some(key), Some(opt), Some(doc)) =
            (best_key, opt_schema, self.options_editor.document.as_mut())
        {
            let val = parse_single_value_from_key(&opt, &key);
            doc.set_value(&we.option_name, val);
            if matches!(opt.kind, OptionKind::FreeText { .. } | OptionKind::TextChoice { .. }) {
                self.options_editor
                    .option_text_edits
                    .insert(we.option_name.clone(), TextEdit::new(&key));
            }
            self.push_toast(
                ToastKind::Info,
                format!("Converted {} to single value", we.display_name),
                Some(key),
                tx,
            );
        }
        self.open_modal = None;
    }

    pub fn weights_apply(&mut self) {
        let Some(ref mut we) = self.weights_editor else {
            self.open_modal = None;
            return;
        };
        let total: u64 = we.entries.values().sum();
        if total == 0 {
            we.validation_error =
                Some("Total weight must be greater than 0 before applying.".to_owned());
            return;
        }
        let we = self.weights_editor.take().unwrap();
        let positive_entries: BTreeMap<String, u64> = we
            .entries
            .into_iter()
            .filter(|(_, w)| *w > 0)
            .collect();

        if positive_entries.len() == 1 {
            // Single positive entry: unwrap to a clean single value if not a random-* key
            let (only_key, _) = positive_entries.iter().next().unwrap();
            let lower = only_key.to_ascii_lowercase();
            let opt_schema = self
                .options_editor
                .current_game_schema()
                .and_then(|g| g.find_option(&we.option_name))
                .cloned();
            if let (Some(opt), Some(doc)) = (opt_schema, self.options_editor.document.as_mut()) {
                if lower == "random" && opt.can_randomize {
                    doc.set_random(&we.option_name, true);
                } else {
                    let val = parse_single_value_from_key(&opt, only_key);
                    doc.set_value(&we.option_name, val);
                }
            }
        } else if let Some(ref mut doc) = self.options_editor.document {
            doc.set_value(&we.option_name, OptionValue::Weighted(positive_entries));
        }
        self.open_modal = None;
    }

    pub fn weights_cancel(&mut self) {
        self.weights_editor = None;
        self.open_modal = None;
    }

    // ── Pre-submit YAML Validation actions ───────────────────────────────────

    pub fn open_yaml_validation(&mut self, tx: &mut Tx) {
        let Some(game) = self.options_editor.current_game_schema().cloned() else {
            self.push_toast(
                ToastKind::Warning,
                "No game selected",
                Some("Select a game in the Options Editor first.".into()),
                tx,
            );
            return;
        };
        let Some(doc) = self.options_editor.document.as_ref() else {
            return;
        };
        let issues = validate_options_document(doc, &game);
        self.yaml_validation.issues = issues;
        self.yaml_validation.roll_result = None;
        self.options_editor.open_select = None;
        self.open_modal = Some(ModalKind::YamlValidation);
    }

    pub fn start_yaml_test_roll(&mut self, tx: &mut Tx) {
        if self.yaml_validation.roll_running {
            return;
        }
        let yaml_content = match self.generate_current_yaml() {
            Ok(y) => y,
            Err(e) => {
                self.push_toast(ToastKind::Error, "Cannot test roll YAML", Some(e), tx);
                return;
            }
        };
        let player_name = self
            .options_editor
            .document
            .as_ref()
            .map(|d| d.player_name.clone())
            .unwrap_or_else(|| "Player".to_owned());

        if self.disable_process_spawn {
            let res = YamlRollResult {
                success: true,
                exit_code: Some(0),
                summary: "Test roll succeeded (simulated in test mode).".to_owned(),
                log: format!("Simulated Generate --skip_output for {player_name}."),
            };
            self.yaml_validation.roll_result = Some(res);
            self.test_launched
                .push(("ValidateYAML".to_owned(), vec![player_name]));
            return;
        }

        let Some(install) = self.ap_install.clone() else {
            self.push_toast(
                ToastKind::Error,
                "No Archipelago installation found",
                Some("Configure an Archipelago installation to run a live test roll.".into()),
                tx,
            );
            return;
        };

        let (res_tx, res_rx) = mpsc::channel();
        self.yaml_validation.roll_running = true;
        self.yaml_validation.roll_result = None;
        self.yaml_validation.roll_rx = Some(res_rx);
        let waker = self.waker.clone();

        std::thread::spawn(move || {
            let result = run_yaml_validation_roll(&install, &player_name, &yaml_content);
            let _ = res_tx.send(result);
            if let Some(ref w) = waker {
                w();
            }
        });
    }

    pub fn close_yaml_validation(&mut self) {
        self.open_modal = None;
    }

    // ── Generate & Host screen actions ───────────────────────────────────────

    pub fn open_generate_host(&mut self, tx: &mut Tx) {
        self.active_view = AppView::GenerateHost;
        self.context_menu = None;
        self.options_editor.open_select = None;
        self.refresh_generate_host_files();
        // Default-select all player YAMLs if nothing is selected yet
        if self.generate_host.selected_yamls.is_empty()
            && !self.generate_host.player_yamls.is_empty()
        {
            for p in &self.generate_host.player_yamls {
                self.generate_host.selected_yamls.insert(p.clone());
            }
        }
        tx.instant();
    }

    pub fn refresh_generate_host_files(&mut self) {
        let Some(ref install) = self.ap_install else {
            self.generate_host.player_yamls.clear();
            self.generate_host.output_zips.clear();
            return;
        };
        let yamls = list_player_yamls(&install.user_path);
        let valid_set: BTreeSet<PathBuf> = yamls.iter().cloned().collect();
        self.generate_host
            .selected_yamls
            .retain(|p| valid_set.contains(p));
        self.generate_host.player_yamls = yamls;
        self.generate_host.output_zips = list_output_zips(&install.user_path);
    }

    pub fn toggle_generate_yaml(&mut self, path: &Path) {
        if self.generate_host.selected_yamls.contains(path) {
            self.generate_host.selected_yamls.remove(path);
        } else {
            self.generate_host.selected_yamls.insert(path.to_path_buf());
        }
    }

    pub fn select_all_generate_yamls(&mut self) {
        for p in &self.generate_host.player_yamls {
            self.generate_host.selected_yamls.insert(p.clone());
        }
    }

    pub fn clear_generate_yamls(&mut self) {
        self.generate_host.selected_yamls.clear();
    }

    pub fn start_generate(&mut self, tx: &mut Tx) {
        if self.generate_host.running {
            return;
        }
        let selected: Vec<PathBuf> = self
            .generate_host
            .player_yamls
            .iter()
            .filter(|p| self.generate_host.selected_yamls.contains(*p))
            .cloned()
            .collect();
        if selected.is_empty() {
            self.push_toast(
                ToastKind::Warning,
                "No player YAMLs selected",
                Some("Check at least one YAML file in Players/ before generating.".into()),
                tx,
            );
            return;
        }

        let cfg = GenerateConfig {
            selected_yamls: selected,
            seed: self.generate_host.seed_edit.text.trim().to_owned(),
            spoiler: self.generate_host.spoiler,
            race: self.generate_host.race,
            skip_prog_balancing: self.generate_host.skip_prog_balancing,
        };

        self.generate_host.log_lines.clear();
        self.generate_host.last_success = None;
        self.generate_host.last_error = None;
        self.generate_host.last_output_zip = None;

        if self.disable_process_spawn {
            let fake_zip = self
                .ap_install
                .as_ref()
                .map(|i| i.user_path.join("output").join("AP_123456.zip"))
                .unwrap_or_else(|| PathBuf::from("AP_123456.zip"));
            self.generate_host.log_lines.push(format!(
                "Simulated generation for {} player YAML(s) (spoiler={}, race={}).",
                cfg.selected_yamls.len(),
                cfg.spoiler,
                cfg.race
            ));
            self.generate_host.last_success = Some(true);
            self.generate_host.last_output_zip = Some(fake_zip.clone());
            self.test_launched.push((
                "GenerateHost".to_owned(),
                vec![format!("count={}", cfg.selected_yamls.len())],
            ));
            self.push_toast(
                ToastKind::Success,
                "Multiworld generated",
                Some(file_display_name(&fake_zip)),
                tx,
            );
            return;
        }

        let Some(install) = self.ap_install.clone() else {
            self.push_toast(
                ToastKind::Error,
                "No Archipelago installation found",
                Some("Configure an Archipelago installation to generate multiworlds.".into()),
                tx,
            );
            return;
        };

        let (gen_tx, gen_rx) = mpsc::channel();
        match spawn_generate_job(install, cfg, gen_tx, self.waker.clone()) {
            Ok(cancel_flag) => {
                self.generate_host.running = true;
                self.generate_host.gen_rx = Some(gen_rx);
                self.generate_host.cancel_flag = Some(cancel_flag);
                self.generate_host
                    .log_lines
                    .push("Starting Archipelago Generate...".to_owned());
            }
            Err(e) => {
                self.generate_host.last_success = Some(false);
                self.generate_host.last_error = Some(e.clone());
                self.push_toast(ToastKind::Error, "Could not start Generate", Some(e), tx);
            }
        }
    }

    pub fn cancel_generate(&mut self) {
        if let Some(ref flag) = self.generate_host.cancel_flag {
            flag.store(true, Ordering::Relaxed);
            self.generate_host
                .log_lines
                .push("Cancelling generation...".to_owned());
        }
    }

    pub fn host_zip_locally(&mut self, zip_path: PathBuf, tx: &mut Tx) {
        let zip_arg = zip_path.to_string_lossy().into_owned();
        if self.disable_process_spawn {
            self.test_launched
                .push(("Host".to_owned(), vec![zip_arg.clone()]));
            self.push_toast(
                ToastKind::Info,
                "Hosting multiworld...",
                Some(file_display_name(&zip_path)),
                tx,
            );
            return;
        }
        let Some(ref install) = self.ap_install else {
            self.push_toast(ToastKind::Error, "No Archipelago installation found", None, tx);
            return;
        };
        let host_comp = self
            .components
            .iter()
            .find(|c| {
                c.display_name == "Host"
                    || c.script_name.as_deref() == Some("MultiServer")
                    || c.frozen_name.as_deref() == Some("ArchipelagoServer")
            })
            .cloned()
            .unwrap_or_else(multiserver_component_entry);

        match launch_component(install, &host_comp, &[zip_arg]) {
            Ok(outcome) => self.push_toast(
                ToastKind::Success,
                format!("Hosting {}", file_display_name(&zip_path)),
                Some(outcome.toast_message),
                tx,
            ),
            Err(e) => self.push_toast(ToastKind::Error, "Failed to start Host server", Some(e), tx),
        }
    }

    pub fn open_output_folder(&mut self, tx: &mut Tx) {
        let Some(ref install) = self.ap_install else {
            return;
        };
        let out_dir = install.user_path.join("output");
        let _ = std::fs::create_dir_all(&out_dir);
        if self.disable_process_spawn {
            self.test_launched.push((
                "OpenOutputFolder".to_owned(),
                vec![out_dir.to_string_lossy().into_owned()],
            ));
            return;
        }
        match open_path_os(&out_dir) {
            Ok(()) => self.push_toast(
                ToastKind::Info,
                "Opened output folder",
                Some(out_dir.display().to_string()),
                tx,
            ),
            Err(e) => self.push_toast(ToastKind::Error, "Could not open output folder", Some(e), tx),
        }
    }

    pub fn open_players_folder(&mut self, tx: &mut Tx) {
        let Some(ref install) = self.ap_install else {
            return;
        };
        let players_dir = install.user_path.join("Players");
        let _ = std::fs::create_dir_all(&players_dir);
        if self.disable_process_spawn {
            self.test_launched.push((
                "OpenPlayersFolder".to_owned(),
                vec![players_dir.to_string_lossy().into_owned()],
            ));
            return;
        }
        match open_path_os(&players_dir) {
            Ok(()) => self.push_toast(
                ToastKind::Info,
                "Opened Players folder",
                Some(players_dir.display().to_string()),
                tx,
            ),
            Err(e) => {
                self.push_toast(ToastKind::Error, "Could not open Players folder", Some(e), tx)
            }
        }
    }
}

pub fn component_slug(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

pub fn demo_components() -> Vec<ComponentEntry> {
    vec![
        ComponentEntry {
            display_name: "Host".into(),
            description: "Host a generated multiworld on your computer.".into(),
            component_type: ComponentType::Misc,
            script_name: Some("MultiServer".into()),
            frozen_name: Some("ArchipelagoServer".into()),
            cli: true,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![".archipelago".into(), ".zip".into()],
            has_custom_file_identifier: false,
            has_func: false,
        },
        ComponentEntry {
            display_name: "Generate".into(),
            description: "Generate a multiworld with the YAMLs in the players folder.".into(),
            component_type: ComponentType::Misc,
            script_name: Some("Generate".into()),
            frozen_name: Some("ArchipelagoGenerate".into()),
            cli: true,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: false,
        },
        ComponentEntry {
            display_name: "Options Creator".into(),
            description: "Visual creator for Archipelago option files.".into(),
            component_type: ComponentType::Tool,
            script_name: Some("OptionsCreator".into()),
            frozen_name: Some("ArchipelagoOptionsCreator".into()),
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: false,
        },
        ComponentEntry {
            display_name: "Install APWorld".into(),
            description: "Install an APWorld to play games not included with Archipelago by default.".into(),
            component_type: ComponentType::Misc,
            script_name: None,
            frozen_name: None,
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![".apworld".into()],
            has_custom_file_identifier: false,
            has_func: true,
        },
        ComponentEntry {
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
        },
        ComponentEntry {
            display_name: "SNI Client".into(),
            description: "Connect SNES games (A Link to the Past, Super Metroid, EarthBound) via SNI.".into(),
            component_type: ComponentType::Client,
            script_name: Some("SNIClient".into()),
            frozen_name: Some("ArchipelagoSNIClient".into()),
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: Some("A Link to the Past".into()),
            supports_uri: true,
            suffixes: vec![".aplttp".into(), ".apsm".into()],
            has_custom_file_identifier: false,
            has_func: true,
        },
        ComponentEntry {
            display_name: "BizHawk Client".into(),
            description: "Universal emulator bridge for GBA, N64, GBC, and PS1 worlds.".into(),
            component_type: ComponentType::Client,
            script_name: Some("BizHawkClient".into()),
            frozen_name: Some("ArchipelagoBizHawkClient".into()),
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: Some("Pokemon Emerald".into()),
            supports_uri: true,
            suffixes: vec![".apemerald".into(), ".apred".into(), ".apladx".into()],
            has_custom_file_identifier: false,
            has_func: true,
        },
        ComponentEntry {
            display_name: "KH2 Client".into(),
            description: "Connect Kingdom Hearts II Final Mix to an Archipelago multiworld.".into(),
            component_type: ComponentType::Client,
            script_name: None,
            frozen_name: None,
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: Some("Kingdom Hearts 2".into()),
            supports_uri: true,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: true,
        },
        ComponentEntry {
            display_name: "OoT Client".into(),
            description: "Ocarina of Time multiworld client and ROM patcher.".into(),
            component_type: ComponentType::Client,
            script_name: Some("OoTClient".into()),
            frozen_name: Some("ArchipelagoOoTClient".into()),
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: Some("Ocarina of Time".into()),
            supports_uri: false,
            suffixes: vec![".apz5".into()],
            has_custom_file_identifier: false,
            has_func: false,
        },
        ComponentEntry {
            display_name: "LttP Adjuster".into(),
            description: "Customize sprite, heart color, music, and QoL options on ALttP ROMs.".into(),
            component_type: ComponentType::Adjuster,
            script_name: Some("LttPAdjuster".into()),
            frozen_name: Some("ArchipelagoLttPAdjuster".into()),
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: false,
        },
        ComponentEntry {
            display_name: "OoT Adjuster".into(),
            description: "Customize cosmetic settings for Ocarina of Time randomized ROMs.".into(),
            component_type: ComponentType::Adjuster,
            script_name: Some("OoTAdjuster".into()),
            frozen_name: Some("ArchipelagoOoTAdjuster".into()),
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: false,
        },
        ComponentEntry {
            display_name: "Open host.yaml".into(),
            description: "Open the host.yaml file to change settings for generation, games, and more.".into(),
            component_type: ComponentType::Misc,
            script_name: None,
            frozen_name: None,
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: true,
        },
        ComponentEntry {
            display_name: "Open Patch".into(),
            description: "Open a patch file, downloaded from the room page or provided by the host.".into(),
            component_type: ComponentType::Misc,
            script_name: None,
            frozen_name: None,
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: true,
        },
        ComponentEntry {
            display_name: "Generate Template Options".into(),
            description: "Generate template YAMLs for currently installed games.".into(),
            component_type: ComponentType::Misc,
            script_name: None,
            frozen_name: None,
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: true,
        },
        ComponentEntry {
            display_name: "Export Datapackage".into(),
            description: "Write item/location data for installed worlds to a file and open it.".into(),
            component_type: ComponentType::Tool,
            script_name: None,
            frozen_name: None,
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: true,
        },
        ComponentEntry {
            display_name: "Browse Files".into(),
            description: "Open the Archipelago installation folder in your file browser.".into(),
            component_type: ComponentType::Misc,
            script_name: None,
            frozen_name: None,
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: true,
        },
        ComponentEntry {
            display_name: "Archipelago Website".into(),
            description: "Open archipelago.gg in your browser.".into(),
            component_type: ComponentType::Misc,
            script_name: None,
            frozen_name: None,
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: true,
        },
        ComponentEntry {
            display_name: "Discord Server".into(),
            description: "Join the Discord server to play public multiworlds, report issues, or just chat!".into(),
            component_type: ComponentType::Misc,
            script_name: None,
            frozen_name: None,
            cli: false,
            icon_key: "discord".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: true,
        },
    ]
}
