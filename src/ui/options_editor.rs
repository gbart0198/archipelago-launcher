//! Built-in native Options Creator & YAML Editor view and Collection Editor modal.

use rune::{
    Color, Cursor, El, Key, ScrollSpec, TextEdit, TextStyle, col, el, icon, row, spacer, text,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, Divider, Kit, Loader, Placement, Select,
    SelectAppearance, Slider, Switch, TextInput,
};

use crate::ap::file_display_name;
use crate::ap::options::{
    GameOptionsSchema, OptionEntryState, OptionKind, OptionSchema, OptionValue, OptionsPage,
    ValidationSeverity, validate_player_name,
};
use crate::ui::state::{
    CollectionKind, LauncherState, OptionsLeftTab, ToastKind, component_slug,
};
use crate::ui::theme::{
    ApColors, ICON_ALERT, ICON_CHECK_CIRCLE, ICON_EXPORT, ICON_EXTERNAL, ICON_FILE_YAML,
    ICON_IMPORT, ICON_MINUS, ICON_OPTIONS_EDITOR, ICON_PLAY, ICON_PLUS, ICON_REFRESH, ICON_RESET,
    ICON_SAVE, ICON_SHUFFLE, ICON_WEIGHTS,
};

/// Builds the full Options Editor workspace inside the main viewport (to the right of the app sidebar).
pub fn build_options_editor(
    s: &LauncherState,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) -> El {
    let left_panel = build_left_panel(s, k, ap);
    let right_panel = build_editor_panel(s, k, ap, layer);

    row()
        .key("options-editor-shell")
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(left_panel)
        .child(right_panel)
}

