//! Modals: Failed World Loads, Connect to Multiworld (`archipelago://`), and Installations & Updates.

use rune::{Color, Cursor, El, ScrollSpec, SurfaceFit, TextStyle, col, el, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Kit, Switch};

use crate::ui::state::{LauncherState, ModalKind, SyncStatus, ToastKind, component_slug};
use crate::ui::theme::{ApColors, ICON_ALERT, ICON_EXTERNAL, ICON_LAYERS, ICON_PIN, ICON_REFRESH};

pub fn build_modals(s: &LauncherState, k: &Kit, ap: &ApColors, layer: &mut Vec<El>) {
    match &s.open_modal {
        Some(ModalKind::FailedWorldLoads) => build_failed_worlds_modal(s, k, layer),
        Some(ModalKind::UriChooser(res)) => build_uri_chooser_modal(s, res, k, ap, layer),
        Some(ModalKind::InstallManager) => build_install_manager_modal(s, k, ap, layer),
        Some(ModalKind::OptionCollectionEditor) => {
            crate::ui::options_editor::build_collection_editor_modal(s, k, ap, layer);
        }
        Some(ModalKind::OptionWeightsEditor) => {
            crate::ui::options_editor::build_weights_editor_modal(s, k, ap, layer);
        }
        Some(ModalKind::YamlValidation) => {
            crate::ui::options_editor::build_yaml_validation_modal(s, k, ap, layer);
        }
        None => {}
    }
}

fn build_failed_worlds_modal(s: &LauncherState, k: &Kit, layer: &mut Vec<El>) {
    let mut rows = col().w_full().gap(8.0).px(16.0).pb(16.0);

    for (world, traceback) in &s.failed_world_loads {
        let slug = component_slug(world);
        let tb_copy = traceback.clone();
        let world_label = world.clone();
        let summary = first_error_line(traceback);

        let entry = k
            .interactive(
                col()
                    .key(format!("failed-world-{slug}"))
                    .role("button")
                    .label(format!("Copy traceback for {world}"))
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .padding(12.0)
                    .gap(6.0)
                    .radius(k.radius.md)
                    .fill(k.c.bg_base)
                    .border(1.0, k.c.danger.border)
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(8.0)
                            .child(icon(&ICON_ALERT, 15.0).color(k.c.danger.fg))
                            .child(
                                text(world.clone())
                                    .font(TextStyle { size: 13.5, weight: 600.0, line_height: 18.0, ..k.ty.ui_medium })
                                    .color(k.c.text_base)
                                    .grow(1.0)
                                    .truncate(),
                            )
                            .child(
                                row()
                                    .gap(4.0)
                                    .center_y()
                                    .px(7.0)
                                    .h(22.0)
                                    .radius(5.0)
                                    .fill(k.c.layer_02)
                                    .child(icon(k.glyph.copy, 12.0).color(k.c.icon_muted))
                                    .child(
                                        text("Copy traceback")
                                            .font(k.ty.small_medium)
                                            .color(k.c.text_muted),
                                    ),
                            ),
                    )
                    .child(
                        text(summary)
                            .font(TextStyle { size: 11.5, line_height: 16.0, ..k.ty.mono })
                            .color(k.c.text_muted)
                            .wrap()
                            .w_full(),
                    ),
            )
            .on_press_tx(move |st: &mut LauncherState, tx| {
                tx.copy(tb_copy.clone());
                st.push_toast(
                    ToastKind::Success,
                    "Copied to clipboard.",
                    Some(format!("Traceback for {world_label}")),
                    tx,
                );
            });

        rows = rows.child(entry);
    }

    let list_scroll = k.scroll_bar(
        col()
            .key("failed-worlds-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .child(rows),
    );

    Dialog::new("failed-worlds", "Failed World Loads")
        .description(format!(
            "{} world{} failed to load during Archipelago indexing. Click an entry to copy its full traceback.",
            s.failed_world_loads.len(),
            if s.failed_world_loads.len() == 1 { "" } else { "s" }
        ))
        .open(true)
        .width(560.0)
        .on_close(|st: &mut LauncherState| st.open_modal = None)
        .child(list_scroll)
        .build(k, layer);
}

