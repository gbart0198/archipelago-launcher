//! Root window layout: Sidebar, Search Bar, Virtualized Component List, Drop Overlay, and Toasts.

use std::borrow::Cow;
use std::rc::Rc;

use rune::{
    Color, Cursor, Cx, El, GrowthSpec, Key, ScrollSpec, SurfaceFit, TextStyle, col, el, icon, row,
    spacer, text,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Divider, IconButton, IconButtonVariant, Kit, Loader,
    TextInput, glyphs,
};

use crate::ap::persistence::FilterCategory;
use crate::ui::cards::{build_context_menu_overlay, component_card_row};
use crate::ui::generate_host::build_generate_host_view;
use crate::ui::modals::build_modals;
use crate::ui::options_editor::build_options_editor;
use crate::ui::state::{AppView, LauncherState, ModalKind, SyncStatus, ToastKind};
use crate::ui::theme::{
    ApColors, ICON_ADJUSTER, ICON_ALERT, ICON_ALL, ICON_CHECK_CIRCLE, ICON_CLIENT, ICON_DROP,
    ICON_INFO, ICON_LAYERS, ICON_MISC, ICON_OPTIONS_EDITOR, ICON_REFRESH, ICON_SERVER, ICON_TOOL,
    build_kit,
};

pub fn view(s: &LauncherState, cx: &mut Cx<LauncherState>) -> El {
    let dark = cx.system_dark();
    let (k, ap) = build_kit(dark);
    let mut layer: Vec<El> = Vec::new();

    let sidebar = build_sidebar(s, &k, &ap);
    let main_col = match s.active_view {
        AppView::Launcher => build_main_column(s, &k, &ap),
        AppView::OptionsEditor => build_options_editor(s, &k, &ap, &mut layer),
        AppView::GenerateHost => build_generate_host_view(s, &k, &ap, &mut layer),
    };

    // Mount overlays (context menu, modals, drag-and-drop overlay, toasts)
    build_context_menu_overlay(s, &k, &mut layer);
    build_modals(s, &k, &ap, &mut layer);
    if s.drop_hover {
        layer.push(build_drop_overlay(s, &k));
    }
    if !s.toasts.is_empty() {
        layer.push(build_toast_overlay(s, &k));
    }

    let base = row()
        .key("launcher-shell")
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .child(sidebar)
        .child(main_col)
        .on_drop_hover(|st: &mut LauncherState, over, tx| {
            st.drop_hover = over;
            if over {
                st.drop_preview = tx.drag_paths().map(<[std::path::PathBuf]>::to_vec).unwrap_or_default();
            } else {
                st.drop_preview.clear();
            }
        })
        .on_drop_files(|st: &mut LauncherState, files, tx| {
            st.handle_dropped_files(files, tx);
        });

    rune_kit::root(base, layer)
}