fn build_left_panel(s: &LauncherState, k: &Kit, ap: &ApColors) -> El {
    let ed = &s.options_editor;
    let total_games = ed.schema.as_ref().map_or(0, |sc| sc.games.len());
    let total_players = ed.player_yamls.len();

    let games_active = ed.left_tab == OptionsLeftTab::Games;
    let tab_bar = row()
        .key("opt-left-tabs")
        .w_full()
        .padding(4.0)
        .gap(4.0)
        .radius(k.radius.md)
        .fill(k.c.layer_02)
        .child(left_tab_pill(
            "opt-tab-games",
            format!("Games ({total_games})"),
            games_active,
            OptionsLeftTab::Games,
            k,
            ap,
        ))
        .child(left_tab_pill(
            "opt-tab-players",
            format!("Players ({total_players})"),
            !games_active,
            OptionsLeftTab::Players,
            k,
            ap,
        ));

    let mut panel = col()
        .key("opt-left-panel")
        .w(200.0)
        .h_full()
        .min_h(0.0)
        .fill(ap.sidebar_bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_muted)
        .child(el().w_full().px(10.0).pt(12.0).pb(8.0).child(tab_bar));

    if games_active {
        let mut search = TextInput::new(&ed.game_search)
            .label("Filter games")
            .placeholder("Filter games…")
            .leading_icon(k.glyph.search)
            .width(None)
            .on_edit(|st: &mut LauncherState| &mut st.options_editor.game_search)
            .on_change(|_: &mut LauncherState, tx| {
                tx.instant();
                tx.scroll_to_y("opt-games-scroll", 0.0);
            });
        if !ed.game_search.text.is_empty() {
            search = search.clear_button().on_action(|st: &mut LauncherState, tx| {
                st.options_editor.game_search.clear();
                tx.instant();
                tx.scroll_to_y("opt-games-scroll", 0.0);
            });
        }
        panel = panel.child(
            el().w_full()
                .px(10.0)
                .pb(8.0)
                .child(search.build(k).key("opt-game-search")),
        );

        let query = ed.game_search.text.trim().to_ascii_lowercase();
        let mut list = col().w_full().px(8.0).pb(12.0).gap(2.0);
        if let Some(ref schema) = ed.schema {
            let mut matched = 0usize;
            for game in &schema.games {
                if !query.is_empty() && !game.game.to_ascii_lowercase().contains(&query) {
                    continue;
                }
                matched += 1;
                let selected = ed.selected_game.as_deref() == Some(game.game.as_str());
                let gname = game.game.clone();
                let slug = component_slug(&game.game);
                let is_external = matches!(game.options_page, OptionsPage::ExternalUrl(_));

                let mut item = row()
                    .key(format!("opt-game-{slug}"))
                    .role("button")
                    .label(game.game.clone())
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .min_h(32.0)
                    .px(9.0)
                    .py(6.0)
                    .gap(6.0)
                    .center_y()
                    .radius(k.radius.md)
                    .fill(if selected {
                        ap.active_nav_bg
                    } else {
                        Color::TRANSPARENT
                    })
                    .child(
                        text(game.game.clone())
                            .font(if selected { k.ty.small_medium } else { k.ty.small })
                            .color(if selected {
                                ap.active_nav_fg
                            } else {
                                k.c.text_base
                            })
                            .grow(1.0)
                            .shrink()
                            .truncate(),
                    );

                if is_external {
                    item = item.child(icon(&ICON_EXTERNAL, 12.0).color(k.c.icon_faint));
                } else if let Some(ref ver) = game.world_version {
                    item = item.child(
                        text(ver.clone())
                            .font(TextStyle {
                                size: 10.0,
                                line_height: 12.0,
                                ..k.ty.mono
                            })
                            .color(if selected {
                                ap.active_nav_fg.alpha(0.85)
                            } else {
                                k.c.text_faint
                            }),
                    );
                }

                let item = if selected { item } else { k.interactive(item) }.on_press_tx(
                    move |st: &mut LauncherState, tx| {
                        st.select_options_game(&gname, tx);
                    },
                );
                list = list.child(item);
            }
            if matched == 0 {
                list = list.child(
                    el().w_full().px(8.0).py(16.0).center().child(
                        text("No matching games")
                            .font(k.ty.small)
                            .color(k.c.text_faint),
                    ),
                );
            }
        } else {
            list = list.child(
                el().w_full().px(8.0).py(16.0).center().child(
                    text("No worlds indexed")
                        .font(k.ty.small)
                        .color(k.c.text_faint),
                ),
            );
        }

        let scroll = k.scroll_bar(
            col()
                .key("opt-games-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(list),
        );
        panel = panel.child(scroll);
    } else {
        // Players/ YAMLs quick-open list
        let mut list = col().w_full().px(8.0).pb(12.0).gap(4.0);
        if ed.player_yamls.is_empty() {
            list = list.child(
                col()
                    .w_full()
                    .px(10.0)
                    .py(18.0)
                    .gap(8.0)
                    .center()
                    .child(
                        text("No player YAMLs in Players/")
                            .font(k.ty.small_medium)
                            .color(k.c.text_muted),
                    )
                    .child(
                        text("Save a configuration or import an existing .yaml file.")
                            .font(k.ty.small)
                            .color(k.c.text_faint)
                            .wrap(),
                    )
                    .child(
                        Button::new("Import YAML…")
                            .variant(ButtonVariant::Outline)
                            .control_size(ControlSize::Small)
                            .icon(&ICON_IMPORT)
                            .on_press_tx(|st: &mut LauncherState, tx| {
                                st.open_import_yaml_dialog(tx);
                            })
                            .build(k)
                            .key("opt-players-empty-import"),
                    ),
            );
        } else {
            let active_path = ed
                .document
                .as_ref()
                .and_then(|d| d.loaded_file_path.as_ref());
            for (idx, path) in ed.player_yamls.iter().enumerate() {
                let is_open = active_path.is_some_and(|p| p == path);
                let label = file_display_name(path);
                let path_clone = path.clone();

                let item = row()
                    .key(format!("opt-player-yaml-{idx}"))
                    .role("button")
                    .label(format!("Open {label}"))
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .min_h(32.0)
                    .px(9.0)
                    .py(6.0)
                    .gap(7.0)
                    .center_y()
                    .radius(k.radius.md)
                    .fill(if is_open {
                        ap.active_nav_bg
                    } else {
                        Color::TRANSPARENT
                    })
                    .child(icon(&ICON_FILE_YAML, 13.0).color(if is_open {
                        ap.active_nav_fg
                    } else {
                        k.c.icon_muted
                    }))
                    .child(
                        text(label)
                            .font(if is_open { k.ty.small_medium } else { k.ty.small })
                            .color(if is_open {
                                ap.active_nav_fg
                            } else {
                                k.c.text_base
                            })
                            .grow(1.0)
                            .shrink()
                            .truncate(),
                    );
                let item = if is_open { item } else { k.interactive(item) }.on_press_tx(
                    move |st: &mut LauncherState, tx| {
                        st.import_yaml_from_path(path_clone.clone(), tx);
                    },
                );
                list = list.child(item);
            }
        }

        let scroll = k.scroll_bar(
            col()
                .key("opt-players-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(list),
        );
        panel = panel.child(scroll);
    }

    panel
}

fn left_tab_pill(
    key: &'static str,
    label: String,
    active: bool,
    tab: OptionsLeftTab,
    k: &Kit,
    ap: &ApColors,
) -> El {
    let base = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .grow(1.0)
        .h(24.0)
        .px(6.0)
        .radius(k.radius.sm)
        .center()
        .fill(if active {
            ap.card_bg
        } else {
            Color::TRANSPARENT
        })
        .child(
            text(label)
                .font(TextStyle {
                    size: 11.5,
                    weight: if active { 600.0 } else { 500.0 },
                    line_height: 14.0,
                    ..k.ty.small_medium
                })
                .color(if active {
                    k.c.text_base
                } else {
                    k.c.text_muted
                })
                .truncate(),
        );
    let el_btn = if active { base } else { k.interactive(base) };
    el_btn.on_press(move |st: &mut LauncherState| {
        st.options_editor.left_tab = tab;
        if tab == OptionsLeftTab::Players {
            st.refresh_player_yamls();
        }
    })
}

fn build_editor_panel(
    s: &LauncherState,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) -> El {
    let ed = &s.options_editor;

    // Schema not loaded yet (cold start or missing cache)
    let Some(ref _schema) = ed.schema else {
        let is_syncing = matches!(
            s.sync_status,
            crate::ui::state::SyncStatus::ColdLoading
                | crate::ui::state::SyncStatus::BackgroundSyncing
        );
        let mut empty = col()
            .key("opt-no-schema")
            .grow(1.0)
            .h_full()
            .center()
            .px(32.0)
            .gap(12.0);
        if is_syncing {
            empty = empty
                .child(Loader::new().size(22.0).color(k.c.icon_accent).build(k))
                .child(
                    text("Indexing Archipelago world options…")
                        .font(TextStyle {
                            size: 15.0,
                            weight: 600.0,
                            line_height: 20.0,
                            ..k.ty.ui_medium
                        })
                        .color(k.c.text_base),
                )
                .child(
                    text("Options schemas are cached automatically alongside worlds.")
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                );
        } else {
            empty = empty
                .child(icon(&ICON_OPTIONS_EDITOR, 32.0).color(k.c.icon_muted))
                .child(
                    text("Options schema not indexed yet")
                        .font(TextStyle {
                            size: 15.0,
                            weight: 600.0,
                            line_height: 20.0,
                            ..k.ty.ui_medium
                        })
                        .color(k.c.text_base),
                )
                .child(
                    text("Re-index your Archipelago installation to load options for all installed games.")
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                )
                .child(
                    Button::new("Re-index Worlds")
                        .variant(ButtonVariant::Submit)
                        .control_size(ControlSize::Regular)
                        .icon(&ICON_REFRESH)
                        .on_press(|st: &mut LauncherState| {
                            if !st.disable_process_spawn {
                                st.trigger_background_sync(true, true);
                            }
                        })
                        .build(k)
                        .key("opt-reindex-btn"),
                );
        }
        return empty;
    };

    let Some(game) = ed.current_game_schema() else {
        return col()
            .key("opt-no-game")
            .grow(1.0)
            .h_full()
            .center()
            .gap(8.0)
            .child(
                text("Select a game from the left panel")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(
                text("Or drop any player .yaml file onto the window to edit it.")
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            );
    };

    let mut panel = col()
        .key("opt-editor-panel")
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .min_w(0.0);

    // ── Top Toolbar ──────────────────────────────────────────────────────────
    let dirty = ed.document.as_ref().is_some_and(|d| d.dirty);
    let mut title_group = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(8.0)
        .center_y()
        .child(
            text(game.game.clone())
                .key("opt-game-title")
                .font(TextStyle {
                    size: 15.5,
                    weight: 700.0,
                    line_height: 20.0,
                    ..k.ty.ui_medium
                })
                .color(k.c.text_base)
                .truncate(),
        );
    if let Some(ref ver) = game.world_version {
        title_group = title_group.child(
            row()
                .h(18.0)
                .px(6.0)
                .radius(4.0)
                .center()
                .fill(k.c.layer_02)
                .child(
                    text(format!("v{ver}"))
                        .font(TextStyle {
                            size: 10.5,
                            line_height: 12.0,
                            ..k.ty.mono
                        })
                        .color(k.c.text_muted),
                ),
        );
    }
    if dirty {
        title_group = title_group.child(
            row()
                .h(18.0)
                .px(6.0)
                .radius(4.0)
                .center()
                .fill(ap.active_nav_bg)
                .child(
                    text("Unsaved")
                        .font(TextStyle {
                            size: 10.5,
                            weight: 600.0,
                            line_height: 12.0,
                            ..k.ty.small_medium
                        })
                        .color(ap.active_nav_fg),
                ),
        );
    }

    let is_built_in = game.options_page == OptionsPage::BuiltIn;
    let primary_actions = row()
        .gap(6.0)
        .center_y()
        .child(
            Button::new("Export…")
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Small)
                .icon(&ICON_EXPORT)
                .disabled(!is_built_in)
                .on_press_tx(|st: &mut LauncherState, tx| {
                    st.export_options_as(tx);
                })
                .build(k)
                .key("opt-export-btn")
                .cursor(Cursor::Pointer),
        )
        .child(
            Button::new("Save")
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Small)
                .icon(&ICON_SAVE)
                .disabled(!is_built_in)
                .on_press_tx(|st: &mut LauncherState, tx| {
                    st.save_options_to_players(tx);
                })
                .build(k)
                .key("opt-save-btn")
                .cursor(Cursor::Pointer),
        );

    let toolbar_row1 = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(title_group)
        .child(primary_actions);

    let mut header = col()
        .key("opt-toolbar")
        .w_full()
        .px(16.0)
        .pt(12.0)
        .pb(10.0)
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
        .child(toolbar_row1);

    if is_built_in {
        let name_text = ed.player_name_edit.text.as_str();
        let name_validation = validate_player_name(name_text);
        let is_too_long = !name_text.is_empty() && name_validation.is_err();

        let player_input = TextInput::new(&ed.player_name_edit)
            .label("Player name")
            .placeholder("Player name (1–16)")
            .width(Some(148.0))
            .invalid(is_too_long)
            .on_edit(|st: &mut LauncherState| &mut st.options_editor.player_name_edit)
            .on_change(|st: &mut LauncherState, _| {
                if let Some(ref mut doc) = st.options_editor.document {
                    doc.player_name = st.options_editor.player_name_edit.text.clone();
                    doc.dirty = true;
                }
            })
            .build(k)
            .key("opt-player-name");

        let mut toolbar_row2 = row()
            .w_full()
            .gap(6.0)
            .center_y()
            .flex_wrap()
            .child(player_input);

        if !game.presets.is_empty() {
            let preset_names: Vec<String> = game.presets.keys().cloned().collect();
            let preset_open = ed.open_select.as_deref() == Some("opt-preset");
            let preset_select = Select::new("opt-preset", &preset_names)
                .label("Options preset")
                .placeholder("Preset…")
                .appearance(SelectAppearance::Field)
                .width(120.0)
                .placement(Placement::BottomStart)
                .current(ed.selected_preset.as_deref())
                .open(preset_open)
                .on_toggle(|st: &mut LauncherState| {
                    if st.options_editor.open_select.as_deref() == Some("opt-preset") {
                        st.options_editor.open_select = None;
                    } else {
                        st.options_editor.open_select = Some("opt-preset".into());
                    }
                })
                .on_close(|st: &mut LauncherState| {
                    if st.options_editor.open_select.as_deref() == Some("opt-preset") {
                        st.options_editor.open_select = None;
                    }
                })
                .on_choose(|st: &mut LauncherState, chosen, tx| {
                    st.apply_options_preset(chosen, tx);
                })
                .build(k, layer);
            toolbar_row2 = toolbar_row2.child(preset_select);
        }

        toolbar_row2 = toolbar_row2
            .child(spacer())
            .child(
                Button::new("Validate")
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .icon(&ICON_CHECK_CIRCLE)
                    .on_press_tx(|st: &mut LauncherState, tx| {
                        st.open_yaml_validation(tx);
                    })
                    .build(k)
                    .key("opt-validate-btn")
                    .cursor(Cursor::Pointer),
            )
            .child(
                Button::new("Import")
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .icon(&ICON_IMPORT)
                    .on_press_tx(|st: &mut LauncherState, tx| {
                        st.open_import_yaml_dialog(tx);
                    })
                    .build(k)
                    .key("opt-import-btn")
                    .cursor(Cursor::Pointer),
            )
            .child(
                Button::new("Copy")
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .icon(k.glyph.copy)
                    .on_press_tx(|st: &mut LauncherState, tx| {
                        st.copy_options_yaml(tx);
                    })
                    .build(k)
                    .key("opt-copy-btn")
                    .cursor(Cursor::Pointer),
            )
            .child(
                Button::new("Reset")
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .icon(&ICON_RESET)
                    .on_press_tx(|st: &mut LauncherState, tx| {
                        st.reset_options_to_defaults(tx);
                    })
                    .build(k)
                    .key("opt-reset-btn")
                    .cursor(Cursor::Pointer),
            );

        header = header.child(toolbar_row2);

        if is_too_long {
            header = header.child(
                row()
                    .key("opt-name-validation")
                    .w_full()
                    .gap(5.0)
                    .center_y()
                    .child(icon(&ICON_ALERT, 12.0).color(k.c.danger.fg))
                    .child(
                        text("Player name cannot be longer than 16 characters.")
                            .font(k.ty.small)
                            .color(k.c.danger.fg),
                    ),
            );
        }
    } else {
        header = header.child(
            row().w_full().gap(6.0).center_y().child(
                Button::new("Import YAML…")
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .icon(&ICON_IMPORT)
                    .on_press_tx(|st: &mut LauncherState, tx| {
                        st.open_import_yaml_dialog(tx);
                    })
                    .build(k)
                    .key("opt-import-btn")
                    .cursor(Cursor::Pointer),
            ),
        );
    }

    panel = panel.child(header);

    // ── External URL or None page ────────────────────────────────────────────
    match &game.options_page {
        OptionsPage::ExternalUrl(url) => {
            let url_open = url.clone();
            let card = col()
                .key("opt-external-page")
                .grow(1.0)
                .w_full()
                .center()
                .px(32.0)
                .child(
                    col()
                        .w(420.0)
                        .padding(24.0)
                        .gap(12.0)
                        .center()
                        .radius(k.radius.lg)
                        .fill(ap.card_bg)
                        .border(1.0, ap.card_border)
                        .child(
                            el().size(44.0, 44.0)
                                .radius(22.0)
                                .fill(ap.active_nav_bg)
                                .center()
                                .child(icon(&ICON_EXTERNAL, 20.0).color(ap.active_nav_fg)),
                        )
                        .child(
                            text(format!("{} uses an external options page", game.game))
                                .font(TextStyle {
                                    size: 15.0,
                                    weight: 600.0,
                                    line_height: 20.0,
                                    ..k.ty.ui_medium
                                })
                                .color(k.c.text_base),
                        )
                        .child(
                            text(url.clone())
                                .font(k.ty.mono)
                                .color(k.c.text_muted)
                                .truncate(),
                        )
                        .child(
                            Button::new("Open Options Page in Browser")
                                .variant(ButtonVariant::Submit)
                                .control_size(ControlSize::Regular)
                                .icon(&ICON_EXTERNAL)
                                .on_press_tx(move |st: &mut LauncherState, tx| {
                                    match tx.open_url(&url_open) {
                                        Ok(()) => st.push_toast(
                                            ToastKind::Info,
                                            "Launching in default browser...",
                                            Some(url_open.clone()),
                                            tx,
                                        ),
                                        Err(e) => st.push_toast(
                                            ToastKind::Error,
                                            "Could not open browser",
                                            Some(e.to_string()),
                                            tx,
                                        ),
                                    }
                                })
                                .build(k)
                                .key("opt-open-external-url")
                                .cursor(Cursor::Pointer),
                        ),
                );
            return panel.child(card);
        }
        OptionsPage::None => {
            return panel.child(
                col()
                    .key("opt-none-page")
                    .grow(1.0)
                    .w_full()
                    .center()
                    .gap(8.0)
                    .child(
                        text(format!("{} has no configurable options page", game.game))
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base),
                    ),
            );
        }
        OptionsPage::BuiltIn => {}
    }

    // ── Filter & View Strip ──────────────────────────────────────────────────
    let mut filter_input = TextInput::new(&ed.option_search)
        .label("Filter options")
        .placeholder("Filter options by name or description…")
        .leading_icon(k.glyph.search)
        .width(None)
        .on_edit(|st: &mut LauncherState| &mut st.options_editor.option_search)
        .on_change(|_: &mut LauncherState, tx| {
            tx.instant();
            tx.scroll_to_y("options-scroll", 0.0);
        });
    if !ed.option_search.text.is_empty() {
        filter_input = filter_input
            .clear_button()
            .on_action(|st: &mut LauncherState, tx| {
                st.options_editor.option_search.clear();
                tx.instant();
                tx.scroll_to_y("options-scroll", 0.0);
            });
    }

    let filter_strip = row()
        .key("opt-filter-strip")
        .w_full()
        .px(16.0)
        .py(8.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
        .child(
            el().grow(1.0)
                .min_w(0.0)
                .child(filter_input.build(k).key("opt-filter-input")),
        )
        .child(
            Switch::new(ed.show_advanced)
                .label("Advanced")
                .control_size(ControlSize::Mini)
                .on_toggle(|st: &mut LauncherState| {
                    st.options_editor.show_advanced = !st.options_editor.show_advanced;
                })
                .build(k)
                .key("opt-show-advanced")
                .cursor(Cursor::Pointer),
        )
        .child(
            Button::new(if ed.show_description {
                "Hide Desc"
            } else {
                "Description"
            })
            .variant(if ed.show_description {
                ButtonVariant::Neutral
            } else {
                ButtonVariant::Ghost
            })
            .control_size(ControlSize::Small)
            .on_press(|st: &mut LauncherState| {
                st.options_editor.show_description = !st.options_editor.show_description;
            })
            .build(k)
            .key("opt-toggle-desc")
            .cursor(Cursor::Pointer),
        );

    panel = panel.child(filter_strip);

    if ed.show_description {
        let desc_row = row()
            .key("opt-description-bar")
            .w_full()
            .px(16.0)
            .py(8.0)
            .gap(8.0)
            .center_y()
            .fill(k.c.layer_01)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
            .child(
                text("Description")
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted),
            )
            .child(
                el().grow(1.0).min_w(0.0).child(
                    TextInput::new(&ed.description_edit)
                        .label("YAML description")
                        .placeholder("YAML description…")
                        .width(None)
                        .on_edit(|st: &mut LauncherState| &mut st.options_editor.description_edit)
                        .on_change(|st: &mut LauncherState, _| {
                            if let Some(ref mut doc) = st.options_editor.document {
                                doc.description = st.options_editor.description_edit.text.clone();
                                doc.dirty = true;
                            }
                        })
                        .build(k)
                        .key("opt-description-input"),
                ),
            );
        panel = panel.child(desc_row);
    }

    // ── Grouped Option Sections ──────────────────────────────────────────────
    let Some(ref doc) = ed.document else {
        return panel;
    };
    let opt_query = ed.option_search.text.trim().to_ascii_lowercase();
    let mut groups_col = col().w_full().px(16.0).py(12.0).gap(12.0);
    let mut rendered_options = 0usize;

    for group in &game.groups {
        let visible_opts: Vec<&OptionSchema> = group
            .options
            .iter()
            .filter(|opt| {
                let vis_ok = opt.visibility_simple_ui || ed.show_advanced;
                if !vis_ok {
                    return false;
                }
                if opt_query.is_empty() {
                    return true;
                }
                opt.display_name.to_ascii_lowercase().contains(&opt_query)
                    || opt.name.to_ascii_lowercase().contains(&opt_query)
                    || opt.doc.to_ascii_lowercase().contains(&opt_query)
            })
            .collect();

        if visible_opts.is_empty() {
            continue;
        }
        rendered_options += visible_opts.len();

        let expanded = !opt_query.is_empty() || !ed.collapsed_groups.contains(&group.name);
        let grp_name_toggle = group.name.clone();
        let grp_slug = component_slug(&group.name);

        let chevron = if expanded {
            k.glyph.chevron_down
        } else {
            k.glyph.caret_right
        };

        let grp_header = k
            .interactive(
                row()
                    .key(format!("opt-group-{grp_slug}"))
                    .role("button")
                    .label(format!("{} ({} options)", group.name, visible_opts.len()))
                    .expanded(expanded)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .h(36.0)
                    .px(12.0)
                    .gap(8.0)
                    .center_y()
                    .child(icon(chevron, 14.0).color(k.c.icon_muted))
                    .child(
                        text(group.name.clone())
                            .font(TextStyle {
                                size: 13.0,
                                weight: 600.0,
                                line_height: 17.0,
                                ..k.ty.ui_medium
                            })
                            .color(k.c.text_base)
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(
                        row()
                            .h(18.0)
                            .px(6.0)
                            .radius(9.0)
                            .center()
                            .fill(k.c.layer_02)
                            .child(
                                text(format!("{}", visible_opts.len()))
                                    .font(TextStyle {
                                        size: 10.5,
                                        weight: 600.0,
                                        line_height: 12.0,
                                        ..k.ty.small_medium
                                    })
                                    .color(k.c.text_faint),
                            ),
                    ),
            )
            .on_press(move |st: &mut LauncherState| {
                st.toggle_options_group(&grp_name_toggle);
            });

        let mut grp_card = col()
            .key(format!("opt-group-card-{grp_slug}"))
            .w_full()
            .radius(k.radius.lg)
            .fill(ap.card_bg)
            .border(1.0, ap.card_border)
            .child(grp_header);

        if expanded {
            for opt in visible_opts {
                let entry = doc
                    .values
                    .get(&opt.name)
                    .cloned()
                    .unwrap_or_else(|| opt.default_entry());
                grp_card = grp_card.child(build_option_row(s, game, opt, &entry, k, ap, layer));
            }
        }

        groups_col = groups_col.child(grp_card);
    }

    if rendered_options == 0 {
        groups_col = groups_col.child(
            col()
                .key("opt-no-matches")
                .w_full()
                .py(36.0)
                .center()
                .gap(8.0)
                .child(
                    text(format!("No options match \"{}\"", ed.option_search.text.trim()))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(
                    Button::new("Clear filter")
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Small)
                        .on_press(|st: &mut LauncherState| {
                            st.options_editor.option_search.clear();
                        })
                        .build(k)
                        .key("opt-clear-filter-btn"),
                ),
        );
    }

    let scroll_vp = k.scroll_bar(
        col()
            .key("options-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(8.0)
            .child(groups_col),
    );

    panel.child(scroll_vp)
}

fn build_option_row(
    s: &LauncherState,
    _game: &GameOptionsSchema,
    opt: &OptionSchema,
    entry: &OptionEntryState,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) -> El {
    let is_random = entry.is_random;
    let opt_name_rand = opt.name.clone();

    let mut header = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(opt.display_name.clone())
                .font(TextStyle {
                    size: 13.0,
                    weight: 600.0,
                    line_height: 17.0,
                    ..k.ty.ui_medium
                })
                .color(k.c.text_base)
                .truncate(),
        );

    if !opt.visibility_simple_ui {
        header = header.child(
            row()
                .h(16.0)
                .px(5.0)
                .radius(4.0)
                .center()
                .fill(ap.badge_adjuster_bg)
                .child(
                    text("Advanced")
                        .font(TextStyle {
                            size: 9.5,
                            weight: 600.0,
                            line_height: 11.0,
                            ..k.ty.small_medium
                        })
                        .color(ap.badge_adjuster_fg),
                ),
        );
    }

    header = header.child(spacer());

    let is_weighted = entry.value.is_weighted() && !is_random;
    if opt.kind.supports_weights() {
        let opt_name_weights = opt.name.clone();
        let active_count = match &entry.value {
            OptionValue::Weighted(map) => map.values().filter(|&&w| w > 0).count(),
            _ => 0,
        };
        let weight_label = if is_weighted {
            format!("Weighted ({active_count})")
        } else {
            "Weights".to_owned()
        };
        let weights_pill = k
            .interactive(
                row()
                    .key(format!("opt-weights-{}", opt.name))
                    .role("button")
                    .label(format!("Edit weights for {}", opt.display_name))
                    .checked(is_weighted)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .h(22.0)
                    .px(8.0)
                    .gap(5.0)
                    .radius(11.0)
                    .center_y()
                    .fill(if is_weighted {
                        ap.badge_adjuster_bg
                    } else {
                        k.c.layer_02
                    })
                    .border(
                        1.0,
                        if is_weighted {
                            ap.badge_adjuster_fg.alpha(0.55)
                        } else {
                            k.c.border_muted
                        },
                    )
                    .child(icon(&ICON_WEIGHTS, 11.0).color(if is_weighted {
                        ap.badge_adjuster_fg
                    } else {
                        k.c.icon_muted
                    }))
                    .child(
                        text(weight_label)
                            .font(TextStyle {
                                size: 11.0,
                                weight: if is_weighted { 600.0 } else { 500.0 },
                                line_height: 13.0,
                                ..k.ty.small_medium
                            })
                            .color(if is_weighted {
                                ap.badge_adjuster_fg
                            } else {
                                k.c.text_muted
                            }),
                    ),
            )
            .on_press(move |st: &mut LauncherState| {
                st.open_weights_editor(&opt_name_weights);
            });
        header = header.child(weights_pill);
    }

    if opt.can_randomize {
        let rand_pill = k
            .interactive(
                row()
                    .key(format!("opt-rand-{}", opt.name))
                    .role("button")
                    .label(format!("Randomize {}", opt.display_name))
                    .checked(is_random)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .h(22.0)
                    .px(8.0)
                    .gap(5.0)
                    .radius(11.0)
                    .center_y()
                    .fill(if is_random {
                        ap.active_nav_bg
                    } else {
                        k.c.layer_02
                    })
                    .border(
                        1.0,
                        if is_random {
                            k.c.bg_accent.alpha(0.55)
                        } else {
                            k.c.border_muted
                        },
                    )
                    .child(icon(&ICON_SHUFFLE, 11.0).color(if is_random {
                        ap.active_nav_fg
                    } else {
                        k.c.icon_muted
                    }))
                    .child(
                        text("Random")
                            .font(TextStyle {
                                size: 11.0,
                                weight: if is_random { 600.0 } else { 500.0 },
                                line_height: 13.0,
                                ..k.ty.small_medium
                            })
                            .color(if is_random {
                                ap.active_nav_fg
                            } else {
                                k.c.text_muted
                            }),
                    ),
            )
            .on_press(move |st: &mut LauncherState| {
                let next = !is_random;
                if let Some(ref mut doc) = st.options_editor.document {
                    doc.set_random(&opt_name_rand, next);
                }
            });
        header = header.child(rand_pill);
    }

    let mut container = col()
        .key(format!("opt-row-{}", opt.name))
        .w_full()
        .px(14.0)
        .py(11.0)
        .gap(5.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
        .child(header);

    if !opt.doc.is_empty() {
        let cleaned_doc = clean_doc_text(&opt.doc);
        container = container.child(
            text(cleaned_doc)
                .font(TextStyle {
                    size: 11.5,
                    line_height: 16.0,
                    ..k.ty.small
                })
                .color(k.c.text_muted)
                .wrap()
                .w_full(),
        );
    }

    let control = build_option_control(s, opt, entry, k, ap, layer);
    let mut ctrl_row = row()
        .w_full()
        .pt(3.0)
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .child(control);
    if is_random {
        ctrl_row = ctrl_row.child(
            row()
                .h(20.0)
                .px(7.0)
                .radius(4.0)
                .center()
                .fill(ap.active_nav_bg)
                .child(
                    text("Randomized")
                        .font(TextStyle {
                            size: 10.5,
                            weight: 600.0,
                            line_height: 12.0,
                            ..k.ty.small_medium
                        })
                        .color(ap.active_nav_fg),
                ),
        );
    }

    container.child(ctrl_row)
}

fn build_option_control(
    s: &LauncherState,
    opt: &OptionSchema,
    entry: &OptionEntryState,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) -> El {
    let disabled = entry.is_random;
    let opt_name = opt.name.clone();

    if let OptionValue::Weighted(map) = &entry.value {
        if !disabled {
            let total: u64 = map.values().sum();
            let mut sorted: Vec<(&String, &u64)> = map.iter().filter(|(_, w)| **w > 0).collect();
            sorted.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));

            let mut pills = row().gap(6.0).center_y().flex_wrap();
            for (k_str, w) in sorted.iter().take(4) {
                let pct = if total > 0 {
                    (**w as f64 / total as f64) * 100.0
                } else {
                    0.0
                };
                pills = pills.child(
                    row()
                        .h(22.0)
                        .px(8.0)
                        .gap(5.0)
                        .radius(k.radius.sm)
                        .center_y()
                        .fill(ap.badge_adjuster_bg)
                        .child(
                            text((*k_str).clone())
                                .font(k.ty.small_medium)
                                .color(ap.badge_adjuster_fg),
                        )
                        .child(
                            text(format!("{pct:.0}%"))
                                .font(TextStyle {
                                    size: 10.5,
                                    weight: 600.0,
                                    line_height: 12.0,
                                    ..k.ty.mono
                                })
                                .color(k.c.text_muted),
                        ),
                );
            }
            if sorted.len() > 4 {
                pills = pills.child(
                    text(format!("+{} more", sorted.len() - 4))
                        .font(k.ty.small)
                        .color(k.c.text_faint),
                );
            }

            let name_edit = opt_name.clone();
            return pills.child(
                Button::new("Edit Weights…")
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .icon(&ICON_WEIGHTS)
                    .on_press(move |st: &mut LauncherState| {
                        st.open_weights_editor(&name_edit);
                    })
                    .build(k)
                    .key(format!("opt-edit-weights-{opt_name}"))
                    .cursor(Cursor::Pointer),
            );
        }
    }

    match &opt.kind {
        OptionKind::Toggle { default } => {
            let checked = match entry.value {
                OptionValue::Bool(b) => b,
                _ => *default,
            };
            let name_cb = opt_name.clone();
            row()
                .gap(8.0)
                .center_y()
                .child(
                    Switch::new(checked)
                        .label(opt.display_name.clone())
                        .hide_label()
                        .control_size(ControlSize::Small)
                        .disabled(disabled)
                        .on_toggle(move |st: &mut LauncherState| {
                            if let Some(ref mut doc) = st.options_editor.document {
                                doc.set_value(&name_cb, OptionValue::Bool(!checked));
                            }
                        })
                        .build(k)
                        .key(format!("opt-ctrl-{opt_name}"))
                        .cursor(Cursor::Pointer),
                )
                .child(
                    text(if checked { "Enabled" } else { "Disabled" })
                        .font(k.ty.small_medium)
                        .color(if disabled {
                            k.c.text_faint
                        } else if checked {
                            k.c.text_base
                        } else {
                            k.c.text_muted
                        }),
                )
        }

        OptionKind::Range {
            range_start,
            range_end,
            default,
        } => {
            let val = match entry.value {
                OptionValue::Int(i) => i,
                _ => *default,
            };
            let (lo, hi) = (*range_start, *range_end);
            let name_slider = opt_name.clone();
            let name_dec = opt_name.clone();
            let name_inc = opt_name.clone();

            row()
                .gap(8.0)
                .center_y()
                .child(
                    Slider::new(format!("opt-slider-{opt_name}"), val as f32)
                        .range(lo as f32..=hi as f32)
                        .step(1.0)
                        .label(opt.display_name.clone())
                        .hide_label()
                        .value_text(val.to_string())
                        .width(190.0)
                        .disabled(disabled)
                        .on_change(move |st: &mut LauncherState, v, _| {
                            let snapped = (v.round() as i64).clamp(lo, hi);
                            if let Some(ref mut doc) = st.options_editor.document {
                                doc.set_value(&name_slider, OptionValue::Int(snapped));
                            }
                        })
                        .build(k),
                )
                .child(stepper_btn(
                    format!("opt-dec-{opt_name}"),
                    &ICON_MINUS,
                    "Decrease",
                    disabled || val <= lo,
                    k,
                    move |st| {
                        let next = (val - 1).clamp(lo, hi);
                        if let Some(ref mut doc) = st.options_editor.document {
                            doc.set_value(&name_dec, OptionValue::Int(next));
                        }
                    },
                ))
                .child(value_pill(val.to_string(), disabled, k))
                .child(stepper_btn(
                    format!("opt-inc-{opt_name}"),
                    &ICON_PLUS,
                    "Increase",
                    disabled || val >= hi,
                    k,
                    move |st| {
                        let next = (val + 1).clamp(lo, hi);
                        if let Some(ref mut doc) = st.options_editor.document {
                            doc.set_value(&name_inc, OptionValue::Int(next));
                        }
                    },
                ))
                .child(
                    text(format!("{lo}–{hi}"))
                        .font(k.ty.small)
                        .color(k.c.text_faint),
                )
        }

        OptionKind::NamedRange {
            range_start,
            range_end,
            special_range_names,
            default_int,
            default_name,
        } => {
            let (val, cur_name) = match &entry.value {
                OptionValue::NamedInt { value, name } => (*value, name.clone()),
                OptionValue::Int(i) => (*i, None),
                _ => (*default_int, default_name.clone()),
            };
            let (lo, hi) = (*range_start, *range_end);
            let special_slider = special_range_names.clone();
            let special_dec = special_range_names.clone();
            let special_inc = special_range_names.clone();
            let special_choose = special_range_names.clone();
            let name_slider = opt_name.clone();
            let name_dec = opt_name.clone();
            let name_inc = opt_name.clone();
            let name_choose = opt_name.clone();

            let select_key = format!("opt-named-{opt_name}");
            let select_key_open = select_key.clone();
            let select_key_close = select_key.clone();
            let is_open = s.options_editor.open_select.as_deref() == Some(select_key.as_str());

            let named_labels: Vec<String> = special_range_names
                .keys()
                .map(|k_name| title_case_key(k_name))
                .collect();
            let current_label = cur_name
                .as_deref()
                .map(title_case_key)
                .unwrap_or_else(|| "Custom".to_owned());

            let mut r = row()
                .gap(7.0)
                .center_y()
                .flex_wrap()
                .child(
                    Slider::new(format!("opt-slider-{opt_name}"), val.clamp(lo, hi) as f32)
                        .range(lo as f32..=hi as f32)
                        .step(1.0)
                        .label(opt.display_name.clone())
                        .hide_label()
                        .value_text(val.to_string())
                        .width(136.0)
                        .disabled(disabled)
                        .on_change(move |st: &mut LauncherState, v, _| {
                            let snapped = (v.round() as i64).clamp(lo, hi);
                            let matched = special_slider
                                .iter()
                                .find(|(_, sv)| **sv == snapped)
                                .map(|(sk, _)| sk.clone());
                            if let Some(ref mut doc) = st.options_editor.document {
                                doc.set_value(
                                    &name_slider,
                                    OptionValue::NamedInt {
                                        value: snapped,
                                        name: matched,
                                    },
                                );
                            }
                        })
                        .build(k),
                )
                .child(stepper_btn(
                    format!("opt-dec-{opt_name}"),
                    &ICON_MINUS,
                    "Decrease",
                    disabled || val <= lo,
                    k,
                    move |st| {
                        let next = (val - 1).clamp(lo, hi);
                        let matched = special_dec
                            .iter()
                            .find(|(_, sv)| **sv == next)
                            .map(|(sk, _)| sk.clone());
                        if let Some(ref mut doc) = st.options_editor.document {
                            doc.set_value(
                                &name_dec,
                                OptionValue::NamedInt {
                                    value: next,
                                    name: matched,
                                },
                            );
                        }
                    },
                ))
                .child(value_pill(val.to_string(), disabled, k))
                .child(stepper_btn(
                    format!("opt-inc-{opt_name}"),
                    &ICON_PLUS,
                    "Increase",
                    disabled || val >= hi,
                    k,
                    move |st| {
                        let next = (val + 1).clamp(lo, hi);
                        let matched = special_inc
                            .iter()
                            .find(|(_, sv)| **sv == next)
                            .map(|(sk, _)| sk.clone());
                        if let Some(ref mut doc) = st.options_editor.document {
                            doc.set_value(
                                &name_inc,
                                OptionValue::NamedInt {
                                    value: next,
                                    name: matched,
                                },
                            );
                        }
                    },
                ));

            if !named_labels.is_empty() {
                let select_el = Select::new(select_key, &named_labels)
                    .label(format!("{} preset value", opt.display_name))
                    .appearance(SelectAppearance::Field)
                    .width(110.0)
                    .placement(Placement::BottomStart)
                    .current(Some(current_label.as_str()))
                    .open(is_open)
                    .disabled(disabled)
                    .on_toggle(move |st: &mut LauncherState| {
                        if st.options_editor.open_select.as_deref()
                            == Some(select_key_open.as_str())
                        {
                            st.options_editor.open_select = None;
                        } else {
                            st.options_editor.open_select = Some(select_key_open.clone());
                        }
                    })
                    .on_close(move |st: &mut LauncherState| {
                        if st.options_editor.open_select.as_deref()
                            == Some(select_key_close.as_str())
                        {
                            st.options_editor.open_select = None;
                        }
                    })
                    .on_choose(move |st: &mut LauncherState, chosen_label, _| {
                        let found = special_choose
                            .iter()
                            .find(|(sk, _)| title_case_key(sk) == chosen_label)
                            .map(|(sk, sv)| (sk.clone(), *sv));
                        if let Some((sk, sv)) = found {
                            if let Some(ref mut doc) = st.options_editor.document {
                                doc.set_value(
                                    &name_choose,
                                    OptionValue::NamedInt {
                                        value: sv,
                                        name: Some(sk),
                                    },
                                );
                            }
                        }
                        st.options_editor.open_select = None;
                    })
                    .build(k, layer);
                r = r.child(select_el);
            }
            r
        }

        OptionKind::Choice { choices, default } => {
            let cur_key = match &entry.value {
                OptionValue::String(v) => v.as_str(),
                _ => default.as_str(),
            };
            let current_label = choices
                .iter()
                .find(|c| c.key == cur_key)
                .map(|c| c.label.as_str())
                .unwrap_or(cur_key);
            let labels: Vec<String> = choices.iter().map(|c| c.label.clone()).collect();
            let choices_map: Vec<(String, String)> = choices
                .iter()
                .map(|c| (c.label.clone(), c.key.clone()))
                .collect();

            let select_key = format!("opt-choice-{opt_name}");
            let key_toggle = select_key.clone();
            let key_close = select_key.clone();
            let name_choose = opt_name.clone();
            let is_open = s.options_editor.open_select.as_deref() == Some(select_key.as_str());

            Select::new(select_key, &labels)
                .label(opt.display_name.clone())
                .appearance(SelectAppearance::Field)
                .width(220.0)
                .placement(Placement::BottomStart)
                .current(Some(current_label))
                .open(is_open)
                .disabled(disabled)
                .on_toggle(move |st: &mut LauncherState| {
                    if st.options_editor.open_select.as_deref() == Some(key_toggle.as_str()) {
                        st.options_editor.open_select = None;
                    } else {
                        st.options_editor.open_select = Some(key_toggle.clone());
                    }
                })
                .on_close(move |st: &mut LauncherState| {
                    if st.options_editor.open_select.as_deref() == Some(key_close.as_str()) {
                        st.options_editor.open_select = None;
                    }
                })
                .on_choose(move |st: &mut LauncherState, chosen_label, _| {
                    let chosen_key = choices_map
                        .iter()
                        .find(|(lbl, _)| lbl == chosen_label)
                        .map(|(_, key)| key.clone())
                        .unwrap_or_else(|| chosen_label.to_owned());
                    if let Some(ref mut doc) = st.options_editor.document {
                        doc.set_value(&name_choose, OptionValue::String(chosen_key));
                    }
                    st.options_editor.open_select = None;
                })
                .build(k, layer)
        }

        OptionKind::TextChoice { choices, default } => {
            let cur_str = match &entry.value {
                OptionValue::String(v) => v.as_str(),
                _ => default.as_str(),
            };
            let current_label = choices
                .iter()
                .find(|c| c.key == cur_str)
                .map(|c| c.label.as_str())
                .unwrap_or("Custom");
            let labels: Vec<String> = choices.iter().map(|c| c.label.clone()).collect();
            let choices_map: Vec<(String, String)> = choices
                .iter()
                .map(|c| (c.label.clone(), c.key.clone()))
                .collect();

            let select_key = format!("opt-choice-{opt_name}");
            let key_toggle = select_key.clone();
            let key_close = select_key.clone();
            let name_choose = opt_name.clone();
            let name_edit = opt_name.clone();
            let name_change = opt_name.clone();
            let is_open = s.options_editor.open_select.as_deref() == Some(select_key.as_str());

            let select_el = Select::new(select_key, &labels)
                .label(format!("{} presets", opt.display_name))
                .appearance(SelectAppearance::Field)
                .width(156.0)
                .placement(Placement::BottomStart)
                .current(Some(current_label))
                .open(is_open)
                .disabled(disabled)
                .on_toggle(move |st: &mut LauncherState| {
                    if st.options_editor.open_select.as_deref() == Some(key_toggle.as_str()) {
                        st.options_editor.open_select = None;
                    } else {
                        st.options_editor.open_select = Some(key_toggle.clone());
                    }
                })
                .on_close(move |st: &mut LauncherState| {
                    if st.options_editor.open_select.as_deref() == Some(key_close.as_str()) {
                        st.options_editor.open_select = None;
                    }
                })
                .on_choose(move |st: &mut LauncherState, chosen_label, _| {
                    let chosen_key = choices_map
                        .iter()
                        .find(|(lbl, _)| lbl == chosen_label)
                        .map(|(_, key)| key.clone())
                        .unwrap_or_else(|| chosen_label.to_owned());
                    if let Some(ref mut doc) = st.options_editor.document {
                        doc.set_value(&name_choose, OptionValue::String(chosen_key.clone()));
                    }
                    st.options_editor
                        .option_text_edits
                        .insert(name_choose.clone(), TextEdit::new(&chosen_key));
                    st.options_editor.open_select = None;
                })
                .build(k, layer);

            let fallback_edit = TextEdit::new(cur_str);
            let edit_ref = s
                .options_editor
                .option_text_edits
                .get(&opt_name)
                .unwrap_or(&fallback_edit);

            let text_el = TextInput::new(edit_ref)
                .label(format!("{} custom text", opt.display_name))
                .placeholder("Custom text…")
                .width(Some(190.0))
                .disabled(disabled)
                .on_edit(move |st: &mut LauncherState| {
                    st.options_editor
                        .option_text_edits
                        .entry(name_edit.clone())
                        .or_insert_with(|| TextEdit::new(""))
                })
                .on_change(move |st: &mut LauncherState, _| {
                    let next = st
                        .options_editor
                        .option_text_edits
                        .get(&name_change)
                        .map(|e| e.text.clone())
                        .unwrap_or_default();
                    if let Some(ref mut doc) = st.options_editor.document {
                        doc.set_value(&name_change, OptionValue::String(next));
                    }
                })
                .build(k)
                .key(format!("opt-text-{opt_name}"));

            row().gap(8.0).center_y().flex_wrap().child(select_el).child(text_el)
        }

        OptionKind::FreeText { default } => {
            let cur_str = match &entry.value {
                OptionValue::String(v) => v.as_str(),
                _ => default.as_str(),
            };
            let fallback_edit = TextEdit::new(cur_str);
            let edit_ref = s
                .options_editor
                .option_text_edits
                .get(&opt_name)
                .unwrap_or(&fallback_edit);
            let name_edit = opt_name.clone();
            let name_change = opt_name.clone();

            TextInput::new(edit_ref)
                .label(opt.display_name.clone())
                .placeholder("Enter text…")
                .width(Some(280.0))
                .disabled(disabled)
                .on_edit(move |st: &mut LauncherState| {
                    st.options_editor
                        .option_text_edits
                        .entry(name_edit.clone())
                        .or_insert_with(|| TextEdit::new(""))
                })
                .on_change(move |st: &mut LauncherState, _| {
                    let next = st
                        .options_editor
                        .option_text_edits
                        .get(&name_change)
                        .map(|e| e.text.clone())
                        .unwrap_or_default();
                    if let Some(ref mut doc) = st.options_editor.document {
                        doc.set_value(&name_change, OptionValue::String(next));
                    }
                })
                .build(k)
                .key(format!("opt-text-{opt_name}"))
        }

        OptionKind::OptionSet { .. }
        | OptionKind::OptionList { .. }
        | OptionKind::OptionCounter { .. } => {
            let (count, preview) = summarize_collection(&entry.value);
            let name_open = opt_name.clone();
            let badge_label = if count == 0 {
                "Empty".to_owned()
            } else if count == 1 {
                "1 item".to_owned()
            } else {
                format!("{count} items")
            };

            let mut r = row()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .h(24.0)
                        .px(9.0)
                        .radius(k.radius.sm)
                        .center_y()
                        .fill(if count > 0 {
                            ap.badge_tool_bg
                        } else {
                            k.c.layer_02
                        })
                        .child(
                            text(badge_label)
                                .font(k.ty.small_medium)
                                .color(if count > 0 {
                                    ap.badge_tool_fg
                                } else {
                                    k.c.text_faint
                                }),
                        ),
                )
                .child(
                    Button::new("Edit…")
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Small)
                        .disabled(disabled)
                        .on_press(move |st: &mut LauncherState| {
                            st.open_collection_editor(&name_open);
                        })
                        .build(k)
                        .key(format!("opt-edit-{opt_name}"))
                        .cursor(Cursor::Pointer),
                );

            if !preview.is_empty() {
                r = r.child(
                    text(preview)
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .shrink()
                        .truncate(),
                );
            }
            r
        }

        OptionKind::Unsupported { type_name, .. } => {
            let raw_preview = match &entry.value {
                OptionValue::RawYaml(v) => serde_yaml::to_string(v)
                    .unwrap_or_default()
                    .trim()
                    .replace('\n', " "),
                _ => String::new(),
            };
            row()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .h(22.0)
                        .px(8.0)
                        .radius(4.0)
                        .center()
                        .fill(k.c.layer_02)
                        .child(
                            text(format!("Edit manually in YAML ({type_name})"))
                                .font(k.ty.small)
                                .color(k.c.text_muted),
                        ),
                )
                .child(
                    text(raw_preview)
                        .font(k.ty.mono)
                        .color(k.c.text_faint)
                        .shrink()
                        .truncate(),
                )
        }
    }
}

