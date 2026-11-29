pub mod cards;
pub mod generate_host;
pub mod modals;
pub mod options_editor;
pub mod state;
pub mod theme;
pub mod view;

use crate::ap::uri::resolve_uri;
use crate::ui::state::{AppView, LauncherState, ModalKind, ToastKind};

/// Named headless scenes for `--snap` visual verification.
pub const SCENES: &[(&str, fn(&mut LauncherState))] = &[
    ("demo", |s| {
        *s = LauncherState::demo_fixture();
    }),
    ("search", |s| {
        *s = LauncherState::demo_fixture();
        s.search.text = "client".into();
        s.search.focus = 6;
        s.search.anchor = 6;
        s.search.focused = true;
    }),
    ("favorites", |s| {
        *s = LauncherState::demo_fixture();
        s.active_filter = crate::ap::persistence::FilterCategory::Favorites;
    }),
    ("failed-worlds", |s| {
        *s = LauncherState::demo_fixture();
        s.open_modal = Some(ModalKind::FailedWorldLoads);
    }),
    ("uri-chooser", |s| {
        *s = LauncherState::demo_fixture();
        let res = resolve_uri(
            "archipelago://Sora@archipelago.gg:38281?game=Kingdom%20Hearts%202",
            &s.components,
        )
        .expect("demo uri should resolve");
        s.open_modal = Some(ModalKind::UriChooser(res));
    }),
    ("installs", |s| {
        *s = LauncherState::demo_fixture();
        s.open_modal = Some(ModalKind::InstallManager);
    }),
    ("updated-toast", |s| {
        *s = LauncherState::demo_fixture();
        s.context_menu = Some(crate::ui::state::ContextMenuState {
            component_name: "Text Client".into(),
            point: None,
        });
        s.toasts.push(crate::ui::state::ToastItem {
            id: 1,
            kind: ToastKind::Success,
            title: "Updated for Archipelago 0.6.4".into(),
            detail: Some("Refreshed from 0.6.3".into()),
            due: 10.0,
        });
    }),
    ("options-editor", |s| {
        *s = LauncherState::demo_fixture();
        s.active_view = AppView::OptionsEditor;
        s.select_options_game_inner("A Link to the Past");
        if let Some(ref mut doc) = s.options_editor.document {
            doc.player_name = "Link".into();
            doc.set_random("progression_balancing", true);
            doc.dirty = false;
        }
        s.options_editor.player_name_edit = rune::TextEdit::new("Link");
    }),
    ("options-collection-modal", |s| {
        *s = LauncherState::demo_fixture();
        s.active_view = AppView::OptionsEditor;
        s.select_options_game_inner("A Link to the Past");
        if let Some(ref mut doc) = s.options_editor.document {
            doc.player_name = "Link".into();
            doc.dirty = false;
        }
        s.options_editor.player_name_edit = rune::TextEdit::new("Link");
        s.open_collection_editor("start_inventory");
        if let Some(ref mut ce) = s.collection_editor {
            ce.input = rune::TextEdit::new("o");
        }
    }),
    ("options-editor-light", |s| {
        *s = LauncherState::demo_fixture();
        s.active_view = AppView::OptionsEditor;
        s.select_options_game_inner("A Link to the Past");
        if let Some(ref mut doc) = s.options_editor.document {
            doc.player_name = "Zelda".into();
            doc.set_value("death_link", crate::ap::options::OptionValue::Bool(true));
            doc.dirty = true;
        }
        s.options_editor.player_name_edit = rune::TextEdit::new("Zelda");
        s.options_editor.show_advanced = true;
    }),
    ("weights-editor", |s| {
        *s = LauncherState::demo_fixture();
        s.active_view = AppView::OptionsEditor;
        s.select_options_game_inner("A Link to the Past");
        if let Some(ref mut doc) = s.options_editor.document {
            doc.player_name = "Link".into();
            doc.set_value(
                "mode",
                crate::ap::options::OptionValue::Weighted(std::collections::BTreeMap::from([
                    ("open".into(), 60),
                    ("standard".into(), 40),
                ])),
            );
        }
        s.options_editor.player_name_edit = rune::TextEdit::new("Link");
        s.open_weights_editor("mode");
    }),
    ("generate-host", |s| {
        *s = LauncherState::demo_fixture();
        s.active_view = AppView::GenerateHost;
        s.generate_host.player_yamls = vec![
            std::path::PathBuf::from("Players/Link.yaml"),
            std::path::PathBuf::from("Players/Sora.yaml"),
        ];
        s.generate_host
            .selected_yamls
            .insert(std::path::PathBuf::from("Players/Link.yaml"));
        s.generate_host
            .selected_yamls
            .insert(std::path::PathBuf::from("Players/Sora.yaml"));
        s.generate_host.log_lines = vec![
            "Archipelago (0.6.4) logging initialized".into(),
            "Generating multiworld for 2 players...".into(),
            "Creating final archive at output/AP_847291.zip".into(),
        ];
        s.generate_host.last_success = Some(true);
        s.generate_host.last_output_zip = Some(std::path::PathBuf::from("output/AP_847291.zip"));
    }),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    use super::*;
    use crate::ap::persistence::FilterCategory;
    use crate::ap::{ApInstall, CACHE_SCHEMA_VERSION, CachedIndex, ComponentEntry, ComponentType, InstallMode};
    use crate::ui::state::BgEvent;

    fn make_runtime(state: LauncherState) -> Runtime<LauncherState> {
        let mut rt = Runtime::new(
            state,
            view::view,
            (960.0, 640.0),
            Env { system_dark: true, scale: 2.0 },
        );
        rt.on_key = Some(|s, ev, tx| s.handle_window_key(ev, tx));
        rt.poll = Some(|s, now, tx| s.poll(now, tx));
        rt.frame(0.0);
        rt
    }

    fn click(rt: &mut Runtime<LauncherState>, key: &str) {
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("expected element with key '{key}'"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn renders_cached_components_immediately_on_frame_0() {
        let rt = make_runtime(LauncherState::demo_fixture());
        assert!(rt.find("cold-loading").is_none(), "must not show loading screen on cache hit");
        assert!(rt.find("card-text-client").is_some());
        assert!(rt.find("card-host").is_some());
        assert!(rt.find("filter-all").is_some());
    }

    #[test]
    fn sidebar_category_filters_switch_cards_and_clear_search() {
        let mut rt = make_runtime(LauncherState::demo_fixture());
        rt.state.search.text = "text".into();
        rt.frame(1.0 / 60.0);

        click(&mut rt, "filter-adjuster");
        assert_eq!(rt.state.active_filter, FilterCategory::Adjuster);
        assert!(rt.state.search.text.is_empty(), "selecting category clears search");
        assert!(rt.find("card-lttp-adjuster").is_some());
        assert!(rt.find("card-text-client").is_none());

        click(&mut rt, "filter-tool");
        assert_eq!(rt.state.active_filter, FilterCategory::Tool);
        assert!(rt.find("card-options-creator").is_some());
        assert!(rt.find("card-lttp-adjuster").is_none());
    }

    #[test]
    fn type_anywhere_search_focuses_filters_live_and_escape_clears() {
        let mut rt = make_runtime(LauncherState::demo_fixture());
        assert!(!rt.state.search.focused);

        // Typing 'k' while search is unfocused focuses and filters
        rt.key(KeyEvent { key: Key::Text("k".into()), mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.search.focused);
        assert_eq!(rt.state.search.text, "k");

        rt.key(KeyEvent { key: Key::Text("h".into()), mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent { key: Key::Text("2".into()), mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.search.text, "kh2");
        assert!(rt.find("card-kh2-client").is_some());
        assert!(rt.find("card-host").is_none());

        // Escape clears search and restores all cards
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.search.text.is_empty());
        assert!(rt.find("card-host").is_some());
    }

    #[test]
    fn toggling_favorite_updates_favorites_category() {
        let mut rt = make_runtime(LauncherState::demo_fixture());
        assert!(!rt.state.is_favorite("Generate"));

        click(&mut rt, "fav-generate");
        assert!(rt.state.is_favorite("Generate"));

        click(&mut rt, "filter-favorites");
        assert!(rt.find("card-generate").is_some());

        // Un-favorite removes it from Favorites view
        click(&mut rt, "fav-generate");
        assert!(!rt.state.is_favorite("Generate"));
        assert!(rt.find("card-generate").is_none());
    }

    #[test]
    fn failed_world_loads_modal_copies_traceback_and_shows_toast() {
        let clip = rune::clipboard::memory();
        let mut rt = make_runtime(LauncherState::demo_fixture());
        rt.use_clipboard(&clip);

        click(&mut rt, "failed-worlds-btn");
        assert_eq!(rt.state.open_modal, Some(ModalKind::FailedWorldLoads));
        assert!(rt.find("failed-world-custom-zelda-beta").is_some());

        click(&mut rt, "failed-world-custom-zelda-beta");
        assert!(
            rt.state.toasts.iter().any(|t| t.title == "Copied to clipboard."),
            "clicking failed world must trigger copied toast"
        );
        assert!(
            clip.text()
                .as_deref()
                .is_some_and(|t| t.contains("ModuleNotFoundError: No module named 'z3r_helper'")),
            "clipboard should contain full traceback, got: {:?}",
            clip.text().as_deref()
        );
    }

    #[test]
    fn uri_chooser_modal_lists_text_client_and_game_client_and_launches() {
        let mut st = LauncherState::demo_fixture();
        let res = resolve_uri(
            "archipelago://Sora@archipelago.gg:38281?game=Kingdom%20Hearts%202",
            &st.components,
        )
        .unwrap();
        st.open_modal = Some(ModalKind::UriChooser(res));
        let mut rt = make_runtime(st);

        assert!(rt.find("uri-choice-text-client").is_some());
        assert!(rt.find("uri-choice-kh2-client").is_some());

        click(&mut rt, "uri-choice-kh2-client");
        assert!(rt.state.open_modal.is_none());
        assert_eq!(rt.state.test_launched.len(), 1);
        assert_eq!(rt.state.test_launched[0].0, "KH2 Client");
        assert_eq!(
            rt.state.test_launched[0].1,
            vec!["archipelago://Sora@archipelago.gg:38281?game=Kingdom%20Hearts%202".to_owned()]
        );
    }

    #[test]
    fn drag_and_drop_highlights_overlay_and_routes_patch_file() {
        let mut rt = make_runtime(LauncherState::demo_fixture());
        let center = (480.0, 320.0);

        rt.drag_files(vec![PathBuf::from("/tmp/game.apz5")], Some(center));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.drop_hover);
        assert!(rt.find("drop-overlay").is_some());

        rt.drop_files(vec![PathBuf::from("/tmp/game.apz5")], Some(center));
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.drop_hover);
        assert_eq!(rt.state.test_launched.len(), 1);
        assert_eq!(rt.state.test_launched[0].0, "OoT Client");
        assert_eq!(rt.state.test_launched[0].1, vec!["/tmp/game.apz5".to_owned()]);
    }

    #[test]
    fn background_update_swaps_version_and_components_and_shows_toast() {
        let mut rt = make_runtime(LauncherState::demo_fixture());
        let new_index = CachedIndex {
            schema_version: CACHE_SCHEMA_VERSION,
            fingerprint: "new-fp".into(),
            ap_install: ApInstall {
                root: PathBuf::from("/Applications/Archipelago-0.6.5"),
                mode: InstallMode::Frozen,
                version: "0.6.5".into(),
                user_path: PathBuf::from("/Users/player/Library/Application Support/Archipelago"),
                python_exe: None,
            },
            indexed_at_unix: 1_733_000_000,
            components: vec![ComponentEntry {
                display_name: "New Game Client".into(),
                description: "Brand new game added in 0.6.5".into(),
                component_type: ComponentType::Client,
                script_name: None,
                frozen_name: None,
                cli: false,
                icon_key: "icon".into(),
                icon_path: None,
                game_name: Some("New Game".into()),
                supports_uri: true,
                suffixes: vec![],
                has_custom_file_identifier: false,
                has_func: true,
            }],
            failed_world_loads: BTreeMap::new(),
        };

        rt.update(|s, tx| {
            s.apply_bg_event(
                BgEvent::SyncFinished {
                    index: new_index,
                    detected: Vec::new(),
                    switched_from: Some(("0.6.4".into(), PathBuf::from("/Applications/Archipelago"))),
                    version_changed_from: Some("0.6.4".into()),
                    extracted_archive: None,
                },
                tx,
            );
        });
        rt.frame(1.0 / 60.0);

        assert_eq!(rt.state.version_string(), "0.6.5");
        assert!(rt.find("card-new-game-client").is_some());
        assert!(
            rt.state
                .toasts
                .iter()
                .any(|t| t.title == "Switched to Archipelago 0.6.5"),
            "update should display switched toast"
        );
    }

    #[test]
    fn context_menu_copies_component_name_and_triggers_toast() {
        let clip = rune::clipboard::memory();
        let mut rt = make_runtime(LauncherState::demo_fixture());
        rt.use_clipboard(&clip);

        click(&mut rt, "menu-btn-text-client");
        assert!(rt.state.context_menu.is_some());
        assert!(rt.find("ctx-shortcut").is_some());
        assert!(rt.find("ctx-copy-name").is_some());

        click(&mut rt, "ctx-copy-name");
        assert!(rt.state.context_menu.is_none());
        assert_eq!(clip.text().as_deref().map(String::as_str), Some("Text Client"));
        assert!(rt.state.toasts.iter().any(|t| t.title == "Copied to clipboard."));
    }

    #[test]
    fn options_editor_opens_from_sidebar_and_options_creator_card_and_context_menu_launches_legacy() {
        let mut rt = make_runtime(LauncherState::demo_fixture());
        assert_eq!(rt.state.active_view, AppView::Launcher);

        // 1. Open via clicking "Options Creator" component card Open button
        click(&mut rt, "open-options-creator");
        assert_eq!(rt.state.active_view, AppView::OptionsEditor);
        assert!(rt.find("options-editor-shell").is_some());
        assert_eq!(
            rt.state.options_editor.selected_game.as_deref(),
            Some("A Link to the Past")
        );

        // 2. Return to Launcher via sidebar filter, then open via sidebar Options Editor nav
        click(&mut rt, "filter-tool");
        assert_eq!(rt.state.active_view, AppView::Launcher);
        click(&mut rt, "nav-options-editor");
        assert_eq!(rt.state.active_view, AppView::OptionsEditor);

        // 3. Context menu on Options Creator card offers "Launch Legacy Options Creator"
        click(&mut rt, "filter-tool");
        click(&mut rt, "menu-btn-options-creator");
        assert!(rt.find("ctx-launch-legacy-options").is_some());
        click(&mut rt, "ctx-launch-legacy-options");
        assert_eq!(rt.state.test_launched.len(), 1);
        assert_eq!(rt.state.test_launched[0].0, "Options Creator");
    }

    #[test]
    fn options_editor_controls_presets_filtering_collection_modal_and_copy_yaml() {
        use crate::ap::options::OptionValue;

        let clip = rune::clipboard::memory();
        let mut rt = make_runtime(LauncherState::demo_fixture());
        rt.use_clipboard(&clip);

        // Enter Options Editor
        click(&mut rt, "nav-options-editor");
        assert_eq!(
            rt.state.options_editor.selected_game.as_deref(),
            Some("A Link to the Past")
        );

        // Switch game to Kingdom Hearts 2 and back to A Link to the Past
        click(&mut rt, "opt-game-kingdom-hearts-2");
        assert_eq!(
            rt.state.options_editor.selected_game.as_deref(),
            Some("Kingdom Hearts 2")
        );
        click(&mut rt, "opt-game-a-link-to-the-past");
        assert_eq!(
            rt.state.options_editor.selected_game.as_deref(),
            Some("A Link to the Past")
        );

        // Set player name
        rt.update(|s, _| {
            s.options_editor.player_name_edit = rune::TextEdit::new("HeroLink");
            if let Some(ref mut doc) = s.options_editor.document {
                doc.player_name = "HeroLink".into();
            }
        });
        rt.frame(1.0 / 60.0);

        // Apply Hardcore preset via Select overlay
        click(&mut rt, "opt-preset-trigger");
        click(&mut rt, "option1"); // "Hardcore" (presets sorted: Beginner, Hardcore)
        assert_eq!(
            rt.state.options_editor.selected_preset.as_deref(),
            Some("Hardcore")
        );
        assert_eq!(
            rt.state.options_editor.document.as_ref().unwrap().values["death_link"].value,
            OptionValue::Bool(true)
        );

        // Toggle Death Link switch off
        click(&mut rt, "opt-ctrl-death_link");
        assert_eq!(
            rt.state.options_editor.document.as_ref().unwrap().values["death_link"].value,
            OptionValue::Bool(false)
        );

        // Change Choice (World State) via Select dropdown back to Standard
        click(&mut rt, "opt-choice-mode-trigger");
        click(&mut rt, "option0"); // Standard
        assert_eq!(
            rt.state.options_editor.document.as_ref().unwrap().values["mode"].value,
            OptionValue::String("standard".into())
        );

        // Toggle Random on Progression Balancing
        click(&mut rt, "opt-rand-progression_balancing");
        assert!(
            rt.state.options_editor.document.as_ref().unwrap().values["progression_balancing"]
                .is_random
        );

        // Filter options to jump straight to Start Inventory
        rt.update(|s, tx| {
            s.options_editor.option_search = rune::TextEdit::new("Start Inventory");
            tx.instant();
            tx.scroll_to_y("options-scroll", 0.0);
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("opt-row-start_inventory").is_some());
        assert!(rt.find("opt-row-death_link").is_none());

        // Open Collection Editor modal for OptionCounter (start_inventory)
        click(&mut rt, "opt-edit-start_inventory");
        assert_eq!(rt.state.open_modal, Some(ModalKind::OptionCollectionEditor));
        assert!(rt.find("col-search-input").is_some());

        // Add an invalid key -> shows validation error
        rt.update(|s, tx| {
            s.collection_editor.as_mut().unwrap().input = rune::TextEdit::new("NotAnItem");
            tx.instant();
        });
        rt.frame(1.0 / 60.0);
        click(&mut rt, "col-add-btn");
        assert!(rt.find("col-validation-error").is_some());

        // Add via autocomplete suggestion click ("Hookshot")
        rt.update(|s, tx| {
            s.collection_editor.as_mut().unwrap().input = rune::TextEdit::new("Hook");
            tx.instant();
        });
        rt.frame(1.0 / 60.0);
        click(&mut rt, "col-suggest-0");
        assert!(
            rt.state
                .collection_editor
                .as_ref()
                .unwrap()
                .counter_items
                .contains_key("Hookshot")
        );

        // Increment Hookshot counter from 1 -> 2
        click(&mut rt, "col-inc-hookshot");
        assert_eq!(
            rt.state
                .collection_editor
                .as_ref()
                .unwrap()
                .counter_items
                .get("Hookshot"),
            Some(&2)
        );

        // Apply modal changes
        click(&mut rt, "col-apply-btn");
        assert!(rt.state.open_modal.is_none());

        // Also filter and edit OptionSet (local_items) via Collection Editor modal
        rt.update(|s, tx| {
            s.options_editor.option_search = rune::TextEdit::new("Local Items");
            tx.instant();
            tx.scroll_to_y("options-scroll", 0.0);
        });
        rt.frame(1.0 / 60.0);
        click(&mut rt, "opt-edit-local_items");
        rt.update(|s, tx| {
            s.collection_editor.as_mut().unwrap().input = rune::TextEdit::new("Swords");
            tx.instant();
        });
        rt.frame(1.0 / 60.0);
        click(&mut rt, "col-suggest-0");
        // Duplicate add into OptionSet should fail with validation error
        rt.update(|s, tx| {
            s.collection_editor.as_mut().unwrap().input = rune::TextEdit::new("Swords");
            tx.instant();
        });
        rt.frame(1.0 / 60.0);
        click(&mut rt, "col-add-btn");
        assert!(rt.find("col-validation-error").is_some());
        click(&mut rt, "col-apply-btn");
        assert!(rt.state.open_modal.is_none());

        // Copy YAML and verify valid Archipelago output!
        click(&mut rt, "opt-copy-btn");
        let copied = clip.text().expect("YAML must be copied to clipboard");
        let parsed: serde_yaml::Value =
            serde_yaml::from_str(&copied).expect("copied YAML must parse cleanly");
        assert_eq!(parsed["name"].as_str(), Some("HeroLink"));
        assert_eq!(parsed["game"].as_str(), Some("A Link to the Past"));
        assert_eq!(
            parsed["A Link to the Past"]["progression_balancing"].as_str(),
            Some("random")
        );
        assert_eq!(
            parsed["A Link to the Past"]["mode"].as_str(),
            Some("standard")
        );
        assert_eq!(
            parsed["A Link to the Past"]["death_link"].as_bool(),
            Some(false)
        );
        assert_eq!(
            parsed["A Link to the Past"]["start_inventory"]["Hookshot"].as_i64(),
            Some(2)
        );
        let local_seq = parsed["A Link to the Past"]["local_items"]
            .as_sequence()
            .expect("local_items must be sequence");
        assert!(local_seq.iter().any(|v| v.as_str() == Some("Swords")));
        assert!(local_seq.iter().any(|v| v.as_str() == Some("Moon Pearl")));
    }

    #[test]
    fn dropping_yaml_file_opens_options_editor_and_loads_document() {
        let tmp = tempfile::tempdir().unwrap();
        let yaml_path = tmp.path().join("Sora.yaml");
        std::fs::write(
            &yaml_path,
            r#"name: Sora
description: KH2 run
game: Kingdom Hearts 2
Kingdom Hearts 2:
  goal: lucky_emblem_hunt
  final_form_forced: false
"#,
        )
        .unwrap();

        let mut rt = make_runtime(LauncherState::demo_fixture());
        assert_eq!(rt.state.active_view, AppView::Launcher);

        rt.drop_files(vec![yaml_path.clone()], Some((480.0, 320.0)));
        rt.frame(1.0 / 60.0);

        assert_eq!(rt.state.active_view, AppView::OptionsEditor);
        assert_eq!(
            rt.state.options_editor.selected_game.as_deref(),
            Some("Kingdom Hearts 2")
        );
        let doc = rt.state.options_editor.document.as_ref().unwrap();
        assert_eq!(doc.player_name, "Sora");
        assert_eq!(doc.loaded_file_path.as_deref(), Some(yaml_path.as_path()));
        assert_eq!(
            doc.values["goal"].value,
            crate::ap::options::OptionValue::String("lucky_emblem_hunt".into())
        );
        assert_eq!(
            doc.values["final_form_forced"].value,
            crate::ap::options::OptionValue::Bool(false)
        );
    }

    #[test]
    fn weights_editor_modal_edits_weights_and_exports_weighted_yaml() {
        let clip = rune::clipboard::memory();
        let mut rt = make_runtime(LauncherState::demo_fixture());
        rt.use_clipboard(&clip);
        click(&mut rt, "nav-options-editor");
        assert_eq!(rt.state.active_view, AppView::OptionsEditor);

        // Set player name
        rt.state.options_editor.player_name_edit = rune::TextEdit::new("WeightedP1");
        if let Some(ref mut doc) = rt.state.options_editor.document {
            doc.player_name = "WeightedP1".into();
        }
        rt.frame(1.0 / 60.0);

        // Open weights editor for 'mode'
        click(&mut rt, "opt-weights-mode");
        assert_eq!(rt.state.open_modal, Some(ModalKind::OptionWeightsEditor));
        assert!(rt.find("weights-apply-btn").is_some());

        // Set two positive weights and apply
        rt.state.weights_set("open", 60);
        rt.state.weights_set("standard", 40);
        rt.frame(1.0 / 60.0);
        click(&mut rt, "weights-apply-btn");
        assert!(rt.state.open_modal.is_none());

        // Copy YAML and confirm weighted mapping is exported
        click(&mut rt, "opt-copy-btn");
        let copied = clip.text().expect("YAML should be copied");
        let parsed: serde_yaml::Value = serde_yaml::from_str(&copied).unwrap();
        assert_eq!(
            parsed["A Link to the Past"]["mode"]["open"].as_u64(),
            Some(60)
        );
        assert_eq!(
            parsed["A Link to the Past"]["mode"]["standard"].as_u64(),
            Some(40)
        );
    }

    #[test]
    fn yaml_validation_modal_shows_static_checks_and_runs_test_roll() {
        let mut rt = make_runtime(LauncherState::demo_fixture());
        click(&mut rt, "nav-options-editor");
        assert_eq!(rt.state.active_view, AppView::OptionsEditor);

        // With empty player name, static validation reports an error
        click(&mut rt, "opt-validate-btn");
        assert_eq!(rt.state.open_modal, Some(ModalKind::YamlValidation));
        assert!(rt.find("val-static-issues").is_some());
        click(&mut rt, "val-close-btn");
        assert!(rt.state.open_modal.is_none());

        // With valid player name, static checks pass and test roll succeeds
        rt.state.options_editor.player_name_edit = rune::TextEdit::new("ValidHero");
        if let Some(ref mut doc) = rt.state.options_editor.document {
            doc.player_name = "ValidHero".into();
        }
        rt.frame(1.0 / 60.0);

        click(&mut rt, "opt-validate-btn");
        assert!(rt.find("val-static-ok").is_some());
        let btn_pos = rt.find("val-test-roll-btn");
        let close_pos = rt.find("val-close-btn");
        click(&mut rt, "val-test-roll-btn");
        assert!(
            rt.find("val-roll-result").is_some(),
            "btn={btn_pos:?} close={close_pos:?} open={:?} roll_result={:?}",
            rt.state.open_modal,
            rt.state.yaml_validation.roll_result,
        );
        assert!(
            rt.state
                .test_launched
                .iter()
                .any(|(name, _)| name == "ValidateYAML")
        );
    }

    #[test]
    fn generate_host_view_selects_yamls_generates_and_hosts_zip() {
        let tmp = tempfile::tempdir().unwrap();
        let players_dir = tmp.path().join("Players");
        std::fs::create_dir_all(&players_dir).unwrap();
        std::fs::write(players_dir.join("Link.yaml"), "name: Link\n").unwrap();
        std::fs::write(players_dir.join("Sora.yaml"), "name: Sora\n").unwrap();

        let mut st = LauncherState::demo_fixture();
        if let Some(ref mut install) = st.ap_install {
            install.user_path = tmp.path().to_path_buf();
        }
        let mut rt = make_runtime(st);

        click(&mut rt, "nav-generate-host");
        assert_eq!(rt.state.active_view, AppView::GenerateHost);
        assert_eq!(rt.state.generate_host.player_yamls.len(), 2);
        assert_eq!(rt.state.generate_host.selected_yamls.len(), 2);

        // Toggle off one YAML, toggle Race mode, then click Generate
        click(&mut rt, "gh-yaml-toggle-0");
        assert_eq!(rt.state.generate_host.selected_yamls.len(), 1);
        click(&mut rt, "gh-race-switch");
        assert!(rt.state.generate_host.race);

        click(&mut rt, "gh-generate-btn");
        assert!(rt.find("gh-result-success").is_some());
        assert!(rt.find("gh-host-generated-btn").is_some());

        // Host locally
        click(&mut rt, "gh-host-generated-btn");
        assert!(rt.state.test_launched.iter().any(|(name, args)| {
            name == "Host" && args.iter().any(|a| a.ends_with("AP_123456.zip"))
        }));
    }
}