fn build_uri_chooser_modal(
    s: &LauncherState,
    res: &crate::ap::uri::UriResolution,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) {
    let options = res.all_options();

    // Parsed URI metadata summary bar
    let host_port = match (&res.uri.host, res.uri.port) {
        (Some(h), Some(p)) => format!("{h}:{p}"),
        (Some(h), None) => h.clone(),
        _ => "Unknown server".into(),
    };
    let mut meta_items = row().gap(8.0).flex_wrap().center_y();
    if let Some(ref game) = res.uri.game {
        meta_items = meta_items.child(uri_chip("Game", game, ap.badge_client_bg, ap.badge_client_fg, k));
    }
    meta_items = meta_items.child(uri_chip("Server", &host_port, k.c.layer_02, k.c.text_base, k));
    if let Some(ref slot) = res.uri.slot {
        meta_items = meta_items.child(uri_chip("Slot", slot, k.c.layer_02, k.c.text_base, k));
    }

    let mut body = col()
        .w_full()
        .px(16.0)
        .pb(16.0)
        .gap(12.0)
        .child(
            col()
                .w_full()
                .padding(10.0)
                .radius(k.radius.md)
                .fill(k.c.bg_base)
                .border(1.0, k.c.border_muted)
                .child(meta_items),
        );

    let mut choices = col().w_full().gap(8.0);
    for comp in options {
        let slug = component_slug(&comp.display_name);
        let name = comp.display_name.clone();
        let raw_uri = res.uri.raw.clone();

        let icon_el = if let Some(img) = s.icon_for_component(&comp) {
            el().size(28.0, 28.0)
                .radius(6.0)
                .fill(k.c.layer_02)
                .center()
                .child(el().size(20.0, 20.0).pixels_fit(img.pixels(), SurfaceFit::Fit))
        } else {
            el().size(28.0, 28.0)
                .radius(6.0)
                .fill(ap.badge_client_bg)
                .center()
                .child(text("A").font(k.ty.ui_medium).color(ap.badge_client_fg))
        };

        let is_game_client = comp.supports_uri;
        let btn = k
            .interactive(
                row()
                    .key(format!("uri-choice-{slug}"))
                    .role("button")
                    .label(format!("Connect with {}", comp.display_name))
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .gap(12.0)
                    .center_y()
                    .radius(k.radius.md)
                    .fill(if is_game_client { ap.active_nav_bg } else { k.c.bg_base })
                    .border(
                        1.0,
                        if is_game_client {
                            k.c.bg_accent.alpha(0.45)
                        } else {
                            k.c.border_base
                        },
                    )
                    .child(icon_el)
                    .child(
                        col()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(comp.display_name.clone())
                                    .font(k.ty.ui_medium)
                                    .color(k.c.text_base)
                                    .truncate(),
                            )
                            .child(
                                text(if !comp.description.is_empty() {
                                    comp.description.clone()
                                } else {
                                    "Launch client and connect to room".into()
                                })
                                .font(k.ty.small)
                                .color(k.c.text_muted)
                                .truncate(),
                            ),
                    )
                    .child(icon(&ICON_EXTERNAL, 14.0).color(k.c.icon_muted)),
            )
            .on_press_tx(move |st: &mut LauncherState, tx| {
                st.open_modal = None;
                st.activate_component(&name, std::slice::from_ref(&raw_uri), tx);
                if st.exit_after_uri_launch && !st.disable_process_spawn {
                    tx.quit();
                }
            });

        choices = choices.child(btn);
    }

    body = body.child(choices);

    Dialog::new("uri-chooser", "Connect to Multiworld")
        .description("Select client to open and connect with.")
        .open(true)
        .width(480.0)
        .fit()
        .on_close(|st: &mut LauncherState| st.open_modal = None)
        .child(body)
        .build(k, layer);
}