/// Builds the Collection Editor Modal for `OptionSet`, `OptionList`, and `OptionCounter`.
pub fn build_collection_editor_modal(
    s: &LauncherState,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) {
    let Some(ref ce) = s.collection_editor else {
        return;
    };

    let kind_label = match ce.kind {
        CollectionKind::Set => "Unique Set",
        CollectionKind::List => "Ordered List (duplicates allowed)",
        CollectionKind::Counter { .. } => "Item Counter",
    };

    let add_input = TextInput::new(&ce.input)
        .label("Add item")
        .placeholder(if ce.valid_keys.is_empty() {
            "Type value and press Enter…"
        } else {
            "Search valid items or type name…"
        })
        .leading_icon(k.glyph.search)
        .width(None)
        .invalid(ce.validation_error.is_some())
        .on_edit(|st: &mut LauncherState| {
            &mut st
                .collection_editor
                .as_mut()
                .expect("collection editor active")
                .input
        })
        .on_change(|st: &mut LauncherState, _| {
            if let Some(ref mut ce) = st.collection_editor {
                ce.validation_error = None;
            }
        })
        .on_key(|st: &mut LauncherState, ev, tx| {
            if ev.key == Key::Enter {
                st.collection_add_item(None);
                tx.instant();
                return true;
            }
            false
        })
        .build(k)
        .key("col-search-input");

    let add_bar = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(el().grow(1.0).min_w(0.0).child(add_input))
        .child(
            Button::new("Add")
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Regular)
                .icon(&ICON_PLUS)
                .on_press_tx(|st: &mut LauncherState, tx| {
                    st.collection_add_item(None);
                    tx.instant();
                })
                .build(k)
                .key("col-add-btn")
                .cursor(Cursor::Pointer),
        );

    let mut body = col()
        .w_full()
        .px(16.0)
        .pb(16.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    row()
                        .h(20.0)
                        .px(7.0)
                        .radius(4.0)
                        .center()
                        .fill(ap.active_nav_bg)
                        .child(
                            text(kind_label)
                                .font(k.ty.small_medium)
                                .color(ap.active_nav_fg),
                        ),
                )
                .child(
                    text(if ce.valid_keys.is_empty() {
                        "Any text accepted".to_owned()
                    } else {
                        format!("{} valid keys available", ce.valid_keys.len())
                    })
                    .font(k.ty.small)
                    .color(k.c.text_faint),
                ),
        )
        .child(add_bar);

    if let Some(ref err) = ce.validation_error {
        body = body.child(
            row()
                .key("col-validation-error")
                .w_full()
                .px(10.0)
                .py(6.0)
                .gap(6.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(k.c.danger.bg)
                .border(1.0, k.c.danger.border)
                .child(icon(&ICON_ALERT, 13.0).color(k.c.danger.fg))
                .child(text(err.clone()).font(k.ty.small_medium).color(k.c.danger.fg)),
        );
    }

    // Live autocomplete suggestions
    let suggestions = ce.suggestions(8);
    if !suggestions.is_empty() {
        let mut chips = row().w_full().gap(5.0).flex_wrap();
        for (idx, cand) in suggestions.into_iter().enumerate() {
            let cand_add = cand.clone();
            let chip = k
                .interactive(
                    row()
                        .key(format!("col-suggest-{idx}"))
                        .role("button")
                        .label(format!("Add {cand}"))
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .h(24.0)
                        .px(8.0)
                        .gap(4.0)
                        .radius(5.0)
                        .center_y()
                        .fill(k.c.layer_02)
                        .border(1.0, k.c.border_muted)
                        .child(icon(&ICON_PLUS, 11.0).color(k.c.icon_accent))
                        .child(text(cand).font(k.ty.small).color(k.c.text_base)),
                )
                .on_press_tx(move |st: &mut LauncherState, tx| {
                    st.collection_add_item(Some(cand_add.clone()));
                    tx.instant();
                });
            chips = chips.child(chip);
        }
        body = body.child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text("Suggestions (click to add)")
                        .font(k.ty.small)
                        .color(k.c.text_faint),
                )
                .child(chips),
        );
    }

    body = body.child(Divider::horizontal().build(k));

    // Current entries list
    let mut entries_col = col().w_full().gap(4.0).padding(6.0);
    let total_entries = match ce.kind {
        CollectionKind::Counter { .. } => ce.counter_items.len(),
        _ => ce.list_items.len(),
    };

    if total_entries == 0 {
        entries_col = entries_col.child(
            el().w_full().py(22.0).center().child(
                text("No items added yet.")
                    .font(k.ty.small)
                    .color(k.c.text_faint),
            ),
        );
    } else {
        match ce.kind {
            CollectionKind::Set | CollectionKind::List => {
                for (idx, item) in ce.list_items.iter().enumerate() {
                    let row_el = row()
                        .key(format!("col-item-{idx}"))
                        .w_full()
                        .h(30.0)
                        .px(10.0)
                        .gap(8.0)
                        .center_y()
                        .radius(k.radius.sm)
                        .fill(k.c.layer_01)
                        .border(1.0, k.c.border_muted)
                        .child(
                            text(item.clone())
                                .font(k.ty.small_medium)
                                .color(k.c.text_base)
                                .grow(1.0)
                                .shrink()
                                .truncate(),
                        )
                        .child(
                            k.interactive(
                                row()
                                    .key(format!("col-remove-{idx}"))
                                    .role("button")
                                    .label(format!("Remove {item}"))
                                    .focusable(true)
                                    .cursor(Cursor::Pointer)
                                    .size(22.0, 22.0)
                                    .radius(4.0)
                                    .center()
                                    .child(icon(k.glyph.close, 12.0).color(k.c.icon_muted)),
                            )
                            .on_press(move |st: &mut LauncherState| {
                                st.collection_remove_list_index(idx);
                            }),
                        );
                    entries_col = entries_col.child(row_el);
                }
            }
            CollectionKind::Counter { min, max } => {
                let lo = min.unwrap_or(0);
                let hi = max.unwrap_or(100_000);
                for (key_name, &count) in &ce.counter_items {
                    let slug = component_slug(key_name);
                    let k_dec = key_name.clone();
                    let k_inc = key_name.clone();
                    let k_rem = key_name.clone();

                    let row_el = row()
                        .key(format!("col-counter-{slug}"))
                        .w_full()
                        .h(32.0)
                        .px(10.0)
                        .gap(6.0)
                        .center_y()
                        .radius(k.radius.sm)
                        .fill(k.c.layer_01)
                        .border(1.0, k.c.border_muted)
                        .child(
                            text(key_name.clone())
                                .font(k.ty.small_medium)
                                .color(k.c.text_base)
                                .grow(1.0)
                                .shrink()
                                .truncate(),
                        )
                        .child(stepper_btn(
                            format!("col-dec-{slug}"),
                            &ICON_MINUS,
                            "Decrease count",
                            count <= lo,
                            k,
                            move |st| st.collection_adjust_counter(&k_dec, -1),
                        ))
                        .child(value_pill(count.to_string(), false, k))
                        .child(stepper_btn(
                            format!("col-inc-{slug}"),
                            &ICON_PLUS,
                            "Increase count",
                            count >= hi,
                            k,
                            move |st| st.collection_adjust_counter(&k_inc, 1),
                        ))
                        .child(
                            k.interactive(
                                row()
                                    .key(format!("col-remove-{slug}"))
                                    .role("button")
                                    .label(format!("Remove {key_name}"))
                                    .focusable(true)
                                    .cursor(Cursor::Pointer)
                                    .size(22.0, 22.0)
                                    .radius(4.0)
                                    .center()
                                    .child(icon(k.glyph.close, 12.0).color(k.c.icon_muted)),
                            )
                            .on_press(move |st: &mut LauncherState| {
                                st.collection_remove_counter_key(&k_rem);
                            }),
                        );
                    entries_col = entries_col.child(row_el);
                }
            }
        }
    }

    let entries_scroll = k.scroll_bar(
        col()
            .key("col-entries-scroll")
            .w_full()
            .max_h(200.0)
            .min_h(80.0)
            .radius(k.radius.md)
            .fill(k.c.bg_base)
            .border(1.0, k.c.border_muted)
            .scroll(ScrollSpec::default())
            .child(entries_col),
    );

    let footer = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(format!(
                "{total_entries} {}",
                if total_entries == 1 { "entry" } else { "entries" }
            ))
            .font(k.ty.small)
            .color(k.c.text_muted),
        )
        .child(
            Button::new("Clear All")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .disabled(total_entries == 0)
                .on_press(|st: &mut LauncherState| {
                    st.collection_clear_all();
                })
                .build(k)
                .key("col-clear-btn")
                .cursor(Cursor::Pointer),
        )
        .child(spacer())
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Regular)
                .on_press(|st: &mut LauncherState| {
                    st.collection_cancel();
                })
                .build(k)
                .key("col-cancel-btn")
                .cursor(Cursor::Pointer),
        )
        .child(
            Button::new("Apply")
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Regular)
                .on_press(|st: &mut LauncherState| {
                    st.collection_apply();
                })
                .build(k)
                .key("col-apply-btn")
                .cursor(Cursor::Pointer),
        );

    body = body.child(entries_scroll).child(footer);

    let mut dlg = Dialog::new("option-collection", ce.display_name.clone())
        .open(true)
        .width(520.0)
        .fit()
        .on_close(|st: &mut LauncherState| st.collection_cancel())
        .child(body);
    if !ce.doc.is_empty() {
        dlg = dlg.description(clean_doc_text(&ce.doc));
    }
    dlg.build(k, layer);
}

