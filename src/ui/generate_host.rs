//! Native Generate & Host multiworld workspace: select Player YAMLs, configure seed/spoiler/race,
//! watch live Generate output, and host generated `.zip` archives locally.

use rune::{Color, Cursor, El, ScrollSpec, TextStyle, col, el, icon, row, spacer, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Divider, Kit, Loader, Placement, Select, SelectAppearance,
    Switch, TextInput,
};

use crate::ap::file_display_name;
use crate::ap::generate::format_bytes;
use crate::ui::state::{LauncherState, ToastKind};
use crate::ui::theme::{
    ApColors, ICON_ALERT, ICON_CHECK_CIRCLE, ICON_FILE_YAML, ICON_FOLDER, ICON_OPTIONS_EDITOR,
    ICON_PLAY, ICON_REFRESH, ICON_SERVER, ICON_STOP,
};

const SPOILER_LABELS: [&str; 4] = [
    "0 — None",
    "1 — Settings Only",
    "2 — Playthrough",
    "3 — Full",
];

pub fn build_generate_host_view(
    s: &LauncherState,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) -> El {
    let left_panel = build_files_panel(s, k, ap);
    let right_panel = build_runner_panel(s, k, ap, layer);

    row()
        .key("generate-host-shell")
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(left_panel)
        .child(right_panel)
}