fn build_sidebar(s: &LauncherState, k: &Kit, ap: &ApColors) -> El {
    // Top brand header
    let brand_icon = if let Some(ref img) = s.fallback_ap_icon.as_ref().filter(|i| i.size().is_some()) {
        el().size(28.0, 28.0)
            .radius(7.0)
            .center()
            .child(el().size(26.0, 26.0).pixels_fit(img.pixels(), SurfaceFit::Fit))
    } else {
        el().size(28.0, 28.0)
            .radius(7.0)
            .fill(ap.active_nav_bg)
            .center()
            .child(text("A").font(k.ty.ui_medium).color(ap.active_nav_fg))
    };

    let header = row()
        .key("sidebar-brand")
        .w_full()
        .px(14.0)
        .pt(16.0)
        .pb(12.0)
        .gap(10.0)
        .center_y()
        .child(brand_icon)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text("Archipelago")
                        .font(TextStyle { size: 14.5, weight: 700.0, line_height: 18.0, ..k.ty.ui_medium })
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(format!("Launcher {}", s.version_string()))
                        .font(k.ty.small)
                        .color(k.c.text_faint)
                        .truncate(),
                ),
        );

    // Category navigation buttons
    let search_active = !s.search.text.trim().is_empty();
    let in_launcher = s.active_view == AppView::Launcher;
    let mut nav = col().key("sidebar-nav").w_full().px(10.0).gap(3.0);
    for cat in FilterCategory::ALL_CATEGORIES {
        let selected = in_launcher && !search_active && s.active_filter == cat;
        let count = s.category_count(cat);
        let nav_icon = category_icon(cat, selected);

        let icon_color = if selected {
            if cat == FilterCategory::Favorites {
                ap.star_gold
            } else {
                ap.active_nav_fg
            }
        } else if cat == FilterCategory::Favorites {
            ap.star_gold.alpha(0.8)
        } else {
            k.c.icon_muted
        };

        let mut btn = row()
            .key(cat.key())
            .role("button")
            .label(format!("{} ({count})", cat.label()))
            .focusable(true)
            .cursor(Cursor::Pointer)
            .w_full()
            .h(34.0)
            .px(10.0)
            .gap(10.0)
            .center_y()
            .radius(k.radius.md)
            .fill(if selected { ap.active_nav_bg } else { Color::TRANSPARENT })
            .child(icon(nav_icon, 15.0).color(icon_color).a11y_hidden())
            .child(
                text(cat.label())
                    .font(if selected { k.ty.ui_medium } else { k.ty.ui })
                    .color(if selected { ap.active_nav_fg } else { k.c.text_base })
                    .grow(1.0),
            )
            .child(
                row()
                    .h(18.0)
                    .min_w(22.0)
                    .px(5.0)
                    .radius(9.0)
                    .center()
                    .fill(if selected {
                        k.c.bg_accent.alpha(0.18)
                    } else {
                        k.c.layer_02
                    })
                    .child(
                        text(count.to_string())
                            .font(TextStyle { size: 10.5, weight: 600.0, line_height: 12.0, ..k.ty.small_medium })
                            .color(if selected { ap.active_nav_fg } else { k.c.text_faint }),
                    ),
            )
            .on_press_tx(move |st: &mut LauncherState, tx| {
                st.select_category(cat, tx);
            });

        if !selected {
            btn = k.interactive(btn);
        }
        nav = nav.child(btn);
    }

    let options_selected = s.active_view == AppView::OptionsEditor;
    let mut options_nav_btn = row()
        .key("nav-options-editor")
        .role("button")
        .label("Options Editor")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .h(34.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(k.radius.md)
        .fill(if options_selected {
            ap.active_nav_bg
        } else {
            Color::TRANSPARENT
        })
        .child(
            icon(&ICON_OPTIONS_EDITOR, 15.0)
                .color(if options_selected {
                    ap.active_nav_fg
                } else {
                    k.c.icon_muted
                })
                .a11y_hidden(),
        )
        .child(
            text("Options Editor")
                .font(if options_selected {
                    k.ty.ui_medium
                } else {
                    k.ty.ui
                })
                .color(if options_selected {
                    ap.active_nav_fg
                } else {
                    k.c.text_base
                })
                .grow(1.0),
        )
        .child(
            row()
                .h(18.0)
                .px(5.0)
                .radius(4.0)
                .center()
                .fill(if options_selected {
                    k.c.bg_accent.alpha(0.18)
                } else {
                    ap.badge_tool_bg
                })
                .child(
                    text("YAML")
                        .font(TextStyle {
                            size: 9.5,
                            weight: 600.0,
                            line_height: 11.0,
                            ..k.ty.mono
                        })
                        .color(if options_selected {
                            ap.active_nav_fg
                        } else {
                            ap.badge_tool_fg
                        }),
                ),
        )
        .on_press_tx(|st: &mut LauncherState, tx| {
            st.open_options_editor(None, tx);
        });
    if !options_selected {
        options_nav_btn = k.interactive(options_nav_btn);
    }

    let gen_selected = s.active_view == AppView::GenerateHost;
    let mut gen_nav_btn = row()
        .key("nav-generate-host")
        .role("button")
        .label("Generate & Host")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .w_full()
        .h(34.0)
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(k.radius.md)
        .fill(if gen_selected {
            ap.active_nav_bg
        } else {
            Color::TRANSPARENT
        })
        .child(
            icon(&ICON_SERVER, 15.0)
                .color(if gen_selected {
                    ap.active_nav_fg
                } else {
                    k.c.icon_muted
                })
                .a11y_hidden(),
        )
        .child(
            text("Generate & Host")
                .font(if gen_selected {
                    k.ty.ui_medium
                } else {
                    k.ty.ui
                })
                .color(if gen_selected {
                    ap.active_nav_fg
                } else {
                    k.c.text_base
                })
                .grow(1.0),
        )
        .child(
            row()
                .h(18.0)
                .px(5.0)
                .radius(4.0)
                .center()
                .fill(if gen_selected {
                    k.c.bg_accent.alpha(0.18)
                } else {
                    ap.badge_adjuster_bg
                })
                .child(
                    text("SEED")
                        .font(TextStyle {
                            size: 9.5,
                            weight: 600.0,
                            line_height: 11.0,
                            ..k.ty.mono
                        })
                        .color(if gen_selected {
                            ap.active_nav_fg
                        } else {
                            ap.badge_adjuster_fg
                        }),
                ),
        )
        .on_press_tx(|st: &mut LauncherState, tx| {
            st.open_generate_host(tx);
        });
    if !gen_selected {
        gen_nav_btn = k.interactive(gen_nav_btn);
    }

    let mut side = col()
        .key("sidebar")
        .w(224.0)
        .h_full()
        .fill(ap.sidebar_bg)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_muted)
        .child(header)
        .child(nav)
        .child(el().px(14.0).py(10.0).w_full().child(Divider::horizontal().build(k)))
        .child(
            col()
                .w_full()
                .px(10.0)
                .pb(8.0)
                .gap(3.0)
                .child(options_nav_btn)
                .child(gen_nav_btn),
        );

    // Failed World Loads alert button (visible when !failed_world_loads.is_empty())
    if !s.failed_world_loads.is_empty() {
        let count = s.failed_world_loads.len();
        let failed_btn = k
            .interactive(
                row()
                    .key("failed-worlds-btn")
                    .role("button")
                    .label(format!("Failed World Loads ({count})"))
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .w_full()
                    .min_h(36.0)
                    .px(10.0)
                    .py(7.0)
                    .gap(8.0)
                    .center_y()
                    .radius(k.radius.md)
                    .fill(k.c.danger.bg)
                    .border(1.0, k.c.danger.border)
                    .child(icon(&ICON_ALERT, 15.0).color(k.c.danger.fg).a11y_hidden())
                    .child(
                        text("Failed World Loads")
                            .font(k.ty.small_medium)
                            .color(k.c.danger.fg)
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(
                        row()
                            .h(18.0)
                            .min_w(20.0)
                            .px(5.0)
                            .radius(9.0)
                            .center()
                            .fill(k.c.danger.fg.alpha(0.18))
                            .child(
                                text(count.to_string())
                                    .font(TextStyle { size: 10.5, weight: 700.0, line_height: 12.0, ..k.ty.small_medium })
                                    .color(k.c.danger.fg),
                            ),
                    ),
            )
            .on_press(|st: &mut LauncherState| {
                st.context_menu = None;
                st.open_modal = Some(ModalKind::FailedWorldLoads);
            });

        side = side.child(el().w_full().px(10.0).child(failed_btn));
    }

    side = side.child(spacer());

    // Subtle background syncing indicator pill
    if s.sync_status == SyncStatus::BackgroundSyncing {
        side = side.child(
            el().w_full().px(10.0).pb(6.0).child(
                row()
                    .key("syncing-pill")
                    .w_full()
                    .px(10.0)
                    .py(6.0)
                    .gap(8.0)
                    .center_y()
                    .radius(k.radius.md)
                    .fill(k.c.layer_02)
                    .child(Loader::new().size(13.0).color(k.c.icon_accent).build(k))
                    .child(
                        text("Syncing Archipelago…")
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .truncate(),
                    ),
            ),
        );
    }

    // Bottom footer strip: active AP version/mode badge + refresh button
    let badge_text = match &s.ap_install {
        Some(inst) => format!("AP {} · {}", inst.version, inst.mode.label()),
        None => "No AP Found".into(),
    };

    let version_btn = k
        .interactive(
            row()
                .key("version-badge-btn")
                .role("button")
                .label(format!("Archipelago installation: {badge_text}"))
                .help("View installations & update settings")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .h(30.0)
                .px(8.0)
                .gap(6.0)
                .center_y()
                .radius(k.radius.md)
                .fill(k.c.layer_02)
                .border(1.0, k.c.border_muted)
                .child(icon(&ICON_LAYERS, 13.0).color(k.c.icon_accent).a11y_hidden())
                .child(
                    text(badge_text)
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        )
        .on_press(|st: &mut LauncherState| {
            st.context_menu = None;
            st.open_modal = Some(ModalKind::InstallManager);
        });

    let refresh_btn = IconButton::new(&ICON_REFRESH)
        .variant(IconButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .label("Refresh and re-index Archipelago worlds")
        .help("Re-index worlds")
        .disabled(s.sync_status == SyncStatus::BackgroundSyncing)
        .on_press(|st: &mut LauncherState| {
            if !st.disable_process_spawn {
                st.trigger_background_sync(true, true);
            }
        })
        .build(k)
        .key("refresh-btn")
        .cursor(Cursor::Pointer);

    let footer = row()
        .key("sidebar-footer")
        .w_full()
        .px(10.0)
        .py(10.0)
        .gap(6.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
        .child(version_btn)
        .child(refresh_btn);

    side.child(footer)
}

fn build_main_column(s: &LauncherState, k: &Kit, ap: &ApColors) -> El {
    let filtered = s.filtered_indices();
    let search_query = s.search.text.trim();
    let search_active = !search_query.is_empty();
    let show_type_badge = search_active
        || matches!(s.active_filter, FilterCategory::All | FilterCategory::Favorites);

    let mut main = col()
        .key("main-column")
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .min_w(0.0);

    // Optional non-blocking banner if an external AP installer reset URI handlers
    if s.handler_reset_banner {
        main = main.child(
            row()
                .key("handler-banner")
                .w_full()
                .px(20.0)
                .py(10.0)
                .gap(10.0)
                .center_y()
                .fill(k.c.info.bg)
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.info.border)
                .child(icon(&ICON_INFO, 15.0).color(k.c.info.fg))
                .child(
                    text("An Archipelago installer reset archipelago:// link handlers. Re-register Rune Launcher?")
                        .font(k.ty.small_medium)
                        .color(k.c.text_base)
                        .grow(1.0),
                )
                .child(
                    Button::new("Restore")
                        .variant(ButtonVariant::Neutral)
                        .control_size(ControlSize::Small)
                        .on_press_tx(|st: &mut LauncherState, tx| {
                            st.handler_reset_banner = false;
                            st.push_toast(ToastKind::Success, "Link handlers restored", None, tx);
                        })
                        .build(k),
                )
                .child(
                    Button::new("Dismiss")
                        .variant(ButtonVariant::Ghost)
                        .control_size(ControlSize::Small)
                        .on_press(|st: &mut LauncherState| st.handler_reset_banner = false)
                        .build(k),
                ),
        );
    }

    // Search header
    let mut search_input = TextInput::new(&s.search)
        .label("Search components")
        .placeholder("Search components… (type anywhere)")
        .leading_icon(k.glyph.search)
        .large()
        .width(None)
        .on_edit(|st: &mut LauncherState| &mut st.search)
        .on_change(|st: &mut LauncherState, tx| {
            st.list_revision += 1;
            tx.scroll_to_y("components-scroll", 0.0);
        })
        .on_key(|st: &mut LauncherState, ev, tx| {
            if ev.key == Key::Escape && !st.search.text.is_empty() {
                st.clear_search(tx);
                return true;
            }
            false
        });

    if search_active {
        search_input = search_input
            .clear_button()
            .on_action(|st: &mut LauncherState, tx| {
                st.clear_search(tx);
            });
    }

    let heading = if search_active {
        format!(
            "{} {} for \"{}\"",
            filtered.len(),
            if filtered.len() == 1 { "match" } else { "matches" },
            search_query
        )
    } else {
        format!(
            "{} · {} {}",
            s.active_filter.label(),
            filtered.len(),
            if filtered.len() == 1 { "component" } else { "components" }
        )
    };

    let header_bar = col()
        .key("search-header")
        .w_full()
        .px(20.0)
        .pt(16.0)
        .pb(12.0)
        .gap(10.0)
        .child(search_input.build(k).key("search-input"))
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(heading)
                        .key("list-heading")
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                )
                .child(spacer())
                .child(
                    text("Drop .yaml, .apworld, or patch files anywhere")
                        .font(k.ty.small)
                        .color(k.c.text_faint),
                ),
        );

    main = main.child(header_bar);

    // Main content body: Cold loading OR Empty State OR Virtualized Component List
    if s.sync_status == SyncStatus::ColdLoading && s.components.is_empty() {
        let logo = if let Some(ref img) = s.fallback_ap_icon.as_ref().filter(|i| i.size().is_some()) {
            el().size(72.0, 72.0).pixels_fit(img.pixels(), SurfaceFit::Fit)
        } else {
            el().size(64.0, 64.0).radius(16.0).fill(ap.active_nav_bg)
        };
        let loading = col()
            .key("cold-loading")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .gap(14.0)
            .child(logo)
            .child(
                row()
                    .gap(10.0)
                    .center_y()
                    .child(Loader::new().size(18.0).color(k.c.icon_accent).build(k))
                    .child(
                        text("Indexing Archipelago worlds…")
                            .font(TextStyle { size: 15.0, weight: 500.0, line_height: 20.0, ..k.ty.ui_medium })
                            .color(k.c.text_base),
                    ),
            )
            .child(
                text("First-time setup caches components so future launches open instantly.")
                    .font(k.ty.small)
                    .color(k.c.text_muted),
            );
        return main.child(loading);
    }

    if filtered.is_empty() {
        let (empty_title, empty_desc, cta_label) = if search_active {
            (
                format!("No components match \"{}\"", search_query),
                "Try a shorter keyword or clear your search filter.".to_owned(),
                Some("Clear search"),
            )
        } else if s.active_filter == FilterCategory::Favorites {
            (
                "No favorite components yet".to_owned(),
                "Click the star icon on any component card to pin it here for quick access.".to_owned(),
                Some("Browse all components"),
            )
        } else if let SyncStatus::Error(ref err) = s.sync_status {
            (
                "Could not index Archipelago".to_owned(),
                err.clone(),
                None,
            )
        } else {
            (
                format!("No {} components found", s.active_filter.label()),
                "Switch categories or re-index your Archipelago installation.".to_owned(),
                Some("Show all"),
            )
        };

        let mut empty_card = col()
            .key("empty-state")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .px(32.0)
            .gap(10.0)
            .child(
                text(empty_title)
                    .font(TextStyle { size: 15.0, weight: 600.0, line_height: 20.0, ..k.ty.ui_medium })
                    .color(k.c.text_base),
            )
            .child(
                text(empty_desc)
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .wrap(),
            );

        if let Some(cta) = cta_label {
            let clear_only = search_active;
            empty_card = empty_card.child(
                Button::new(cta)
                    .variant(ButtonVariant::Neutral)
                    .control_size(ControlSize::Large)
                    .on_press_tx(move |st: &mut LauncherState, tx| {
                        if clear_only {
                            st.clear_search(tx);
                        } else {
                            st.select_category(FilterCategory::All, tx);
                        }
                    })
                    .build(k)
                    .key("empty-cta-btn"),
            );
        }
        return main.child(empty_card);
    }

    // Virtualized scrollable component list
    let filtered_rc = Rc::new(filtered);
    let count = filtered_rc.len();
    let idx_for_key = Rc::clone(&filtered_rc);
    let idx_for_build = Rc::clone(&filtered_rc);
    let kit_for_build = k.clone();
    let ap_for_build = *ap;

    let virtual_list = col()
        .key("component-rows")
        .w_full()
        .px(20.0)
        .pb(16.0)
        .growth(GrowthSpec::default())
        .virtual_rows_version((s.list_revision, s.active_filter, s.search.text.clone(), k.dark))
        .virtual_rows(
            count,
            76.0,
            move |st: &LauncherState, i| {
                let comp_idx = idx_for_key[i];
                Cow::Owned(format!("row-{}", st.components[comp_idx].display_name))
            },
            move |st: &LauncherState, i| {
                let comp = &st.components[idx_for_build[i]];
                component_card_row(st, comp, show_type_badge, &kit_for_build, &ap_for_build)
            },
        );

    let scroll_vp = k.scroll_bar(
        col()
            .key("components-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default())
            .scroll_edge_fade(10.0)
            .child(virtual_list),
    );

    main.child(scroll_vp)
}

fn build_drop_overlay(s: &LauncherState, k: &Kit) -> El {
    let subtitle = if s.drop_preview.is_empty() {
        "Supports .yaml options, .apworld files, patches, and .archipelago multiworlds".to_owned()
    } else if s.drop_preview.len() == 1 {
        format!(
            "Ready to open {}",
            crate::ap::file_display_name(&s.drop_preview[0])
        )
    } else {
        format!("Ready to process {} files", s.drop_preview.len())
    };

    col()
        .key("drop-overlay")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .padding(24.0)
        .center()
        .fill(k.c.scrim)
        .inert()
        .child(
            col()
                .w(420.0)
                .padding(28.0)
                .gap(10.0)
                .center()
                .radius(14.0)
                .fill(k.c.layer_01)
                .border(2.0, k.c.bg_accent)
                .border_dash(6.0, 4.0)
                .child(
                    el().size(48.0, 48.0)
                        .radius(24.0)
                        .fill(k.c.bg_accent.alpha(0.16))
                        .center()
                        .child(icon(&ICON_DROP, 24.0).color(k.c.bg_accent)),
                )
                .child(
                    text("Drop files to open or install")
                        .font(TextStyle { size: 16.0, weight: 600.0, line_height: 22.0, ..k.ty.ui_medium })
                        .color(k.c.text_base),
                )
                .child(
                    text(subtitle)
                        .font(k.ty.ui)
                        .color(k.c.text_muted),
                ),
        )
}

fn build_toast_overlay(s: &LauncherState, k: &Kit) -> El {
    let mut stack = col().key("toast-stack").gap(8.0).items_center();

    for toast in &s.toasts {
        let id = toast.id;
        let (accent_icon, accent_color, border_color) = match toast.kind {
            ToastKind::Success => (&ICON_CHECK_CIRCLE, k.c.success.fg, k.c.success.border),
            ToastKind::Warning => (&ICON_ALERT, k.c.warning.fg, k.c.warning.border),
            ToastKind::Error => (&ICON_ALERT, k.c.danger.fg, k.c.danger.border),
            ToastKind::Info => (&ICON_INFO, k.c.bg_accent, k.c.border_base),
        };

        let mut text_col = col().grow(1.0).shrink().min_w(0.0).gap(2.0).child(
            text(toast.title.clone())
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate(),
        );
        if let Some(ref detail) = toast.detail {
            text_col = text_col.child(
                text(detail.clone())
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .truncate(),
            );
        }

        let card = k.elevate(
            row()
                .key(format!("toast-{id}"))
                .role("status")
                .label(toast.title.clone())
                .w(360.0)
                .px(12.0)
                .py(10.0)
                .gap(10.0)
                .center_y()
                .radius(k.radius.lg)
                .fill(k.c.layer_01)
                .border(1.0, border_color)
                .child(icon(accent_icon, 16.0).color(accent_color))
                .child(text_col)
                .child(
                    k.interactive(
                        row()
                            .key(format!("toast-close-{id}"))
                            .role("button")
                            .label("Dismiss notification")
                            .size(22.0, 22.0)
                            .radius(4.0)
                            .center()
                            .cursor(Cursor::Pointer)
                            .child(icon(k.glyph.close, 13.0).color(k.c.icon_muted)),
                    )
                    .on_press(move |st: &mut LauncherState| st.dismiss_toast(id)),
                ),
            &k.elevation.floating,
        );

        stack = stack.child(card);
    }

    // Bottom-center anchor overlay
    row()
        .key("toast-layer")
        .pin(Some(0.0), None, Some(0.0), Some(18.0))
        .center()
        .child(stack)
}

fn category_icon(cat: FilterCategory, selected: bool) -> &'static rune::Icon {
    match cat {
        FilterCategory::All => &ICON_ALL,
        FilterCategory::Client => &ICON_CLIENT,
        FilterCategory::Tool => &ICON_TOOL,
        FilterCategory::Adjuster => &ICON_ADJUSTER,
        FilterCategory::Misc => &ICON_MISC,
        FilterCategory::Favorites => {
            if selected {
                &glyphs::STAR_FILLED
            } else {
                &glyphs::STAR
            }
        }
    }
}