fn stepper_btn(
    key: String,
    glyph: &'static rune::Icon,
    label: &'static str,
    disabled: bool,
    k: &Kit,
    on_press: impl Fn(&mut LauncherState) + 'static,
) -> El {
    let base = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(!disabled)
        .disabled(disabled)
        .cursor(if disabled {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .size(24.0, 24.0)
        .radius(k.radius.sm)
        .center()
        .fill(k.c.layer_02)
        .border(1.0, k.c.border_muted)
        .child(icon(glyph, 12.0).color(if disabled {
            k.c.icon_faint
        } else {
            k.c.icon_base
        }));
    let base = if disabled { base.opacity(0.45) } else { base };
    if disabled {
        base
    } else {
        k.interactive(base).on_press_tx(move |st: &mut LauncherState, tx| {
            on_press(st);
            tx.instant();
        })
    }
}

fn value_pill(val: String, disabled: bool, k: &Kit) -> El {
    row()
        .h(24.0)
        .min_w(38.0)
        .px(8.0)
        .radius(k.radius.sm)
        .center()
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_muted)
        .child(
            text(val)
                .font(TextStyle {
                    size: 12.0,
                    weight: 600.0,
                    line_height: 14.0,
                    ..k.ty.mono
                })
                .color(if disabled {
                    k.c.text_faint
                } else {
                    k.c.text_base
                }),
        )
}

fn title_case_key(key: &str) -> String {
    key.split('_')
        .filter(|p| !p.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn summarize_collection(val: &OptionValue) -> (usize, String) {
    match val {
        OptionValue::Set(items) | OptionValue::List(items) => {
            let count = items.len();
            if count == 0 {
                (0, String::new())
            } else if count <= 3 {
                (count, items.join(", "))
            } else {
                (count, format!("{}, +{} more", items[..2].join(", "), count - 2))
            }
        }
        OptionValue::Counter(map) => {
            let count = map.len();
            if count == 0 {
                (0, String::new())
            } else {
                let parts: Vec<String> = map
                    .iter()
                    .take(2)
                    .map(|(k, v)| format!("{k} ×{v}"))
                    .collect();
                if count <= 2 {
                    (count, parts.join(", "))
                } else {
                    (count, format!("{}, +{} more", parts.join(", "), count - 2))
                }
            }
        }
        _ => (0, String::new()),
    }
}

fn clean_doc_text(doc: &str) -> String {
    let lines: Vec<&str> = doc
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let joined = lines.join(" ");
    joined.replace("``", "`").replace("**", "")
}

// ── Weighted Options Editor Modal ────────────────────────────────────────────

pub fn build_weights_editor_modal(
    s: &LauncherState,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) {
    let Some(ref we) = s.weights_editor else {
        return;
    };

    let total = we.total_weight();
    let active_count = we.entries.values().filter(|&&w| w > 0).count();

    let mut body = col()
        .w_full()
        .px(16.0)
        .pb(16.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    row()
                        .h(20.0)
                        .px(7.0)
                        .radius(4.0)
                        .center()
                        .fill(ap.badge_adjuster_bg)
                        .child(
                            text(format!("Total weight: {total}"))
                                .font(k.ty.small_medium)
                                .color(ap.badge_adjuster_fg),
                        ),
                )
                .child(
                    text(format!("{active_count} active choice(s)"))
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                )
                .child(spacer())
                .child(
                    Button::new("Equalize")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(|st: &mut LauncherState| {
                            st.weights_equalize();
                        })
                        .build(k)
                        .key("weights-equalize-btn")
                        .cursor(Cursor::Pointer),
                )
                .child(
                    Button::new("Clear 0s")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(|st: &mut LauncherState| {
                            st.weights_clear_zeros();
                        })
                        .build(k)
                        .key("weights-clear-zeros-btn")
                        .cursor(Cursor::Pointer),
                ),
        );

    if we.allow_custom_key {
        let add_bar = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                el().grow(1.0).min_w(0.0).child(
                    TextInput::new(&we.custom_input)
                        .label("Add weighted key")
                        .placeholder("Add value or key (e.g. 25, random-low)…")
                        .width(None)
                        .on_edit(|st: &mut LauncherState| {
                            &mut st
                                .weights_editor
                                .as_mut()
                                .expect("weights editor open")
                                .custom_input
                        })
                        .on_submit(|st: &mut LauncherState, tx| {
                            st.weights_add_key(None);
                            tx.instant();
                        })
                        .build(k)
                        .key("weights-custom-input"),
                ),
            )
            .child(
                Button::new("Add")
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Regular)
                    .icon(&ICON_PLUS)
                    .on_press_tx(|st: &mut LauncherState, tx| {
                        st.weights_add_key(None);
                        tx.instant();
                    })
                    .build(k)
                    .key("weights-add-btn")
                    .cursor(Cursor::Pointer),
            );
        body = body.child(add_bar);
    }

    if let Some(ref err) = we.validation_error {
        body = body.child(
            row()
                .key("weights-validation-error")
                .w_full()
                .px(10.0)
                .py(6.0)
                .gap(6.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(k.c.danger.bg)
                .border(1.0, k.c.danger.border)
                .child(icon(&ICON_ALERT, 13.0).color(k.c.danger.fg))
                .child(text(err.clone()).font(k.ty.small_medium).color(k.c.danger.fg)),
        );
    }

    // Quick-add pills for keys not yet present in `we.entries`
    let missing_quick: Vec<(String, String)> = we
        .quick_keys
        .iter()
        .filter(|(k_str, _)| !we.entries.contains_key(k_str))
        .cloned()
        .collect();
    if !missing_quick.is_empty() {
        let mut chips = row().w_full().gap(5.0).flex_wrap();
        for (idx, (k_str, lbl)) in missing_quick.into_iter().take(8).enumerate() {
            let key_add = k_str.clone();
            let chip = k
                .interactive(
                    row()
                        .key(format!("weights-quick-{idx}"))
                        .role("button")
                        .label(format!("Add {lbl}"))
                        .focusable(true)
                        .cursor(Cursor::Pointer)
                        .h(24.0)
                        .px(8.0)
                        .gap(4.0)
                        .radius(5.0)
                        .center_y()
                        .fill(k.c.layer_02)
                        .border(1.0, k.c.border_muted)
                        .child(icon(&ICON_PLUS, 11.0).color(k.c.icon_accent))
                        .child(text(lbl).font(k.ty.small).color(k.c.text_base)),
                )
                .on_press_tx(move |st: &mut LauncherState, tx| {
                    st.weights_add_key(Some(key_add.clone()));
                    tx.instant();
                });
            chips = chips.child(chip);
        }
        body = body.child(chips);
    }

    // Weight rows
    let mut rows_col = col().w_full().gap(6.0);
    if we.entries.is_empty() {
        rows_col = rows_col.child(
            el().w_full()
                .py(20.0)
                .center()
                .child(
                    text("No weighted entries yet. Add a value above.")
                        .font(k.ty.small)
                        .color(k.c.text_faint),
                ),
        );
    } else {
        for (idx, (key, &weight)) in we.entries.iter().enumerate() {
            let pct = if total > 0 {
                (weight as f64 / total as f64) * 100.0
            } else {
                0.0
            };
            let display_label = we.label_for(key);
            let k_slider = key.clone();
            let k_dec = key.clone();
            let k_inc = key.clone();
            let k_rem = key.clone();
            let slider_max = (weight.max(100) as f32).min(1000.0);

            let mut entry_row = row()
                .key(format!("weights-row-{idx}"))
                .w_full()
                .px(10.0)
                .py(7.0)
                .gap(8.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(k.c.bg_base)
                .border(
                    1.0,
                    if weight > 0 {
                        ap.badge_adjuster_fg.alpha(0.35)
                    } else {
                        k.c.border_muted
                    },
                )
                .child(
                    col()
                        .w(140.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            text(display_label)
                                .font(if weight > 0 {
                                    k.ty.small_medium
                                } else {
                                    k.ty.small
                                })
                                .color(if weight > 0 {
                                    k.c.text_base
                                } else {
                                    k.c.text_muted
                                })
                                .truncate(),
                        )
                        .child(
                            text(format!("{pct:.1}%"))
                                .font(TextStyle {
                                    size: 10.5,
                                    weight: 600.0,
                                    line_height: 12.0,
                                    ..k.ty.mono
                                })
                                .color(if weight > 0 {
                                    ap.badge_adjuster_fg
                                } else {
                                    k.c.text_faint
                                }),
                        ),
                )
                .child(
                    Slider::new(format!("weights-slider-{idx}"), weight as f32)
                        .range(0.0..=slider_max)
                        .step(1.0)
                        .label(format!("Weight for {key}"))
                        .hide_label()
                        .value_text(weight.to_string())
                        .width(150.0)
                        .on_change(move |st: &mut LauncherState, v, _| {
                            st.weights_set(&k_slider, v.round().max(0.0) as u64);
                        })
                        .build(k),
                )
                .child(stepper_btn(
                    format!("weights-dec-{idx}"),
                    &ICON_MINUS,
                    "Decrease weight by 5",
                    weight == 0,
                    k,
                    move |st| st.weights_adjust(&k_dec, -5),
                ))
                .child(value_pill(weight.to_string(), weight == 0, k))
                .child(stepper_btn(
                    format!("weights-inc-{idx}"),
                    &ICON_PLUS,
                    "Increase weight by 5",
                    weight >= 1000,
                    k,
                    move |st| st.weights_adjust(&k_inc, 5),
                ));

            if we.allow_custom_key {
                entry_row = entry_row.child(
                    Button::new("Remove")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(move |st: &mut LauncherState| {
                            st.weights_remove_key(&k_rem);
                        })
                        .build(k)
                        .key(format!("weights-rm-{idx}"))
                        .cursor(Cursor::Pointer),
                );
            }

            rows_col = rows_col.child(entry_row);
        }
    }

    let scroll = el()
        .key("weights-items-scroll")
        .w_full()
        .h(260.0)
        .scroll(ScrollSpec::default())
        .child(rows_col);

    body = body.child(scroll);

    let footer = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            Button::new("Use Single Value")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .on_press_tx(|st: &mut LauncherState, tx| {
                    st.weights_convert_to_single(tx);
                })
                .build(k)
                .key("weights-single-btn")
                .cursor(Cursor::Pointer),
        )
        .child(spacer())
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Regular)
                .on_press(|st: &mut LauncherState| {
                    st.weights_cancel();
                })
                .build(k)
                .key("weights-cancel-btn")
                .cursor(Cursor::Pointer),
        )
        .child(
            Button::new("Apply Weights")
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Regular)
                .disabled(total == 0)
                .on_press(|st: &mut LauncherState| {
                    st.weights_apply();
                })
                .build(k)
                .key("weights-apply-btn")
                .cursor(Cursor::Pointer),
        );

    body = body.child(footer);

    let subtitle = if we.doc.is_empty() {
        format!("Configure weighted odds for {}.", we.option_name)
    } else {
        clean_doc_text(&we.doc)
    };

    Dialog::new("weights-editor-modal", format!("Weights — {}", we.display_name))
        .open(true)
        .description(subtitle)
        .width(600.0)
        .fit()
        .on_close(|st: &mut LauncherState| {
            st.weights_cancel();
        })
        .child(body)
        .build(k, layer);
}