fn build_install_manager_modal(
    s: &LauncherState,
    k: &Kit,
    ap: &ApColors,
    layer: &mut Vec<El>,
) {
    let active_root = s.ap_install.as_ref().map(|i| i.root.clone());
    let pinned = s.config.pinned_ap_path.is_some();

    let status_text = match &s.sync_status {
        SyncStatus::Idle => format!("Cached ({} components)", s.components.len()),
        SyncStatus::ColdLoading => "Initial indexing in progress…".into(),
        SyncStatus::BackgroundSyncing => "Syncing Archipelago in background…".into(),
        SyncStatus::Error(e) => format!("Sync error: {e}"),
    };

    let active_card = if let Some(ref inst) = s.ap_install {
        col()
            .w_full()
            .padding(12.0)
            .gap(6.0)
            .radius(k.radius.md)
            .fill(k.c.bg_base)
            .border(1.0, k.c.border_base)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(8.0)
                    .child(icon(&ICON_LAYERS, 15.0).color(k.c.icon_accent))
                    .child(
                        text(format!("Archipelago {} · {}", inst.version, inst.mode.label()))
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base),
                    )
                    .child(spacer())
                    .child(
                        Button::new(if pinned { "Unpin" } else { "Pin version" })
                            .variant(ButtonVariant::Outline)
                            .control_size(ControlSize::Small)
                            .icon(&ICON_PIN)
                            .on_press(|st: &mut LauncherState| {
                                if st.config.pinned_ap_path.is_some() {
                                    st.config.pinned_ap_path = None;
                                } else if let Some(ref cur) = st.ap_install {
                                    st.config.pinned_ap_path = Some(cur.root.clone());
                                }
                                st.persist_user_prefs();
                            })
                            .build(k)
                            .key("install-pin-btn"),
                    ),
            )
            .child(
                text(format!("Install: {}", inst.root.display()))
                    .font(k.ty.mono)
                    .color(k.c.text_muted)
                    .truncate(),
            )
            .child(
                text(format!("User data: {}", inst.user_path.display()))
                    .font(k.ty.mono)
                    .color(k.c.text_faint)
                    .truncate(),
            )
            .child(
                text(status_text)
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            )
    } else {
        col()
            .w_full()
            .padding(12.0)
            .radius(k.radius.md)
            .fill(k.c.bg_base)
            .border(1.0, k.c.border_base)
            .child(
                text("No active Archipelago installation detected.")
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            )
    };

    let auto_switch_row = row()
        .w_full()
        .center_y()
        .gap(10.0)
        .child(
            Switch::new(s.config.auto_switch_newer)
                .label("Auto-switch to newer detected versions")
                .on_toggle(|st: &mut LauncherState| {
                    st.config.auto_switch_newer = !st.config.auto_switch_newer;
                    st.persist_user_prefs();
                })
                .build(k)
                .key("auto-switch-toggle"),
        )
        .child(spacer())
        .child(
            Button::new("Scan & Re-index")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Regular)
                .icon(&ICON_REFRESH)
                .on_press(|st: &mut LauncherState| {
                    if !st.disable_process_spawn {
                        st.trigger_background_sync(true, true);
                    }
                })
                .build(k)
                .key("install-rescan-btn"),
        );

    let mut detected_list = col().w_full().gap(6.0);
    for (idx, det) in s.detected_installs.iter().enumerate() {
        let is_active = active_root.as_ref().is_some_and(|r| r == &det.install.root);
        let target_install = det.install.clone();

        let mut item = row()
            .key(format!("detected-install-{idx}"))
            .w_full()
            .px(10.0)
            .py(8.0)
            .gap(10.0)
            .center_y()
            .radius(k.radius.md)
            .fill(if is_active { ap.active_nav_bg } else { k.c.bg_base })
            .border(1.0, if is_active { k.c.bg_accent.alpha(0.35) } else { k.c.border_muted })
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        row()
                            .gap(6.0)
                            .center_y()
                            .child(
                                text(format!("v{} · {}", det.install.version, det.install.mode.label()))
                                    .font(k.ty.ui_medium)
                                    .color(k.c.text_base),
                            )
                            .child(
                                text(format!("· {}", det.source_note))
                                    .font(k.ty.small)
                                    .color(k.c.text_faint),
                            ),
                    )
                    .child(
                        text(det.install.root.display().to_string())
                            .font(k.ty.mono)
                            .color(k.c.text_muted)
                            .truncate(),
                    ),
            );

        if is_active {
            item = item.child(
                row()
                    .h(20.0)
                    .px(7.0)
                    .radius(4.0)
                    .center()
                    .fill(ap.badge_client_bg)
                    .child(text("Active").font(k.ty.small_medium).color(ap.badge_client_fg)),
            );
        } else {
            item = item.child(
                Button::new("Switch")
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Small)
                    .on_press_tx(move |st: &mut LauncherState, tx| {
                        st.switch_to_install(target_install.clone(), true, tx);
                        st.open_modal = None;
                    })
                    .build(k)
                    .key(format!("switch-install-{idx}")),
            );
        }
        detected_list = detected_list.child(item);
    }

    let body = col()
        .w_full()
        .px(16.0)
        .pb(16.0)
        .gap(12.0)
        .child(active_card)
        .child(auto_switch_row)
        .child(
            text(format!("Detected Installations ({})", s.detected_installs.len()))
                .font(k.ty.small_medium)
                .color(k.c.text_muted),
        )
        .child(detected_list);

    Dialog::new("install-manager", "Archipelago Installations & Updates")
        .description("Zero-touch updates automatically detect in-place upgrades and newly downloaded releases.")
        .open(true)
        .width(560.0)
        .fit()
        .on_close(|st: &mut LauncherState| st.open_modal = None)
        .child(body)
        .build(k, layer);
}

fn uri_chip(label: &str, value: &str, bg: Color, fg: Color, k: &Kit) -> El {
    row()
        .h(22.0)
        .px(8.0)
        .gap(5.0)
        .radius(5.0)
        .center_y()
        .fill(bg)
        .child(text(format!("{label}:")).font(k.ty.small).color(k.c.text_faint))
        .child(text(value.to_owned()).font(k.ty.small_medium).color(fg))
}

fn first_error_line(traceback: &str) -> String {
    let lines: Vec<&str> = traceback
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if let Some(last) = lines.last() {
        if lines.len() > 1 {
            return format!("{}  —  {}", lines[0], last);
        }
        return (*last).to_owned();
    }
    "Unknown world load error".to_owned()
}