fn build_files_panel(s: &LauncherState, k: &Kit, ap: &ApColors) -> El {
    let gh = &s.generate_host;
    let total_yamls = gh.player_yamls.len();
    let selected_count = gh
        .player_yamls
        .iter()
        .filter(|p| gh.selected_yamls.contains(*p))
        .count();

    let header = row()
        .w_full()
        .px(12.0)
        .pt(14.0)
        .pb(8.0)
        .gap(6.0)
        .center_y()
        .child(
            text(format!("Players ({selected_count}/{total_yamls})"))
                .font(TextStyle {
                    size: 13.0,
                    weight: 600.0,
                    line_height: 16.0,
                    ..k.ty.ui_medium
                })
                .color(k.c.text_base)
                .grow(1.0),
        )
        .child(
            Button::new("Refresh")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .icon(&ICON_REFRESH)
                .on_press(|st: &mut LauncherState| {
                    st.refresh_generate_host_files();
                })
                .build(k)
                .key("gh-refresh-btn")
                .cursor(Cursor::Pointer),
        );

    let select_bar = row()
        .w_full()
        .px(12.0)
        .pb(8.0)
        .gap(6.0)
        .center_y()
        .child(
            Button::new("All")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|st: &mut LauncherState| {
                    st.select_all_generate_yamls();
                })
                .build(k)
                .key("gh-select-all-btn")
                .cursor(Cursor::Pointer),
        )
        .child(
            Button::new("None")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .on_press(|st: &mut LauncherState| {
                    st.clear_generate_yamls();
                })
                .build(k)
                .key("gh-select-none-btn")
                .cursor(Cursor::Pointer),
        )
        .child(spacer())
        .child(
            Button::new("Folder")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .icon(&ICON_FOLDER)
                .on_press_tx(|st: &mut LauncherState, tx| {
                    st.open_players_folder(tx);
                })
                .build(k)
                .key("gh-open-players-btn")
                .cursor(Cursor::Pointer),
        );

    let mut yaml_list = col().w_full().px(8.0).pb(10.0).gap(3.0);
    if gh.player_yamls.is_empty() {
        yaml_list = yaml_list.child(
            col()
                .w_full()
                .px(10.0)
                .py(18.0)
                .gap(8.0)
                .center()
                .child(
                    text("No .yaml files in Players/")
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                )
                .child(
                    Button::new("Open Options Editor")
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Small)
                        .icon(&ICON_OPTIONS_EDITOR)
                        .on_press_tx(|st: &mut LauncherState, tx| {
                            st.open_options_editor(None, tx);
                        })
                        .build(k)
                        .key("gh-empty-open-editor")
                        .cursor(Cursor::Pointer),
                ),
        );
    } else {
        for (idx, path) in gh.player_yamls.iter().enumerate() {
            let checked = gh.selected_yamls.contains(path);
            let name = file_display_name(path);
            let path_toggle = path.clone();
            let path_edit = path.clone();

            let check_box = el()
                .size(16.0, 16.0)
                .radius(4.0)
                .center()
                .fill(if checked {
                    k.c.bg_accent
                } else {
                    Color::TRANSPARENT
                })
                .border(
                    1.2,
                    if checked {
                        k.c.bg_accent
                    } else {
                        k.c.border_strong
                    },
                )
                .child(if checked {
                    text("✓")
                        .font(TextStyle {
                            size: 10.5,
                            weight: 700.0,
                            line_height: 11.0,
                            ..k.ty.small_medium
                        })
                        .color(Color::WHITE)
                } else {
                    el().size(0.0, 0.0)
                });

            let item = row()
                .key(format!("gh-yaml-{idx}"))
                .w_full()
                .h(34.0)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(if checked {
                    ap.active_nav_bg.alpha(0.55)
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    k.interactive(
                        row()
                            .key(format!("gh-yaml-toggle-{idx}"))
                            .role("checkbox")
                            .label(format!("Include {name}"))
                            .checked(checked)
                            .focusable(true)
                            .cursor(Cursor::Pointer)
                            .grow(1.0)
                            .min_w(0.0)
                            .h_full()
                            .gap(8.0)
                            .center_y()
                            .child(check_box)
                            .child(icon(&ICON_FILE_YAML, 13.0).color(if checked {
                                ap.active_nav_fg
                            } else {
                                k.c.icon_muted
                            }))
                            .child(
                                text(name)
                                    .font(if checked {
                                        k.ty.small_medium
                                    } else {
                                        k.ty.small
                                    })
                                    .color(k.c.text_base)
                                    .truncate()
                                    .grow(1.0),
                            ),
                    )
                    .on_press(move |st: &mut LauncherState| {
                        st.toggle_generate_yaml(&path_toggle);
                    }),
                )
                .child(
                    Button::new("Edit")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press_tx(move |st: &mut LauncherState, tx| {
                            st.open_options_editor(Some(path_edit.clone()), tx);
                        })
                        .build(k)
                        .key(format!("gh-yaml-edit-{idx}"))
                        .cursor(Cursor::Pointer),
                );
            yaml_list = yaml_list.child(item);
        }
    }

    // Recent generated output archives section
    let output_header = row()
        .w_full()
        .px(12.0)
        .pt(10.0)
        .pb(6.0)
        .gap(6.0)
        .center_y()
        .child(
            text(format!("Output Archives ({})", gh.output_zips.len()))
                .font(TextStyle {
                    size: 12.0,
                    weight: 600.0,
                    line_height: 15.0,
                    ..k.ty.small_medium
                })
                .color(k.c.text_muted)
                .grow(1.0),
        )
        .child(
            Button::new("Open")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .icon(&ICON_FOLDER)
                .on_press_tx(|st: &mut LauncherState, tx| {
                    st.open_output_folder(tx);
                })
                .build(k)
                .key("gh-open-output-side-btn")
                .cursor(Cursor::Pointer),
        );

    let mut zips_list = col().w_full().px(8.0).pb(10.0).gap(4.0);
    if gh.output_zips.is_empty() {
        zips_list = zips_list.child(
            el().w_full().px(10.0).py(12.0).child(
                text("No generated .zip archives yet.")
                    .font(k.ty.small)
                    .color(k.c.text_faint),
            ),
        );
    } else {
        for (idx, zip) in gh.output_zips.iter().take(12).enumerate() {
            let zip_path = zip.path.clone();
            let row_el = row()
                .key(format!("gh-zip-{idx}"))
                .w_full()
                .px(8.0)
                .py(6.0)
                .gap(6.0)
                .center_y()
                .radius(k.radius.sm)
                .fill(k.c.bg_base)
                .border(1.0, k.c.border_muted)
                .child(
                    col()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            text(zip.file_name.clone())
                                .font(k.ty.small_medium)
                                .color(k.c.text_base)
                                .truncate(),
                        )
                        .child(
                            text(format_bytes(zip.size_bytes))
                                .font(TextStyle {
                                    size: 10.5,
                                    line_height: 12.0,
                                    ..k.ty.mono
                                })
                                .color(k.c.text_faint),
                        ),
                )
                .child(
                    Button::new("Host")
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Small)
                        .icon(&ICON_SERVER)
                        .on_press_tx(move |st: &mut LauncherState, tx| {
                            st.host_zip_locally(zip_path.clone(), tx);
                        })
                        .build(k)
                        .key(format!("gh-zip-host-{idx}"))
                        .cursor(Cursor::Pointer),
                );
            zips_list = zips_list.child(row_el);
        }
    }

    col()
        .key("gh-files-panel")
        .w(276.0)
        .h_full()
        .min_h(0.0)
        .fill(ap.sidebar_bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_muted)
        .child(header)
        .child(select_bar)
        .child(
            el().key("gh-yamls-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(yaml_list),
        )
        .child(Divider::horizontal().build(k))
        .child(output_header)
        .child(
            el().key("gh-zips-scroll")
                .w_full()
                .h(210.0)
                .scroll(ScrollSpec::default())
                .child(zips_list),
        )
}

