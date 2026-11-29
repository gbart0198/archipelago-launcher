//! Archipelago Options schema cache, live editor document model, preset application,
//! and lossless YAML import/export with full Archipelago parity.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_yaml::{Mapping, Value};

use crate::ap::CACHE_SCHEMA_VERSION;
use crate::ap::cache::atomic_write_bytes;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptionsSchemaCache {
    pub schema_version: u32,
    pub fingerprint: String,
    pub ap_version: String,
    pub games: Vec<GameOptionsSchema>,
}

impl OptionsSchemaCache {
    pub fn find_game(&self, game_name: &str) -> Option<&GameOptionsSchema> {
        self.games.iter().find(|g| g.game == game_name)
    }

    pub fn first_editable_game(&self) -> Option<&GameOptionsSchema> {
        self.games
            .iter()
            .find(|g| g.options_page == OptionsPage::BuiltIn)
            .or_else(|| self.games.first())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionsPage {
    BuiltIn,
    None,
    ExternalUrl(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameOptionsSchema {
    pub game: String,
    #[serde(default)]
    pub world_version: Option<String>,
    pub options_page: OptionsPage,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub item_groups: Vec<String>,
    #[serde(default)]
    pub locations: Vec<String>,
    #[serde(default)]
    pub location_groups: Vec<String>,
    #[serde(default)]
    pub presets: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
    #[serde(default)]
    pub groups: Vec<OptionGroupSchema>,
}

impl GameOptionsSchema {
    pub fn all_options(&self) -> impl Iterator<Item = &OptionSchema> {
        self.groups.iter().flat_map(|g| g.options.iter())
    }

    pub fn find_option(&self, name: &str) -> Option<&OptionSchema> {
        self.all_options().find(|o| o.name == name)
    }

    /// Resolves the full sorted, deduplicated valid key pool for a collection option
    /// (matching `OptionsCreator.py:456-464`).
    pub fn resolve_valid_keys(&self, opt: &OptionSchema) -> Vec<String> {
        let (base_keys, verify_item, verify_loc, convert_groups) = match &opt.kind {
            OptionKind::OptionSet {
                valid_keys,
                verify_item_name,
                verify_location_name,
                convert_name_groups,
                ..
            }
            | OptionKind::OptionList {
                valid_keys,
                verify_item_name,
                verify_location_name,
                convert_name_groups,
                ..
            }
            | OptionKind::OptionCounter {
                valid_keys,
                verify_item_name,
                verify_location_name,
                convert_name_groups,
                ..
            } => (
                valid_keys.as_slice(),
                *verify_item_name,
                *verify_location_name,
                *convert_name_groups,
            ),
            _ => return Vec::new(),
        };

        let mut keys = BTreeSet::new();
        for k in base_keys {
            keys.insert(k.clone());
        }
        if verify_item {
            for item in &self.items {
                keys.insert(item.clone());
            }
            if convert_groups {
                for grp in &self.item_groups {
                    keys.insert(grp.clone());
                }
            }
        }
        if verify_loc {
            for loc in &self.locations {
                keys.insert(loc.clone());
            }
            if convert_groups {
                for grp in &self.location_groups {
                    keys.insert(grp.clone());
                }
            }
        }
        keys.into_iter().collect()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptionGroupSchema {
    pub name: String,
    #[serde(default)]
    pub start_collapsed: bool,
    #[serde(default)]
    pub options: Vec<OptionSchema>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChoiceItem {
    pub key: String,
    pub label: String,
    pub value: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OptionSchema {
    pub name: String,
    pub display_name: String,
    #[serde(default)]
    pub doc: String,
    #[serde(default)]
    pub visibility_simple_ui: bool,
    #[serde(default)]
    pub visibility_complex_ui: bool,
    #[serde(default)]
    pub visibility_template: bool,
    #[serde(default)]
    pub can_randomize: bool,
    #[serde(default)]
    pub default_is_random: bool,
    #[serde(flatten)]
    pub kind: OptionKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OptionKind {
    NamedRange {
        range_start: i64,
        range_end: i64,
        #[serde(default)]
        special_range_names: BTreeMap<String, i64>,
        default_int: i64,
        #[serde(default)]
        default_name: Option<String>,
    },
    Range {
        range_start: i64,
        range_end: i64,
        default: i64,
    },
    Toggle {
        default: bool,
    },
    TextChoice {
        #[serde(default)]
        choices: Vec<ChoiceItem>,
        #[serde(default)]
        default: String,
    },
    Choice {
        #[serde(default)]
        choices: Vec<ChoiceItem>,
        #[serde(default)]
        default: String,
    },
    FreeText {
        #[serde(default)]
        default: String,
    },
    OptionSet {
        #[serde(default)]
        default: Vec<String>,
        #[serde(default)]
        valid_keys: Vec<String>,
        #[serde(default)]
        verify_item_name: bool,
        #[serde(default)]
        verify_location_name: bool,
        #[serde(default)]
        convert_name_groups: bool,
    },
    OptionList {
        #[serde(default)]
        default: Vec<String>,
        #[serde(default)]
        valid_keys: Vec<String>,
        #[serde(default)]
        verify_item_name: bool,
        #[serde(default)]
        verify_location_name: bool,
        #[serde(default)]
        convert_name_groups: bool,
    },
    OptionCounter {
        #[serde(default)]
        default: BTreeMap<String, i64>,
        #[serde(default)]
        valid_keys: Vec<String>,
        #[serde(default)]
        verify_item_name: bool,
        #[serde(default)]
        verify_location_name: bool,
        #[serde(default)]
        convert_name_groups: bool,
        #[serde(default)]
        min: Option<i64>,
        #[serde(default)]
        max: Option<i64>,
    },
    Unsupported {
        type_name: String,
        #[serde(default)]
        default_yaml: String,
    },
}

impl OptionKind {
    /// Whether this option kind supports weighted distributions (`{option_a: 50, option_b: 50}`).
    pub fn supports_weights(&self) -> bool {
        matches!(
            self,
            OptionKind::Toggle { .. }
                | OptionKind::Choice { .. }
                | OptionKind::TextChoice { .. }
                | OptionKind::Range { .. }
                | OptionKind::NamedRange { .. }
                | OptionKind::FreeText { .. }
        )
    }
}

impl OptionSchema {
    pub fn default_value(&self) -> OptionValue {
        match &self.kind {
            OptionKind::NamedRange {
                default_int,
                default_name,
                ..
            } => OptionValue::NamedInt {
                value: *default_int,
                name: default_name.clone(),
            },
            OptionKind::Range { default, .. } => OptionValue::Int(*default),
            OptionKind::Toggle { default } => OptionValue::Bool(*default),
            OptionKind::TextChoice { default, .. } => OptionValue::String(default.clone()),
            OptionKind::Choice { default, .. } => OptionValue::String(default.clone()),
            OptionKind::FreeText { default } => OptionValue::String(default.clone()),
            OptionKind::OptionSet { default, .. } => OptionValue::Set(default.clone()),
            OptionKind::OptionList { default, .. } => OptionValue::List(default.clone()),
            OptionKind::OptionCounter { default, .. } => OptionValue::Counter(default.clone()),
            OptionKind::Unsupported { default_yaml, .. } => {
                let val = serde_yaml::from_str::<Value>(default_yaml).unwrap_or(Value::Null);
                OptionValue::RawYaml(val)
            }
        }
    }

    pub fn default_entry(&self) -> OptionEntryState {
        OptionEntryState {
            value: self.default_value(),
            is_random: self.default_is_random && self.can_randomize,
            random_raw: None,
            explicitly_present: self.visibility_simple_ui,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum OptionValue {
    Bool(bool),
    Int(i64),
    NamedInt { value: i64, name: Option<String> },
    String(String),
    Set(Vec<String>),
    List(Vec<String>),
    Counter(BTreeMap<String, i64>),
    Weighted(BTreeMap<String, u64>),
    RawYaml(Value),
}

impl OptionValue {
    pub fn is_weighted(&self) -> bool {
        matches!(self, OptionValue::Weighted(_))
    }

    /// Converts a scalar value into its YAML key string for seeding a weights map.
    pub fn to_weight_key(&self) -> Option<String> {
        match self {
            OptionValue::Bool(b) => Some(b.to_string()),
            OptionValue::Int(i) => Some(i.to_string()),
            OptionValue::NamedInt { value, name } => {
                Some(name.clone().unwrap_or_else(|| value.to_string()))
            }
            OptionValue::String(s) => Some(s.clone()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptionEntryState {
    pub value: OptionValue,
    pub is_random: bool,
    /// Preserves imported random expressions like `"random-low"` until toggled off or edited.
    pub random_raw: Option<Value>,
    /// Tracks whether this option should be emitted even if it is not `simple_ui`
    /// (e.g., modified via "Show Advanced" or imported from an existing YAML).
    pub explicitly_present: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptionsDocument {
    pub player_name: String,
    pub description: String,
    pub game: String,
    pub values: BTreeMap<String, OptionEntryState>,
    pub extra_top_level: BTreeMap<String, Value>,
    pub extra_game_keys: BTreeMap<String, Value>,
    pub loaded_file_path: Option<PathBuf>,
    pub dirty: bool,
}

impl OptionsDocument {
    pub fn from_schema(game: &GameOptionsSchema, ap_version: &str) -> Self {
        let mut values = BTreeMap::new();
        for opt in game.all_options() {
            values.insert(opt.name.clone(), opt.default_entry());
        }
        let ver = if ap_version.is_empty() || ap_version == "0.0.0" {
            "0.6.4"
        } else {
            ap_version
        };
        Self {
            player_name: String::new(),
            description: format!("YAML generated by Archipelago {ver}."),
            game: game.game.clone(),
            values,
            extra_top_level: BTreeMap::new(),
            extra_game_keys: BTreeMap::new(),
            loaded_file_path: None,
            dirty: false,
        }
    }

    pub fn reset_to_defaults(&mut self, game: &GameOptionsSchema) {
        self.values.clear();
        for opt in game.all_options() {
            self.values.insert(opt.name.clone(), opt.default_entry());
        }
        self.dirty = true;
    }

    pub fn set_value(&mut self, option_name: &str, value: OptionValue) {
        let entry = self
            .values
            .entry(option_name.to_owned())
            .or_insert_with(|| OptionEntryState {
                value: value.clone(),
                is_random: false,
                random_raw: None,
                explicitly_present: true,
            });
        entry.value = value;
        entry.is_random = false;
        entry.random_raw = None;
        entry.explicitly_present = true;
        self.dirty = true;
    }

    pub fn set_random(&mut self, option_name: &str, is_random: bool) {
        if let Some(entry) = self.values.get_mut(option_name) {
            entry.is_random = is_random;
            if !is_random {
                entry.random_raw = None;
            }
            entry.explicitly_present = true;
            self.dirty = true;
        }
    }
}

/// Validates Archipelago player name (non-empty, 1..=16 characters, matching `OptionsCreator.py:305-320`).
pub fn validate_player_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        Err("Name must not be empty.")
    } else if name.chars().count() > 16 {
        Err("Name cannot be longer than 16 characters.")
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationSeverity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationIssue {
    pub severity: ValidationSeverity,
    pub option: Option<String>,
    pub message: String,
}

/// Converts a single weight key string back into a typed `OptionValue` for the given schema.
pub fn parse_single_value_from_key(opt: &OptionSchema, key: &str) -> OptionValue {
    let raw = if key == "true" {
        Value::Bool(true)
    } else if key == "false" {
        Value::Bool(false)
    } else if let Ok(i) = key.parse::<i64>() {
        Value::Number(i.into())
    } else {
        Value::String(key.to_owned())
    };
    parse_option_entry(opt, &raw).value
}

/// Runs fast static validation checks against an `OptionsDocument` before submission or generation.
pub fn validate_options_document(
    doc: &OptionsDocument,
    game: &GameOptionsSchema,
) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();

    if let Err(msg) = validate_player_name(&doc.player_name) {
        issues.push(ValidationIssue {
            severity: ValidationSeverity::Error,
            option: Some("name".to_owned()),
            message: msg.to_owned(),
        });
    }

    if doc.game.is_empty() || doc.game != game.game {
        issues.push(ValidationIssue {
            severity: ValidationSeverity::Error,
            option: Some("game".to_owned()),
            message: format!(
                "Document game '{}' does not match selected game '{}'.",
                doc.game, game.game
            ),
        });
    }

    for opt in game.all_options() {
        let Some(entry) = doc.values.get(&opt.name) else {
            continue;
        };
        if entry.is_random {
            continue;
        }
        match &entry.value {
            OptionValue::Weighted(map) => {
                let total: u64 = map.values().sum();
                if total == 0 {
                    issues.push(ValidationIssue {
                        severity: ValidationSeverity::Error,
                        option: Some(opt.display_name.clone()),
                        message: format!(
                            "Weighted option '{}' has a total weight of 0; at least one entry must have weight > 0.",
                            opt.name
                        ),
                    });
                }
                for (k, &w) in map {
                    if w == 0 {
                        continue;
                    }
                    let lower = k.trim().to_ascii_lowercase();
                    if lower == "random" || lower.starts_with("random-") {
                        continue;
                    }
                    match &opt.kind {
                        OptionKind::Toggle { .. } => {
                            if !matches!(
                                lower.as_str(),
                                "true" | "false" | "on" | "off" | "yes" | "no" | "1" | "0"
                            ) {
                                issues.push(ValidationIssue {
                                    severity: ValidationSeverity::Error,
                                    option: Some(opt.display_name.clone()),
                                    message: format!(
                                        "Invalid toggle weight key '{k}' (expected 'true' or 'false')."
                                    ),
                                });
                            }
                        }
                        OptionKind::Choice { choices, .. } if !choices.is_empty() => {
                            let valid = choices.iter().any(|c| {
                                c.key.eq_ignore_ascii_case(k)
                                    || c.label.eq_ignore_ascii_case(k)
                                    || c.value.to_string() == *k
                            });
                            if !valid {
                                issues.push(ValidationIssue {
                                    severity: ValidationSeverity::Error,
                                    option: Some(opt.display_name.clone()),
                                    message: format!("Unknown choice weight key '{k}'."),
                                });
                            }
                        }
                        OptionKind::Range {
                            range_start,
                            range_end,
                            ..
                        } => {
                            if !matches!(lower.as_str(), "low" | "high") {
                                match k.trim().parse::<i64>() {
                                    Ok(v) if v >= *range_start && v <= *range_end => {}
                                    Ok(v) => issues.push(ValidationIssue {
                                        severity: ValidationSeverity::Error,
                                        option: Some(opt.display_name.clone()),
                                        message: format!(
                                            "Weight key {v} is outside allowed range {range_start}..={range_end}."
                                        ),
                                    }),
                                    Err(_) => issues.push(ValidationIssue {
                                        severity: ValidationSeverity::Error,
                                        option: Some(opt.display_name.clone()),
                                        message: format!(
                                            "Weight key '{k}' is not a valid integer in {range_start}..={range_end}."
                                        ),
                                    }),
                                }
                            }
                        }
                        OptionKind::NamedRange {
                            range_start,
                            range_end,
                            special_range_names,
                            ..
                        } => {
                            let is_special = special_range_names
                                .keys()
                                .any(|sk| sk.eq_ignore_ascii_case(k));
                            if !is_special && !matches!(lower.as_str(), "low" | "high") {
                                match k.trim().parse::<i64>() {
                                    Ok(v) if v >= *range_start && v <= *range_end => {}
                                    Ok(v) => issues.push(ValidationIssue {
                                        severity: ValidationSeverity::Error,
                                        option: Some(opt.display_name.clone()),
                                        message: format!(
                                            "Weight key {v} is outside allowed range {range_start}..={range_end}."
                                        ),
                                    }),
                                    Err(_) => issues.push(ValidationIssue {
                                        severity: ValidationSeverity::Error,
                                        option: Some(opt.display_name.clone()),
                                        message: format!(
                                            "Weight key '{k}' is not a known preset or integer in {range_start}..={range_end}."
                                        ),
                                    }),
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            OptionValue::Int(v) => {
                if let OptionKind::Range {
                    range_start,
                    range_end,
                    ..
                } = &opt.kind
                {
                    if *v < *range_start || *v > *range_end {
                        issues.push(ValidationIssue {
                            severity: ValidationSeverity::Error,
                            option: Some(opt.display_name.clone()),
                            message: format!(
                                "Value {v} is outside allowed range {range_start}..={range_end}."
                            ),
                        });
                    }
                }
            }
            OptionValue::NamedInt { value, .. } => {
                if let OptionKind::NamedRange {
                    range_start,
                    range_end,
                    special_range_names,
                    ..
                } = &opt.kind
                {
                    let in_special = special_range_names.values().any(|sv| sv == value);
                    if !in_special && (*value < *range_start || *value > *range_end) {
                        issues.push(ValidationIssue {
                            severity: ValidationSeverity::Error,
                            option: Some(opt.display_name.clone()),
                            message: format!(
                                "Value {value} is outside allowed range {range_start}..={range_end}."
                            ),
                        });
                    }
                }
            }
            OptionValue::String(s) => {
                if let OptionKind::Choice { choices, .. } = &opt.kind {
                    if !choices.is_empty() && !choices.iter().any(|c| c.key == *s) {
                        issues.push(ValidationIssue {
                            severity: ValidationSeverity::Error,
                            option: Some(opt.display_name.clone()),
                            message: format!("Value '{s}' is not one of the valid choices."),
                        });
                    }
                }
            }
            OptionValue::Set(items) | OptionValue::List(items) => {
                let valid_keys = game.resolve_valid_keys(opt);
                if !valid_keys.is_empty() {
                    for item in items {
                        if !valid_keys.iter().any(|vk| vk == item) {
                            issues.push(ValidationIssue {
                                severity: ValidationSeverity::Warning,
                                option: Some(opt.display_name.clone()),
                                message: format!("'{item}' is not in the known valid keys list."),
                            });
                        }
                    }
                }
            }
            OptionValue::Counter(map) => {
                let valid_keys = game.resolve_valid_keys(opt);
                let (min, max) = match &opt.kind {
                    OptionKind::OptionCounter { min, max, .. } => (*min, *max),
                    _ => (None, None),
                };
                for (k, &v) in map {
                    if !valid_keys.is_empty() && !valid_keys.iter().any(|vk| vk == k) {
                        issues.push(ValidationIssue {
                            severity: ValidationSeverity::Warning,
                            option: Some(opt.display_name.clone()),
                            message: format!("'{k}' is not in the known valid keys list."),
                        });
                    }
                    if let Some(lo) = min {
                        if v < lo {
                            issues.push(ValidationIssue {
                                severity: ValidationSeverity::Error,
                                option: Some(opt.display_name.clone()),
                                message: format!("Count {v} for '{k}' is below minimum {lo}."),
                            });
                        }
                    }
                    if let Some(hi) = max {
                        if v > hi {
                            issues.push(ValidationIssue {
                                severity: ValidationSeverity::Error,
                                option: Some(opt.display_name.clone()),
                                message: format!("Count {v} for '{k}' exceeds maximum {hi}."),
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    issues
}

/// Sanitizes a player name into a file-safe `.yaml` filename (matching `Utils.get_file_safe_name`).
pub fn safe_yaml_filename(player_name: &str) -> String {
    let cleaned: String = player_name
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .collect();
    let trimmed = cleaned.trim();
    let base = if trimmed.is_empty() { "Player" } else { trimmed };
    if base.to_ascii_lowercase().ends_with(".yaml") || base.to_ascii_lowercase().ends_with(".yml") {
        base.to_owned()
    } else {
        format!("{base}.yaml")
    }
}

/// Applies one of the game's `options_presets` onto `doc` (resetting options to defaults first
/// and then applying the preset's overrides, preserving player metadata and extra keys).
pub fn apply_preset(
    doc: &mut OptionsDocument,
    game: &GameOptionsSchema,
    preset_name: &str,
) -> Result<(), String> {
    let preset = game
        .presets
        .get(preset_name)
        .ok_or_else(|| format!("Preset '{preset_name}' not found for '{}'.", game.game))?;

    doc.reset_to_defaults(game);

    for (key, json_val) in preset {
        let yaml_val = json_to_yaml(json_val);
        if let Some(opt) = game.find_option(key) {
            let parsed = parse_option_entry(opt, &yaml_val);
            doc.values.insert(key.clone(), parsed);
        } else {
            doc.extra_game_keys.insert(key.clone(), yaml_val);
        }
    }
    doc.dirty = true;
    Ok(())
}

/// Parses a standard Archipelago player `.yaml` string against the cached options schema,
/// preserving `"random"` entries and all unknown/hand-written keys (`triggers`, `plando_items`, etc.).
pub fn parse_player_yaml(
    yaml_str: &str,
    schema_cache: &OptionsSchemaCache,
) -> Result<OptionsDocument, String> {
    let stripped = yaml_str.strip_prefix('\u{feff}').unwrap_or(yaml_str);
    let root_val: Value =
        serde_yaml::from_str(stripped).map_err(|e| format!("Invalid YAML syntax: {e}"))?;
    let Value::Mapping(root) = root_val else {
        return Err("Player YAML must be a top-level mapping.".to_owned());
    };

    let player_name = root
        .get(Value::String("name".into()))
        .and_then(yaml_scalar_to_string)
        .unwrap_or_default();

    let description = root
        .get(Value::String("description".into()))
        .and_then(yaml_scalar_to_string);

    let game_val = root
        .get(Value::String("game".into()))
        .ok_or_else(|| "Player YAML is missing required 'game' key.".to_owned())?;

    let game_name = match game_val {
        Value::String(s) => s.clone(),
        Value::Mapping(map) => pick_highest_weight_key(map).ok_or_else(|| {
            "Player YAML 'game' mapping has no positive-weight game entry.".to_owned()
        })?,
        _ => return Err("Player YAML 'game' key must be a string.".to_owned()),
    };

    let game_schema = schema_cache.find_game(&game_name).ok_or_else(|| {
        format!("Game '{game_name}' is not installed or not present in the options schema cache.")
    })?;

    let mut doc = OptionsDocument::from_schema(game_schema, &schema_cache.ap_version);
    doc.player_name = player_name;
    if let Some(desc) = description {
        doc.description = desc;
    }

    // Preserve any unknown top-level keys (requires, triggers, linked_options, etc.)
    for (k, v) in &root {
        let Some(key_str) = k.as_str() else {
            continue;
        };
        if key_str == "name" || key_str == "description" || key_str == "game" || key_str == game_name
        {
            continue;
        }
        doc.extra_top_level.insert(key_str.to_owned(), v.clone());
    }

    // Parse game-specific options mapping
    if let Some(Value::Mapping(game_map)) = root.get(Value::String(game_name.clone())) {
        for (k, v) in game_map {
            let Some(opt_name) = k.as_str() else {
                continue;
            };
            if let Some(opt_schema) = game_schema.find_option(opt_name) {
                let parsed = parse_option_entry(opt_schema, v);
                doc.values.insert(opt_name.to_owned(), parsed);
            } else {
                doc.extra_game_keys.insert(opt_name.to_owned(), v.clone());
            }
        }
    }

    doc.dirty = false;
    Ok(doc)
}

/// Serializes `doc` into a clean, valid Archipelago player YAML string.
pub fn serialize_player_yaml(
    doc: &OptionsDocument,
    game: &GameOptionsSchema,
    ap_version: &str,
) -> Result<String, String> {
    validate_player_name(&doc.player_name).map_err(str::to_owned)?;
    if doc.game.is_empty() || doc.game != game.game {
        return Err("You must select a valid game to play.".to_owned());
    }

    let ver = if ap_version.is_empty() || ap_version == "0.0.0" {
        "0.6.4"
    } else {
        ap_version
    };
    let description = if doc.description.trim().is_empty() {
        format!("YAML generated by Archipelago {ver}.")
    } else {
        doc.description.clone()
    };

    let mut game_map = Mapping::new();
    for opt in game.all_options() {
        let Some(entry) = doc.values.get(&opt.name) else {
            continue;
        };
        if !opt.visibility_simple_ui && !entry.explicitly_present {
            continue;
        }
        // Skip unmodified Unsupported defaults unless explicitly imported/present
        if matches!(opt.kind, OptionKind::Unsupported { .. }) && !entry.explicitly_present {
            continue;
        }
        let yaml_val = if entry.is_random {
            entry
                .random_raw
                .clone()
                .unwrap_or_else(|| Value::String("random".to_owned()))
        } else {
            option_value_to_yaml(&entry.value)
        };
        game_map.insert(Value::String(opt.name.clone()), yaml_val);
    }

    // Preserve extra / hand-written game-section keys (e.g. plando_items, custom keys)
    for (k, v) in &doc.extra_game_keys {
        let key = Value::String(k.clone());
        if !game_map.contains_key(&key) {
            game_map.insert(key, v.clone());
        }
    }

    let mut root = Mapping::new();
    root.insert(
        Value::String("name".into()),
        Value::String(doc.player_name.clone()),
    );
    root.insert(
        Value::String("description".into()),
        Value::String(description),
    );
    root.insert(
        Value::String("game".into()),
        Value::String(doc.game.clone()),
    );
    root.insert(Value::String(doc.game.clone()), Value::Mapping(game_map));

    // Preserve extra top-level keys (triggers, requires, etc.)
    for (k, v) in &doc.extra_top_level {
        let key = Value::String(k.clone());
        if !root.contains_key(&key) {
            root.insert(key, v.clone());
        }
    }

    serde_yaml::to_string(&Value::Mapping(root))
        .map_err(|e| format!("Failed to serialize YAML: {e}"))
}

/// Lists existing player `.yaml` / `.yml` files in `<user_path>/Players/` (excluding `Templates/`
/// and any subdirectories), sorted alphabetically.
pub fn list_player_yamls(user_path: &Path) -> Vec<PathBuf> {
    let players_dir = user_path.join("Players");
    let Ok(entries) = fs::read_dir(&players_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("yaml") || e.eq_ignore_ascii_case("yml"))
        })
        .collect();
    files.sort_by(|a, b| {
        a.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .cmp(
                &b.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase(),
            )
    });
    files
}

/// Loads `options_schema.json` lazily if present, valid JSON, and matching `CACHE_SCHEMA_VERSION`.
pub fn load_options_schema(path: &Path) -> Option<OptionsSchemaCache> {
    let text = fs::read_to_string(path).ok()?;
    let parsed: OptionsSchemaCache = serde_json::from_str(&text).ok()?;
    if parsed.schema_version != CACHE_SCHEMA_VERSION {
        return None;
    }
    Some(parsed)
}

/// Atomically writes `options_schema.json`.
pub fn save_options_schema(path: &Path, schema: &OptionsSchemaCache) -> Result<(), String> {
    let bytes = serde_json::to_vec(schema)
        .map_err(|e| format!("Failed to serialize options schema: {e}"))?;
    atomic_write_bytes(path, &bytes)
}

/// Saves a player YAML file atomically to `path`.
pub fn save_player_yaml_file(path: &Path, yaml_content: &str) -> Result<(), String> {
    atomic_write_bytes(path, yaml_content.as_bytes())
}

fn option_value_to_yaml(val: &OptionValue) -> Value {
    match val {
        OptionValue::Bool(b) => Value::Bool(*b),
        OptionValue::Int(i) => Value::Number((*i).into()),
        OptionValue::NamedInt { value, name } => {
            if let Some(n) = name {
                Value::String(n.clone())
            } else {
                Value::Number((*value).into())
            }
        }
        OptionValue::String(s) => Value::String(s.clone()),
        OptionValue::Set(items) => {
            let mut sorted = items.clone();
            sorted.sort();
            sorted.dedup();
            Value::Sequence(sorted.into_iter().map(Value::String).collect())
        }
        OptionValue::List(items) => {
            Value::Sequence(items.iter().cloned().map(Value::String).collect())
        }
        OptionValue::Counter(map) => {
            let mut m = Mapping::new();
            for (k, v) in map {
                m.insert(Value::String(k.clone()), Value::Number((*v).into()));
            }
            Value::Mapping(m)
        }
        OptionValue::Weighted(map) => {
            let mut m = Mapping::new();
            for (k, w) in map {
                let yaml_key = if k == "true" {
                    Value::Bool(true)
                } else if k == "false" {
                    Value::Bool(false)
                } else if let Ok(i) = k.parse::<i64>() {
                    Value::Number(i.into())
                } else {
                    Value::String(k.clone())
                };
                m.insert(yaml_key, Value::Number((*w).into()));
            }
            Value::Mapping(m)
        }
        OptionValue::RawYaml(v) => v.clone(),
    }
}

fn parse_option_entry(opt: &OptionSchema, raw: &Value) -> OptionEntryState {
    // Check if value is a weighted mapping for scalar/choice/range options (from templates or custom YAMLs)
    let effective = match (&opt.kind, raw) {
        (kind, Value::Mapping(map)) if kind.supports_weights() => {
            if let Some(single_key) = single_positive_weight_key(map) {
                Value::String(single_key)
            } else if let Some(weights) = parse_weight_map(map) {
                return OptionEntryState {
                    value: OptionValue::Weighted(weights),
                    is_random: false,
                    random_raw: None,
                    explicitly_present: true,
                };
            } else {
                // Non-numeric or nested mapping: preserve losslessly as RawYaml
                return OptionEntryState {
                    value: OptionValue::RawYaml(raw.clone()),
                    is_random: false,
                    random_raw: None,
                    explicitly_present: true,
                };
            }
        }
        _ => raw.clone(),
    };

    // Check random strings
    if opt.can_randomize {
        if let Value::String(ref s) = effective {
            let lower = s.trim().to_ascii_lowercase();
            if lower == "random" || lower.starts_with("random-") {
                return OptionEntryState {
                    value: opt.default_value(),
                    is_random: true,
                    random_raw: if lower == "random" {
                        None
                    } else {
                        Some(effective.clone())
                    },
                    explicitly_present: true,
                };
            }
        }
    }

    let value = match &opt.kind {
        OptionKind::NamedRange {
            range_start,
            range_end,
            special_range_names,
            default_int,
            default_name,
        } => parse_named_range(
            &effective,
            *range_start,
            *range_end,
            special_range_names,
            *default_int,
            default_name.as_deref(),
        ),
        OptionKind::Range {
            range_start,
            range_end,
            default,
        } => parse_range(&effective, *range_start, *range_end, *default),
        OptionKind::Toggle { default } => OptionValue::Bool(parse_toggle(&effective, *default)),
        OptionKind::Choice { choices, default } => {
            OptionValue::String(parse_choice(&effective, choices, default, false))
        }
        OptionKind::TextChoice { choices, default } => {
            OptionValue::String(parse_choice(&effective, choices, default, true))
        }
        OptionKind::FreeText { default } => {
            OptionValue::String(yaml_scalar_to_string(&effective).unwrap_or_else(|| default.clone()))
        }
        OptionKind::OptionSet { .. } => {
            let mut items = parse_string_list(&effective);
            items.sort();
            items.dedup();
            OptionValue::Set(items)
        }
        OptionKind::OptionList { .. } => OptionValue::List(parse_string_list(&effective)),
        OptionKind::OptionCounter { .. } => OptionValue::Counter(parse_counter(&effective)),
        OptionKind::Unsupported { .. } => OptionValue::RawYaml(effective),
    };

    OptionEntryState {
        value,
        is_random: false,
        random_raw: None,
        explicitly_present: true,
    }
}

fn parse_named_range(
    val: &Value,
    range_start: i64,
    range_end: i64,
    special: &BTreeMap<String, i64>,
    default_int: i64,
    default_name: Option<&str>,
) -> OptionValue {
    let find_name = |target: i64| -> Option<String> {
        special
            .iter()
            .find(|(_, v)| **v == target)
            .map(|(k, _)| k.clone())
    };
    match val {
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                return OptionValue::NamedInt {
                    value: i,
                    name: find_name(i),
                };
            }
        }
        Value::String(s) => {
            let lower = s.trim().to_ascii_lowercase();
            if let Some((k, &v)) = special.iter().find(|(k, _)| k.to_ascii_lowercase() == lower) {
                return OptionValue::NamedInt {
                    value: v,
                    name: Some(k.clone()),
                };
            }
            if lower == "high" {
                return OptionValue::NamedInt {
                    value: range_end,
                    name: find_name(range_end),
                };
            }
            if lower == "low" {
                return OptionValue::NamedInt {
                    value: range_start,
                    name: find_name(range_start),
                };
            }
            if let Ok(i) = lower.parse::<i64>() {
                return OptionValue::NamedInt {
                    value: i,
                    name: find_name(i),
                };
            }
        }
        Value::Bool(b) => {
            let i = if *b { default_int } else { 0 };
            return OptionValue::NamedInt {
                value: i,
                name: find_name(i),
            };
        }
        _ => {}
    }
    OptionValue::NamedInt {
        value: default_int,
        name: default_name.map(str::to_owned),
    }
}

fn parse_range(val: &Value, range_start: i64, range_end: i64, default: i64) -> OptionValue {
    let n = match val {
        Value::Number(num) => num.as_i64().unwrap_or(default),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "high" => range_end,
            "low" => range_start,
            "default" => default,
            "true" if range_start == 0 && default != 0 => default,
            "false" if range_start == 0 && default != 0 => 0,
            other => other.parse::<i64>().unwrap_or(default),
        },
        Value::Bool(b) => {
            if *b {
                default
            } else {
                0
            }
        }
        _ => default,
    };
    OptionValue::Int(n.clamp(range_start, range_end))
}

fn parse_toggle(val: &Value, default: bool) -> bool {
    match val {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().map_or(default, |i| i != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "on" | "1" | "true" | "yes" | "enabled" => true,
            "off" | "0" | "false" | "none" | "null" | "no" | "disabled" => false,
            _ => default,
        },
        _ => default,
    }
}

fn parse_choice(val: &Value, choices: &[ChoiceItem], default: &str, allow_custom: bool) -> String {
    match val {
        Value::String(s) => {
            let lower = s.trim().to_ascii_lowercase();
            if let Some(found) = choices
                .iter()
                .find(|c| c.key.to_ascii_lowercase() == lower || c.label.to_ascii_lowercase() == lower)
            {
                return found.key.clone();
            }
            if allow_custom {
                return s.clone();
            }
            default.to_owned()
        }
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if let Some(found) = choices.iter().find(|c| c.value == i) {
                    return found.key.clone();
                }
            }
            default.to_owned()
        }
        Value::Bool(b) => {
            let needle = if *b { "true" } else { "false" };
            let alt = if *b { "on" } else { "off" };
            if let Some(found) = choices.iter().find(|c| {
                let k = c.key.to_ascii_lowercase();
                k == needle || k == alt
            }) {
                return found.key.clone();
            }
            default.to_owned()
        }
        _ => default.to_owned(),
    }
}

fn parse_string_list(val: &Value) -> Vec<String> {
    match val {
        Value::Sequence(seq) => seq
            .iter()
            .filter_map(yaml_scalar_to_string)
            .collect(),
        Value::String(s) => s
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_counter(val: &Value) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    if let Value::Mapping(map) = val {
        for (k, v) in map {
            if let Some(key) = yaml_scalar_to_string(k) {
                let count = match v {
                    Value::Number(n) => n.as_i64().unwrap_or(1),
                    Value::String(s) => s.trim().parse::<i64>().unwrap_or(1),
                    _ => 1,
                };
                out.insert(key, count);
            }
        }
    }
    out
}

fn yaml_scalar_to_string(val: &Value) -> Option<String> {
    match val {
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn parse_weight_map(map: &Mapping) -> Option<BTreeMap<String, u64>> {
    if map.is_empty() {
        return None;
    }
    let mut out = BTreeMap::new();
    for (k, v) in map {
        let key = yaml_scalar_to_string(k)?;
        let weight = match v {
            Value::Number(n) => {
                if let Some(u) = n.as_u64() {
                    u
                } else if let Some(i) = n.as_i64() {
                    if i < 0 {
                        return None;
                    }
                    i as u64
                } else if let Some(f) = n.as_f64() {
                    if f < 0.0 || !f.is_finite() {
                        return None;
                    }
                    f.round() as u64
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        out.insert(key, weight);
    }
    Some(out)
}

fn single_positive_weight_key(map: &Mapping) -> Option<String> {
    let mut chosen: Option<String> = None;
    for (k, v) in map {
        let weight = match v {
            Value::Number(n) => n.as_f64().unwrap_or(0.0),
            _ => return None,
        };
        if weight > 0.0 {
            if chosen.is_some() {
                return None;
            }
            chosen = yaml_scalar_to_string(k);
        }
    }
    chosen
}

fn pick_highest_weight_key(map: &Mapping) -> Option<String> {
    let mut best: Option<(String, f64)> = None;
    for (k, v) in map {
        let weight = v.as_f64().unwrap_or(0.0);
        if weight > 0.0 {
            if let Some(name) = yaml_scalar_to_string(k) {
                if best.as_ref().is_none_or(|(_, bw)| weight > *bw) {
                    best = Some((name, weight));
                }
            }
        }
    }
    best.map(|(k, _)| k)
}

fn json_to_yaml(val: &serde_json::Value) -> Value {
    match val {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Number(i.into())
            } else if let Some(u) = n.as_u64() {
                Value::Number(u.into())
            } else if let Some(f) = n.as_f64() {
                Value::Number(f.into())
            } else {
                Value::Null
            }
        }
        serde_json::Value::String(s) => Value::String(s.clone()),
        serde_json::Value::Array(arr) => Value::Sequence(arr.iter().map(json_to_yaml).collect()),
        serde_json::Value::Object(obj) => {
            let mut m = Mapping::new();
            for (k, v) in obj {
                m.insert(Value::String(k.clone()), json_to_yaml(v));
            }
            Value::Mapping(m)
        }
    }
}

/// Deterministic rich schema fixture for headless UI tests & `--scene` visual snapshots.
pub fn demo_options_schema() -> OptionsSchemaCache {
    let alttp = GameOptionsSchema {
        game: "A Link to the Past".into(),
        world_version: Some("0.6.4".into()),
        options_page: OptionsPage::BuiltIn,
        items: vec![
            "Book of Mudora".into(),
            "Bow".into(),
            "Cane of Somaria".into(),
            "Fire Rod".into(),
            "Flippers".into(),
            "Hammer".into(),
            "Hookshot".into(),
            "Lamp".into(),
            "Moon Pearl".into(),
            "Pegasus Boots".into(),
            "Progressive Glove".into(),
            "Progressive Sword".into(),
        ],
        item_groups: vec!["Swords".into(), "Dungeon Items".into(), "Medallions".into()],
        locations: vec![
            "Link's House".into(),
            "Mushroom".into(),
            "Sahasrahla's Hut - Middle".into(),
            "Sanctuary".into(),
            "Skull Woods - Boss".into(),
            "Tower of Hera - Boss".into(),
        ],
        location_groups: vec!["Overworld".into(), "Dark World".into()],
        presets: BTreeMap::from([
            (
                "Beginner".into(),
                BTreeMap::from([
                    ("mode".into(), serde_json::json!("open")),
                    ("glitches_required".into(), serde_json::json!("no_glitches")),
                    ("crystals_needed_for_gt".into(), serde_json::json!(4)),
                    ("death_link".into(), serde_json::json!(false)),
                    ("progression_balancing".into(), serde_json::json!("normal")),
                ]),
            ),
            (
                "Hardcore".into(),
                BTreeMap::from([
                    ("mode".into(), serde_json::json!("inverted")),
                    ("glitches_required".into(), serde_json::json!("overworld_glitches")),
                    ("crystals_needed_for_gt".into(), serde_json::json!(7)),
                    ("death_link".into(), serde_json::json!(true)),
                    ("progression_balancing".into(), serde_json::json!("disabled")),
                ]),
            ),
        ]),
        groups: vec![
            OptionGroupSchema {
                name: "Game Options".into(),
                start_collapsed: false,
                options: vec![
                    OptionSchema {
                        name: "progression_balancing".into(),
                        display_name: "Progression Balancing".into(),
                        doc: "Move progression items earlier to reduce getting stuck early.".into(),
                        visibility_simple_ui: true,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: true,
                        default_is_random: false,
                        kind: OptionKind::NamedRange {
                            range_start: 0,
                            range_end: 99,
                            special_range_names: BTreeMap::from([
                                ("disabled".into(), 0),
                                ("normal".into(), 50),
                                ("extreme".into(), 99),
                            ]),
                            default_int: 50,
                            default_name: Some("normal".into()),
                        },
                    },
                    OptionSchema {
                        name: "mode".into(),
                        display_name: "World State".into(),
                        doc: "Choose between Standard, Open, or Inverted Hyrule start.".into(),
                        visibility_simple_ui: true,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: true,
                        default_is_random: false,
                        kind: OptionKind::Choice {
                            choices: vec![
                                ChoiceItem { key: "standard".into(), label: "Standard".into(), value: 0 },
                                ChoiceItem { key: "open".into(), label: "Open".into(), value: 1 },
                                ChoiceItem { key: "inverted".into(), label: "Inverted".into(), value: 2 },
                            ],
                            default: "open".into(),
                        },
                    },
                    OptionSchema {
                        name: "crystals_needed_for_gt".into(),
                        display_name: "Crystals Needed for GT".into(),
                        doc: "Number of crystals required to open Ganon's Tower.".into(),
                        visibility_simple_ui: true,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: true,
                        default_is_random: false,
                        kind: OptionKind::Range {
                            range_start: 0,
                            range_end: 7,
                            default: 7,
                        },
                    },
                    OptionSchema {
                        name: "death_link".into(),
                        display_name: "Death Link".into(),
                        doc: "When you die, everyone who enabled Death Link dies too.".into(),
                        visibility_simple_ui: true,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: true,
                        default_is_random: false,
                        kind: OptionKind::Toggle { default: false },
                    },
                    OptionSchema {
                        name: "boss_shuffle".into(),
                        display_name: "Boss Shuffle".into(),
                        doc: "Shuffle dungeon bosses or enter custom plando boss syntax.".into(),
                        visibility_simple_ui: true,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: true,
                        default_is_random: false,
                        kind: OptionKind::TextChoice {
                            choices: vec![
                                ChoiceItem { key: "none".into(), label: "None".into(), value: 0 },
                                ChoiceItem { key: "simple".into(), label: "Simple".into(), value: 1 },
                                ChoiceItem { key: "full".into(), label: "Full".into(), value: 2 },
                            ],
                            default: "none".into(),
                        },
                    },
                    OptionSchema {
                        name: "custom_seed_note".into(),
                        display_name: "Custom Seed Note".into(),
                        doc: "Optional note embedded in the generated player profile.".into(),
                        visibility_simple_ui: true,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: false,
                        default_is_random: false,
                        kind: OptionKind::FreeText {
                            default: String::new(),
                        },
                    },
                    OptionSchema {
                        name: "glitches_required".into(),
                        display_name: "Glitches Required".into(),
                        doc: "Logic level required to complete the seed.".into(),
                        visibility_simple_ui: false,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: true,
                        default_is_random: false,
                        kind: OptionKind::Choice {
                            choices: vec![
                                ChoiceItem { key: "no_glitches".into(), label: "No Glitches".into(), value: 0 },
                                ChoiceItem { key: "overworld_glitches".into(), label: "Overworld Glitches".into(), value: 1 },
                            ],
                            default: "no_glitches".into(),
                        },
                    },
                ],
            },
            OptionGroupSchema {
                name: "Item & Location Options".into(),
                start_collapsed: false,
                options: vec![
                    OptionSchema {
                        name: "local_items".into(),
                        display_name: "Local Items".into(),
                        doc: "Forces these items to stay in your own world.".into(),
                        visibility_simple_ui: true,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: false,
                        default_is_random: false,
                        kind: OptionKind::OptionSet {
                            default: vec!["Moon Pearl".into()],
                            valid_keys: vec![],
                            verify_item_name: true,
                            verify_location_name: false,
                            convert_name_groups: true,
                        },
                    },
                    OptionSchema {
                        name: "start_inventory".into(),
                        display_name: "Start Inventory".into(),
                        doc: "Start the game with the specified counts of these items.".into(),
                        visibility_simple_ui: true,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: false,
                        default_is_random: false,
                        kind: OptionKind::OptionCounter {
                            default: BTreeMap::from([("Pegasus Boots".into(), 1)]),
                            valid_keys: vec![],
                            verify_item_name: true,
                            verify_location_name: false,
                            convert_name_groups: false,
                            min: Some(0),
                            max: Some(99),
                        },
                    },
                    OptionSchema {
                        name: "exclude_locations".into(),
                        display_name: "Excluded Locations".into(),
                        doc: "Prevent these locations from containing progression items.".into(),
                        visibility_simple_ui: true,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: false,
                        default_is_random: false,
                        kind: OptionKind::OptionSet {
                            default: vec![],
                            valid_keys: vec![],
                            verify_item_name: false,
                            verify_location_name: true,
                            convert_name_groups: true,
                        },
                    },
                    OptionSchema {
                        name: "priority_order".into(),
                        display_name: "Priority Tags".into(),
                        doc: "Ordered list of tags (duplicates allowed).".into(),
                        visibility_simple_ui: true,
                        visibility_complex_ui: true,
                        visibility_template: true,
                        can_randomize: false,
                        default_is_random: false,
                        kind: OptionKind::OptionList {
                            default: vec!["Early".into()],
                            valid_keys: vec!["Early".into(), "Late".into(), "Dungeon".into()],
                            verify_item_name: false,
                            verify_location_name: false,
                            convert_name_groups: false,
                        },
                    },
                    OptionSchema {
                        name: "plando_items".into(),
                        display_name: "Plando Items".into(),
                        doc: "Generic items plando rules.".into(),
                        visibility_simple_ui: false,
                        visibility_complex_ui: false,
                        visibility_template: true,
                        can_randomize: false,
                        default_is_random: false,
                        kind: OptionKind::Unsupported {
                            type_name: "PlandoItems".into(),
                            default_yaml: "[]".into(),
                        },
                    },
                ],
            },
        ],
    };

    let kh2 = GameOptionsSchema {
        game: "Kingdom Hearts 2".into(),
        world_version: Some("1.4.2".into()),
        options_page: OptionsPage::BuiltIn,
        items: vec!["Proof of Connection".into(), "Promise Charm".into(), "High Jump".into()],
        item_groups: vec!["Proofs".into(), "Growth".into()],
        locations: vec!["Garden of Assemblage".into(), "Twilight Town Chest".into()],
        location_groups: vec!["Data Org".into()],
        presets: BTreeMap::new(),
        groups: vec![OptionGroupSchema {
            name: "Game Options".into(),
            start_collapsed: false,
            options: vec![
                OptionSchema {
                    name: "goal".into(),
                    display_name: "Goal".into(),
                    doc: "Victory condition for Kingdom Hearts II Final Mix.".into(),
                    visibility_simple_ui: true,
                    visibility_complex_ui: true,
                    visibility_template: true,
                    can_randomize: true,
                    default_is_random: false,
                    kind: OptionKind::Choice {
                        choices: vec![
                            ChoiceItem { key: "three_proofs".into(), label: "Three Proofs".into(), value: 0 },
                            ChoiceItem { key: "lucky_emblem_hunt".into(), label: "Lucky Emblem Hunt".into(), value: 1 },
                        ],
                        default: "three_proofs".into(),
                    },
                },
                OptionSchema {
                    name: "final_form_forced".into(),
                    display_name: "Force Final Form".into(),
                    doc: "Start with Final Form unlocked.".into(),
                    visibility_simple_ui: true,
                    visibility_complex_ui: true,
                    visibility_template: true,
                    can_randomize: true,
                    default_is_random: false,
                    kind: OptionKind::Toggle { default: true },
                },
            ],
        }],
    };

    let factorio = GameOptionsSchema {
        game: "Factorio".into(),
        world_version: Some("0.6.4".into()),
        options_page: OptionsPage::ExternalUrl(
            "https://archipelago.gg/games/Factorio/player-options".into(),
        ),
        items: vec![],
        item_groups: vec![],
        locations: vec![],
        location_groups: vec![],
        presets: BTreeMap::new(),
        groups: vec![],
    };

    OptionsSchemaCache {
        schema_version: CACHE_SCHEMA_VERSION,
        fingerprint: "demo-fp".into(),
        ap_version: "0.6.4".into(),
        games: vec![alttp, factorio, kh2],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_player_name_and_safe_filename() {
        assert_eq!(validate_player_name(""), Err("Name must not be empty."));
        assert_eq!(
            validate_player_name("ThisNameIsWayTooLong17"),
            Err("Name cannot be longer than 16 characters.")
        );
        assert!(validate_player_name("Player1").is_ok());
        assert!(validate_player_name("1234567890123456").is_ok());

        assert_eq!(safe_yaml_filename("Sora"), "Sora.yaml");
        assert_eq!(safe_yaml_filename("Bad:Name/Test?*"), "BadNameTest.yaml");
        assert_eq!(safe_yaml_filename("already.yaml"), "already.yaml");
        assert_eq!(safe_yaml_filename("   "), "Player.yaml");
    }

    #[test]
    fn resolves_valid_keys_from_shared_pools() {
        let schema = demo_options_schema();
        let alttp = schema.find_game("A Link to the Past").unwrap();

        let local_items = alttp.find_option("local_items").unwrap();
        let keys = alttp.resolve_valid_keys(local_items);
        assert!(keys.contains(&"Moon Pearl".to_owned()));
        assert!(keys.contains(&"Swords".to_owned())); // convert_name_groups = true
        assert!(!keys.contains(&"Sanctuary".to_owned())); // verify_location_name = false

        let start_inv = alttp.find_option("start_inventory").unwrap();
        let inv_keys = alttp.resolve_valid_keys(start_inv);
        assert!(inv_keys.contains(&"Pegasus Boots".to_owned()));
        assert!(!inv_keys.contains(&"Swords".to_owned())); // convert_name_groups = false

        let exclude_locs = alttp.find_option("exclude_locations").unwrap();
        let loc_keys = alttp.resolve_valid_keys(exclude_locs);
        assert!(loc_keys.contains(&"Sanctuary".to_owned()));
        assert!(loc_keys.contains(&"Dark World".to_owned()));
    }

    #[test]
    fn yaml_roundtrip_preserves_random_and_extra_keys() {
        let schema = demo_options_schema();
        let alttp = schema.find_game("A Link to the Past").unwrap();

        let input_yaml = r#"
name: LinkPlayer
description: Hand-tuned ALttP YAML
game: A Link to the Past
requires:
  version: 0.6.4
triggers:
  - option_category: A Link to the Past
    option_name: mode
    option_result: inverted
    options:
      A Link to the Past:
        death_link: true
A Link to the Past:
  progression_balancing: random
  mode: inverted
  crystals_needed_for_gt: random-low
  death_link: true
  boss_shuffle: custom-plando-boss
  custom_seed_note: Have fun!
  local_items:
    - Hookshot
    - Moon Pearl
  start_inventory:
    Lamp: 1
    Pegasus Boots: 2
  priority_order:
    - Early
    - Early
    - Dungeon
  plando_items:
    - items: [Hookshot]
      locations: [Sanctuary]
  hand_written_custom_key: 42
"#;

        let mut doc = parse_player_yaml(input_yaml, &schema).expect("YAML should parse");
        assert_eq!(doc.player_name, "LinkPlayer");
        assert_eq!(doc.description, "Hand-tuned ALttP YAML");
        assert_eq!(doc.game, "A Link to the Past");

        assert!(doc.values["progression_balancing"].is_random);
        assert!(doc.values["crystals_needed_for_gt"].is_random);
        assert_eq!(
            doc.values["mode"].value,
            OptionValue::String("inverted".into())
        );
        assert_eq!(doc.values["death_link"].value, OptionValue::Bool(true));
        assert_eq!(
            doc.values["boss_shuffle"].value,
            OptionValue::String("custom-plando-boss".into())
        );
        assert_eq!(
            doc.values["priority_order"].value,
            OptionValue::List(vec!["Early".into(), "Early".into(), "Dungeon".into()])
        );
        assert!(doc.extra_top_level.contains_key("triggers"));
        assert!(doc.extra_top_level.contains_key("requires"));
        assert!(doc.extra_game_keys.contains_key("hand_written_custom_key"));

        // Toggling random off and back on restores non-random value cleanly
        doc.set_value("mode", OptionValue::String("standard".into()));
        doc.set_random("mode", true);
        assert!(doc.values["mode"].is_random);
        assert_eq!(
            doc.values["mode"].value,
            OptionValue::String("standard".into())
        );
        doc.set_random("mode", false);
        assert!(!doc.values["mode"].is_random);
        assert_eq!(
            doc.values["mode"].value,
            OptionValue::String("standard".into())
        );

        let exported = serialize_player_yaml(&doc, alttp, "0.6.4").expect("YAML should serialize");
        let reparsed_raw: Value = serde_yaml::from_str(&exported).expect("exported YAML must be valid");
        assert_eq!(reparsed_raw["name"].as_str(), Some("LinkPlayer"));
        assert_eq!(reparsed_raw["game"].as_str(), Some("A Link to the Past"));
        assert_eq!(
            reparsed_raw["A Link to the Past"]["progression_balancing"].as_str(),
            Some("random")
        );
        assert_eq!(
            reparsed_raw["A Link to the Past"]["crystals_needed_for_gt"].as_str(),
            Some("random-low")
        );
        assert_eq!(
            reparsed_raw["A Link to the Past"]["mode"].as_str(),
            Some("standard")
        );
        assert_eq!(
            reparsed_raw["A Link to the Past"]["death_link"].as_bool(),
            Some(true)
        );
        assert_eq!(
            reparsed_raw["A Link to the Past"]["hand_written_custom_key"].as_i64(),
            Some(42)
        );
        assert!(reparsed_raw["triggers"].is_sequence());
        assert!(reparsed_raw["requires"].is_mapping());
        assert!(reparsed_raw["A Link to the Past"]["plando_items"].is_sequence());
    }

    #[test]
    fn preset_application_updates_options_cleanly() {
        let schema = demo_options_schema();
        let alttp = schema.find_game("A Link to the Past").unwrap();
        let mut doc = OptionsDocument::from_schema(alttp, "0.6.4");
        doc.player_name = "Hero".into();

        apply_preset(&mut doc, alttp, "Hardcore").expect("preset should apply");
        assert_eq!(doc.player_name, "Hero");
        assert_eq!(
            doc.values["mode"].value,
            OptionValue::String("inverted".into())
        );
        assert_eq!(doc.values["death_link"].value, OptionValue::Bool(true));
        assert_eq!(
            doc.values["progression_balancing"].value,
            OptionValue::NamedInt {
                value: 0,
                name: Some("disabled".into())
            }
        );
        assert_eq!(
            doc.values["glitches_required"].value,
            OptionValue::String("overworld_glitches".into())
        );
    }

    #[test]
    fn lists_player_yamls_excluding_templates_subdir() {
        let tmp = tempfile::tempdir().unwrap();
        let players = tmp.path().join("Players");
        let templates = players.join("Templates");
        fs::create_dir_all(&templates).unwrap();
        fs::write(players.join("Zelda.yaml"), "name: Zelda\n").unwrap();
        fs::write(players.join("alpha.yml"), "name: Alpha\n").unwrap();
        fs::write(players.join("readme.txt"), "ignore\n").unwrap();
        fs::write(templates.join("A Link to the Past.yaml"), "template\n").unwrap();

        let listed = list_player_yamls(tmp.path());
        let names: Vec<String> = listed
            .iter()
            .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_owned))
            .collect();
        assert_eq!(names, vec!["alpha.yml".to_owned(), "Zelda.yaml".to_owned()]);
    }

    #[test]
    fn weighted_options_parse_and_roundtrip_cleanly() {
        let schema = demo_options_schema();
        let alttp = schema.find_game("A Link to the Past").unwrap();
        let yaml = r#"
name: WeightedHero
game: A Link to the Past
A Link to the Past:
  mode:
    open: 60
    standard: 40
  death_link:
    true: 25
    false: 75
  crystals_needed_for_gt:
    5: 50
    7: 50
"#;
        let doc = parse_player_yaml(yaml, &schema).expect("weighted YAML should parse");
        match &doc.values["mode"].value {
            OptionValue::Weighted(map) => {
                assert_eq!(map.get("open"), Some(&60));
                assert_eq!(map.get("standard"), Some(&40));
            }
            other => panic!("expected Weighted mode, got {other:?}"),
        }
        match &doc.values["death_link"].value {
            OptionValue::Weighted(map) => {
                assert_eq!(map.get("true"), Some(&25));
                assert_eq!(map.get("false"), Some(&75));
            }
            other => panic!("expected Weighted death_link, got {other:?}"),
        }
        match &doc.values["crystals_needed_for_gt"].value {
            OptionValue::Weighted(map) => {
                assert_eq!(map.get("5"), Some(&50));
                assert_eq!(map.get("7"), Some(&50));
            }
            other => panic!("expected Weighted crystals_needed_for_gt, got {other:?}"),
        }

        let exported = serialize_player_yaml(&doc, alttp, "0.6.4").expect("should serialize");
        let reparsed = parse_player_yaml(&exported, &schema).expect("should reparse");
        assert_eq!(reparsed.values["mode"].value, doc.values["mode"].value);
        assert_eq!(
            reparsed.values["death_link"].value,
            doc.values["death_link"].value
        );
        assert_eq!(
            reparsed.values["crystals_needed_for_gt"].value,
            doc.values["crystals_needed_for_gt"].value
        );
    }

    #[test]
    fn static_validation_catches_errors_and_warnings() {
        let schema = demo_options_schema();
        let alttp = schema.find_game("A Link to the Past").unwrap();
        let mut doc = OptionsDocument::from_schema(alttp, "0.6.4");
        doc.player_name = "Hero".into();
        assert!(validate_options_document(&doc, alttp).is_empty());

        // Empty name + zero-weight map + out-of-range weight + unknown local_items warning
        doc.player_name.clear();
        doc.set_value(
            "mode",
            OptionValue::Weighted(BTreeMap::from([("open".into(), 0), ("standard".into(), 0)])),
        );
        doc.set_value(
            "crystals_needed_for_gt",
            OptionValue::Weighted(BTreeMap::from([("99".into(), 50)])),
        );
        doc.set_value(
            "local_items",
            OptionValue::Set(vec!["NonExistentItem".into()]),
        );

        let issues = validate_options_document(&doc, alttp);
        assert!(issues.iter().any(|i| {
            i.severity == ValidationSeverity::Error && i.option.as_deref() == Some("name")
        }));
        assert!(issues.iter().any(|i| {
            i.severity == ValidationSeverity::Error && i.message.contains("total weight of 0")
        }));
        assert!(issues.iter().any(|i| {
            i.severity == ValidationSeverity::Error && i.message.contains("outside allowed range")
        }));
        assert!(issues.iter().any(|i| {
            i.severity == ValidationSeverity::Warning && i.message.contains("NonExistentItem")
        }));
    }
}