// ── Pre-submit YAML Validation Modal ─────────────────────────────────────────

pub fn build_yaml_validation_modal(
    s: &LauncherState,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) {
    let val = &s.yaml_validation;
    let error_count = val
        .issues
        .iter()
        .filter(|i| i.severity == ValidationSeverity::Error)
        .count();
    let warn_count = val
        .issues
        .iter()
        .filter(|i| i.severity == ValidationSeverity::Warning)
        .count();

    let mut body = col().w_full().px(16.0).pb(16.0).gap(12.0);

    // Static validation summary banner
    let static_banner = if error_count == 0 && warn_count == 0 {
        row()
            .key("val-static-ok")
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(8.0)
            .center_y()
            .radius(k.radius.md)
            .fill(ap.badge_tool_bg)
            .border(1.0, ap.badge_tool_fg.alpha(0.35))
            .child(icon(&ICON_CHECK_CIRCLE, 16.0).color(ap.badge_tool_fg))
            .child(
                text("Static checks passed — no errors or warnings found.")
                    .font(k.ty.ui_medium)
                    .color(ap.badge_tool_fg),
            )
    } else {
        let summary_text = format!(
            "Static checks found {error_count} error(s) and {warn_count} warning(s)."
        );
        let is_err = error_count > 0;
        row()
            .key("val-static-issues")
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(8.0)
            .center_y()
            .radius(k.radius.md)
            .fill(if is_err { k.c.danger.bg } else { k.c.warning.bg })
            .border(
                1.0,
                if is_err {
                    k.c.danger.border
                } else {
                    k.c.warning.border
                },
            )
            .child(icon(&ICON_ALERT, 16.0).color(if is_err {
                k.c.danger.fg
            } else {
                k.c.warning.fg
            }))
            .child(
                text(summary_text)
                    .font(k.ty.ui_medium)
                    .color(if is_err {
                        k.c.danger.fg
                    } else {
                        k.c.warning.fg
                    }),
            )
    };
    body = body.child(static_banner);

    if !val.issues.is_empty() {
        let mut issues_col = col().w_full().gap(6.0);
        for (idx, issue) in val.issues.iter().enumerate() {
            let is_err = issue.severity == ValidationSeverity::Error;
            let badge_fg = if is_err {
                k.c.danger.fg
            } else {
                k.c.warning.fg
            };
            let mut r = row()
                .key(format!("val-issue-{idx}"))
                .w_full()
                .px(10.0)
                .py(7.0)
                .gap(8.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(k.c.bg_base)
                .border(1.0, k.c.border_muted)
                .child(
                    text(if is_err { "ERROR" } else { "WARN" })
                        .font(TextStyle {
                            size: 10.0,
                            weight: 700.0,
                            line_height: 12.0,
                            ..k.ty.mono
                        })
                        .color(badge_fg),
                );
            if let Some(ref opt_name) = issue.option {
                r = r.child(
                    text(format!("{opt_name}:"))
                        .font(k.ty.small_medium)
                        .color(k.c.text_base),
                );
            }
            r = r.child(
                text(issue.message.clone())
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
                    .grow(1.0),
            );
            issues_col = issues_col.child(r);
        }
        body = body.child(
            el().key("val-issues-scroll")
                .w_full()
                .max_h(150.0)
                .scroll(ScrollSpec::default())
                .child(issues_col),
        );
    }

    body = body.child(Divider::horizontal().build(k));

    // Live Archipelago Generate dry-run section
    let mut roll_header = row()
        .w_full()
        .min_h(44.0)
        .center_y()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Live Test Roll (Archipelago Generate)")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(
                    text("Runs Generate --skip_output on a temp copy to verify it rolls cleanly.")
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        );

    if val.roll_running {
        roll_header = roll_header.child(
            row()
                .gap(6.0)
                .center_y()
                .child(Loader::new().size(14.0).build(k))
                .child(
                    text("Rolling…")
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                ),
        );
    } else {
        roll_header = roll_header.child(
            Button::new("Test Roll")
                .variant(ButtonVariant::Submit)
                .control_size(ControlSize::Small)
                .icon(&ICON_PLAY)
                .disabled(error_count > 0)
                .on_press_tx(|st: &mut LauncherState, tx| {
                    st.start_yaml_test_roll(tx);
                })
                .build(k)
                .key("val-test-roll-btn")
                .cursor(Cursor::Pointer),
        );
    }
    body = body.child(roll_header);

    if let Some(ref res) = val.roll_result {
        let log_copy = res.log.clone();
        let res_banner = row()
            .key("val-roll-result")
            .w_full()
            .px(10.0)
            .py(8.0)
            .gap(8.0)
            .center_y()
            .radius(k.radius.sm)
            .fill(if res.success {
                ap.badge_tool_bg
            } else {
                k.c.danger.bg
            })
            .border(
                1.0,
                if res.success {
                    ap.badge_tool_fg.alpha(0.35)
                } else {
                    k.c.danger.border
                },
            )
            .child(icon(
                if res.success {
                    &ICON_CHECK_CIRCLE
                } else {
                    &ICON_ALERT
                },
                14.0,
            )
            .color(if res.success {
                ap.badge_tool_fg
            } else {
                k.c.danger.fg
            }))
            .child(
                text(res.summary.clone())
                    .font(k.ty.small_medium)
                    .color(if res.success {
                        ap.badge_tool_fg
                    } else {
                        k.c.danger.fg
                    })
                    .wrap()
                    .grow(1.0),
            )
            .child(
                Button::new("Copy Log")
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Small)
                    .icon(k.glyph.copy)
                    .on_press_tx(move |st: &mut LauncherState, tx| {
                        tx.copy(log_copy.clone());
                        st.push_toast(
                            ToastKind::Info,
                            "Validation log copied",
                            None,
                            tx,
                        );
                    })
                    .build(k)
                    .key("val-copy-log-btn")
                    .cursor(Cursor::Pointer),
            );
        body = body.child(res_banner);

        if !res.log.is_empty() {
            body = body.child(
                el().key("val-roll-log")
                    .w_full()
                    .h(140.0)
                    .padding(10.0)
                    .radius(k.radius.sm)
                    .fill(k.c.bg_base)
                    .border(1.0, k.c.border_muted)
                    .scroll(ScrollSpec::default())
                    .child(
                        text(res.log.clone())
                            .font(TextStyle {
                                size: 11.0,
                                line_height: 15.0,
                                ..k.ty.mono
                            })
                            .color(k.c.text_muted)
                            .wrap()
                            .w_full(),
                    ),
            );
        }
    }

    let footer = row()
        .w_full()
        .pt(6.0)
        .min_h(36.0)
        .center_y()
        .child(spacer())
        .child(
            Button::new("Close")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Regular)
                .on_press(|st: &mut LauncherState| {
                    st.close_yaml_validation();
                })
                .build(k)
                .key("val-close-btn")
                .cursor(Cursor::Pointer),
        );

    body = body.child(footer);

    Dialog::new("yaml-validation-modal", "Validate Player YAML")
        .open(true)
        .description("Check your options for mistakes before submitting to a multiworld host.")
        .width(580.0)
        .fit()
        .on_close(|st: &mut LauncherState| {
            st.close_yaml_validation();
        })
        .child(body)
        .build(k, layer);
}