fn build_runner_panel(
    s: &LauncherState,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) -> El {
    let gh = &s.generate_host;
    let selected_count = gh
        .player_yamls
        .iter()
        .filter(|p| gh.selected_yamls.contains(*p))
        .count();

    let primary_action = if gh.running {
        Button::new("Cancel")
            .variant(ButtonVariant::Danger)
            .control_size(ControlSize::Regular)
            .icon(&ICON_STOP)
            .on_press(|st: &mut LauncherState| {
                st.cancel_generate();
            })
            .build(k)
            .key("gh-cancel-btn")
            .cursor(Cursor::Pointer)
    } else {
        Button::new("Generate Multiworld")
            .variant(ButtonVariant::Submit)
            .control_size(ControlSize::Regular)
            .icon(&ICON_PLAY)
            .disabled(selected_count == 0)
            .on_press_tx(|st: &mut LauncherState, tx| {
                st.start_generate(tx);
            })
            .build(k)
            .key("gh-generate-btn")
            .cursor(Cursor::Pointer)
    };

    let header = row()
        .key("gh-header")
        .w_full()
        .px(18.0)
        .py(14.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Generate & Host")
                        .font(TextStyle {
                            size: 16.0,
                            weight: 700.0,
                            line_height: 20.0,
                            ..k.ty.ui_medium
                        })
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(format!(
                        "{selected_count} YAML{} selected",
                        if selected_count == 1 { "" } else { "s" }
                    ))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate(),
                ),
        )
        .child(
            Button::new("Open Output")
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Regular)
                .icon(&ICON_FOLDER)
                .on_press_tx(|st: &mut LauncherState, tx| {
                    st.open_output_folder(tx);
                })
                .build(k)
                .key("gh-open-output-btn")
                .cursor(Cursor::Pointer),
        )
        .child(primary_action);

    // Settings card
    let spoiler_idx = (gh.spoiler as usize).min(SPOILER_LABELS.len() - 1);
    let spoiler_items: Vec<String> = SPOILER_LABELS.iter().map(|s| (*s).to_owned()).collect();
    let spoiler_select = Select::new("gh-spoiler-select", &spoiler_items)
        .label("Spoiler level")
        .appearance(SelectAppearance::Field)
        .width(175.0)
        .placement(Placement::BottomStart)
        .current(Some(SPOILER_LABELS[spoiler_idx]))
        .open(gh.spoiler_open)
        .disabled(gh.running)
        .on_toggle(|st: &mut LauncherState| {
            st.generate_host.spoiler_open = !st.generate_host.spoiler_open;
        })
        .on_close(|st: &mut LauncherState| {
            st.generate_host.spoiler_open = false;
        })
        .on_choose(|st: &mut LauncherState, chosen, _| {
            if let Some(pos) = SPOILER_LABELS.iter().position(|&lbl| lbl == chosen) {
                st.generate_host.spoiler = pos as u8;
            }
            st.generate_host.spoiler_open = false;
        })
        .build(k, layer);

    let settings_card = col()
        .key("gh-settings-card")
        .w_full()
        .padding(14.0)
        .gap(12.0)
        .radius(k.radius.lg)
        .fill(ap.card_bg)
        .border(1.0, ap.card_border)
        .child(
            row()
                .w_full()
                .gap(14.0)
                .center_y()
                .flex_wrap()
                .child(
                    col()
                        .gap(4.0)
                        .child(
                            text("Seed (optional)")
                                .font(k.ty.small_medium)
                                .color(k.c.text_muted),
                        )
                        .child(
                            TextInput::new(&gh.seed_edit)
                                .label("Seed")
                                .placeholder("Random seed")
                                .width(Some(190.0))
                                .disabled(gh.running)
                                .on_edit(|st: &mut LauncherState| &mut st.generate_host.seed_edit)
                                .build(k)
                                .key("gh-seed-input"),
                        ),
                )
                .child(
                    col()
                        .gap(4.0)
                        .child(
                            text("Spoiler Log")
                                .font(k.ty.small_medium)
                                .color(k.c.text_muted),
                        )
                        .child(spoiler_select),
                )
                .child(
                    row()
                        .pt(16.0)
                        .gap(16.0)
                        .center_y()
                        .child(
                            Switch::new(gh.race)
                                .label("Race mode")
                                .control_size(ControlSize::Small)
                                .disabled(gh.running)
                                .on_toggle(|st: &mut LauncherState| {
                                    st.generate_host.race = !st.generate_host.race;
                                })
                                .build(k)
                                .key("gh-race-switch")
                                .cursor(Cursor::Pointer),
                        )
                        .child(
                            Switch::new(gh.skip_prog_balancing)
                                .label("Skip prog. balancing")
                                .control_size(ControlSize::Small)
                                .disabled(gh.running)
                                .on_toggle(|st: &mut LauncherState| {
                                    st.generate_host.skip_prog_balancing =
                                        !st.generate_host.skip_prog_balancing;
                                })
                                .build(k)
                                .key("gh-skip-prog-switch")
                                .cursor(Cursor::Pointer),
                        ),
                ),
        );

    let mut content = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .child(settings_card);

    // Post-generation status banner
    if let Some(success) = gh.last_success {
        if success {
            let zip_opt = gh.last_output_zip.clone();
            let label = zip_opt
                .as_ref()
                .map(|p| format!("Generated {}", file_display_name(p)))
                .unwrap_or_else(|| "Multiworld generation completed!".to_owned());

            let mut banner = row()
                .key("gh-result-success")
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(10.0)
                .center_y()
                .radius(k.radius.md)
                .fill(ap.badge_tool_bg)
                .border(1.0, ap.badge_tool_fg.alpha(0.35))
                .child(icon(&ICON_CHECK_CIRCLE, 16.0).color(ap.badge_tool_fg))
                .child(
                    text(label)
                        .font(k.ty.ui_medium)
                        .color(ap.badge_tool_fg)
                        .grow(1.0)
                        .truncate(),
                );

            if let Some(zip_path) = zip_opt {
                banner = banner.child(
                    Button::new("Host Locally")
                        .variant(ButtonVariant::Submit)
                        .control_size(ControlSize::Small)
                        .icon(&ICON_SERVER)
                        .on_press_tx(move |st: &mut LauncherState, tx| {
                            st.host_zip_locally(zip_path.clone(), tx);
                        })
                        .build(k)
                        .key("gh-host-generated-btn")
                        .cursor(Cursor::Pointer),
                );
            }
            banner = banner.child(
                Button::new("Open Output Folder")
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .icon(&ICON_FOLDER)
                    .on_press_tx(|st: &mut LauncherState, tx| {
                        st.open_output_folder(tx);
                    })
                    .build(k)
                    .key("gh-result-open-folder-btn")
                    .cursor(Cursor::Pointer),
            );
            content = content.child(banner);
        } else {
            let err_msg = gh
                .last_error
                .clone()
                .unwrap_or_else(|| "Generation failed. Check the log below for details.".into());
            content = content.child(
                row()
                    .key("gh-result-error")
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(10.0)
                    .center_y()
                    .radius(k.radius.md)
                    .fill(k.c.danger.bg)
                    .border(1.0, k.c.danger.border)
                    .child(icon(&ICON_ALERT, 16.0).color(k.c.danger.fg))
                    .child(
                        text(err_msg)
                            .font(k.ty.ui_medium)
                            .color(k.c.danger.fg)
                            .wrap()
                            .grow(1.0),
                    ),
            );
        }
    }

    // Live output console
    let log_text = if gh.log_lines.is_empty() {
        "Generator output will stream here when you click Generate Multiworld.".to_owned()
    } else {
        gh.log_lines.join("\n")
    };
    let log_copy = log_text.clone();
    let has_logs = !gh.log_lines.is_empty();

    let mut log_header = row()
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_muted)
        .child(
            text("Generator Output")
                .font(k.ty.small_medium)
                .color(k.c.text_base),
        );
    if gh.running {
        log_header = log_header
            .child(Loader::new().size(13.0).build(k))
            .child(
                text("Running…")
                    .font(k.ty.small)
                    .color(ap.active_nav_fg),
            );
    }
    log_header = log_header
        .child(spacer())
        .child(
            Button::new("Copy Log")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .icon(k.glyph.copy)
                .disabled(!has_logs)
                .on_press_tx(move |st: &mut LauncherState, tx| {
                    tx.copy(log_copy.clone());
                    st.push_toast(ToastKind::Info, "Generator log copied", None, tx);
                })
                .build(k)
                .key("gh-copy-log-btn")
                .cursor(Cursor::Pointer),
        )
        .child(
            Button::new("Clear")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .disabled(!has_logs || gh.running)
                .on_press(|st: &mut LauncherState| {
                    st.generate_host.log_lines.clear();
                    st.generate_host.last_success = None;
                    st.generate_host.last_error = None;
                    st.generate_host.last_output_zip = None;
                })
                .build(k)
                .key("gh-clear-log-btn")
                .cursor(Cursor::Pointer),
        );

    let console_card = col()
        .key("gh-console-card")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .radius(k.radius.lg)
        .fill(ap.card_bg)
        .border(1.0, ap.card_border)
        .child(log_header)
        .child(
            el().key("gh-log-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .padding(12.0)
                .scroll(ScrollSpec::stick_bottom())
                .child(
                    text(log_text)
                        .font(TextStyle {
                            size: 11.5,
                            line_height: 16.5,
                            ..k.ty.mono
                        })
                        .color(if has_logs {
                            k.c.text_base
                        } else {
                            k.c.text_faint
                        })
                        .wrap()
                        .w_full(),
                ),
        );

    content = content.child(console_card);

    col()
        .key("gh-runner-panel")
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(header)
        .child(content)
}
