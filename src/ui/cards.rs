//! Component card rendering: icon, title/description, type badge, favorite star, context menu, and Open action.

use rune::{Color, Cursor, El, SurfaceFit, TextStyle, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Kit, Menu, MenuItem, Placement, glyphs,
};

use crate::ap::{ComponentEntry, ComponentType};
use crate::ui::state::{ContextMenuState, LauncherState, ToastKind, component_slug};
use crate::ui::theme::{ApColors, ICON_EXTERNAL, ICON_MORE, ICON_SHORTCUT};

/// Builds one virtualized component card row (with internal bottom spacing for virtual_rows).
pub fn component_card_row(
    s: &LauncherState,
    comp: &ComponentEntry,
    show_type_badge: bool,
    k: &Kit,
    ap: &ApColors,
) -> El {
    let slug = component_slug(&comp.display_name);
    let name_for_fav = comp.display_name.clone();
    let name_for_open = comp.display_name.clone();
    let name_for_dbl = comp.display_name.clone();
    let name_for_menu_btn = comp.display_name.clone();
    let name_for_rclick = comp.display_name.clone();

    let is_fav = s.is_favorite(&comp.display_name);
    let menu_is_open = s
        .context_menu
        .as_ref()
        .is_some_and(|m| m.component_name == comp.display_name);

    // 1. Icon tile (42x42 rounded container with crisp decoded PNG or clean monogram fallback)
    let icon_tile = render_component_icon(s, comp, k, ap);

    // 2. Title + badges + description
    let mut title_row = row()
        .gap(8.0)
        .center_y()
        .min_w(0.0)
        .child(
            text(comp.display_name.clone())
                .font(TextStyle { size: 14.0, weight: 600.0, line_height: 19.0, ..k.ty.ui_medium })
                .color(k.c.text_base)
                .truncate(),
        );

    if show_type_badge {
        let (bg, fg) = type_badge_colors(comp.component_type, ap);
        title_row = title_row.child(
            row()
                .h(18.0)
                .px(6.0)
                .radius(4.0)
                .center()
                .fill(bg)
                .child(
                    text(comp.component_type.display_label())
                        .font(TextStyle { size: 10.5, weight: 600.0, line_height: 12.0, ..k.ty.small_medium })
                        .color(fg),
                ),
        );
    }

    if comp.cli {
        title_row = title_row.child(
            row()
                .h(18.0)
                .px(5.0)
                .radius(4.0)
                .center()
                .fill(k.c.layer_02)
                .border(0.5, k.c.border_base)
                .child(
                    text("CLI")
                        .font(TextStyle { size: 10.0, weight: 600.0, line_height: 12.0, ..k.ty.mono })
                        .color(k.c.text_muted),
                ),
        );
    }

    let mut info_col = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(3.0)
        .child(title_row);

    if !comp.description.is_empty() {
        info_col = info_col.child(
            text(comp.description.clone())
                .font(TextStyle { size: 12.5, line_height: 17.0, ..k.ty.ui })
                .color(k.c.text_muted)
                .truncate(),
        );
    }

    // 3. Favorite toggle button
    let star_glyph = if is_fav { &glyphs::STAR_FILLED } else { &glyphs::STAR };
    let star_color = if is_fav { ap.star_gold } else { k.c.icon_faint };
    let fav_btn = k
        .interactive(
            row()
                .key(format!("fav-{slug}"))
                .role("button")
                .label(if is_fav {
                    format!("Remove {} from favorites", comp.display_name)
                } else {
                    format!("Add {} to favorites", comp.display_name)
                })
                .help(if is_fav { "Remove from Favorites" } else { "Add to Favorites" })
                .focusable(true)
                .cursor(Cursor::Pointer)
                .size(28.0, 28.0)
                .radius(k.radius.md)
                .center()
                .child(icon(star_glyph, 15.0).color(star_color).a11y_hidden()),
        )
        .on_press(move |st: &mut LauncherState| {
            st.toggle_favorite(&name_for_fav);
        });

    // 4. Context menu trigger (`⋯`) — uses Menu's anchor key when opened via button
    let more_btn_key = if menu_is_open
        && s.context_menu.as_ref().is_some_and(|m| m.point.is_none())
    {
        "card-context-trigger".to_owned()
    } else {
        format!("menu-btn-{slug}")
    };
    let more_btn = k
        .interactive(
            row()
                .key(more_btn_key)
                .role("button")
                .label(format!("More actions for {}", comp.display_name))
                .help("More actions")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .size(28.0, 28.0)
                .radius(k.radius.md)
                .center()
                .fill(if menu_is_open { k.c.pressed } else { Color::TRANSPARENT })
                .child(icon(&ICON_MORE, 15.0).color(k.c.icon_muted).a11y_hidden()),
        )
        .on_press(move |st: &mut LauncherState| {
            if st
                .context_menu
                .as_ref()
                .is_some_and(|m| m.component_name == name_for_menu_btn)
            {
                st.context_menu = None;
            } else {
                st.context_menu = Some(ContextMenuState {
                    component_name: name_for_menu_btn.clone(),
                    point: None,
                });
            }
        });

    // 5. Primary Open button
    let open_btn = Button::new("Open")
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Large)
        .on_press_tx(move |st: &mut LauncherState, tx| {
            st.context_menu = None;
            st.activate_component(&name_for_open, &[], tx);
        })
        .build(k)
        .key(format!("open-{slug}"))
        .cursor(Cursor::Pointer);

    let actions = row()
        .gap(6.0)
        .center_y()
        .child(fav_btn)
        .child(more_btn)
        .child(open_btn);

    let card = row()
        .key(format!("card-{slug}"))
        .w_full()
        .min_h(68.0)
        .px(14.0)
        .py(11.0)
        .gap(13.0)
        .center_y()
        .radius(k.radius.lg)
        .fill(ap.card_bg)
        .border(1.0, ap.card_border)
        .hover(k.c.hover)
        .on_double_press_tx(move |st: &mut LauncherState, tx| {
            st.activate_component(&name_for_dbl, &[], tx);
        })
        .on_secondary_press(move |st: &mut LauncherState, pt, _| {
            st.context_menu = Some(ContextMenuState {
                component_name: name_for_rclick.clone(),
                point: Some(pt),
            });
        })
        .child(icon_tile)
        .child(info_col)
        .child(actions);

    // Internal bottom padding (virtual_rows requires padding on each row rather than parent gap)
    col().w_full().pb(8.0).child(card)
}

fn render_component_icon(
    s: &LauncherState,
    comp: &ComponentEntry,
    k: &Kit,
    ap: &ApColors,
) -> El {
    let frame = el()
        .size(42.0, 42.0)
        .radius(9.0)
        .fill(k.c.layer_02)
        .border(1.0, k.c.border_muted)
        .center()
        .clip_rounded(9.0);

    if let Some(img) = s.icon_for_component(comp) {
        return frame.child(
            el().size(30.0, 30.0)
                .pixels_fit(img.pixels(), SurfaceFit::Fit),
        );
    }

    let (bg, fg) = type_badge_colors(comp.component_type, ap);
    let initial = comp
        .display_name
        .chars()
        .next()
        .unwrap_or('A')
        .to_ascii_uppercase()
        .to_string();
    el().size(42.0, 42.0)
        .radius(9.0)
        .fill(bg)
        .center()
        .child(
            text(initial)
                .font(TextStyle { size: 17.0, weight: 700.0, line_height: 20.0, ..k.ty.ui_medium })
                .color(fg),
        )
}

fn type_badge_colors(ty: ComponentType, ap: &ApColors) -> (Color, Color) {
    match ty {
        ComponentType::Client => (ap.badge_client_bg, ap.badge_client_fg),
        ComponentType::Tool => (ap.badge_tool_bg, ap.badge_tool_fg),
        ComponentType::Adjuster => (ap.badge_adjuster_bg, ap.badge_adjuster_fg),
        ComponentType::Misc | ComponentType::Hidden => (ap.badge_misc_bg, ap.badge_misc_fg),
    }
}

/// Mounts the active component context menu into `layer` (either anchored at right-click point
/// or positioned near the card's `⋯` button).
pub fn build_context_menu_overlay(s: &LauncherState, k: &Kit, layer: &mut Vec<El>) {
    let Some(ref cm) = s.context_menu else {
        return;
    };
    let name_for_shortcut = cm.component_name.clone();
    let name_for_copy = cm.component_name.clone();
    let slug = component_slug(&cm.component_name);

    let mut menu = Menu::new("card-context")
        .label(format!("Actions for {}", cm.component_name))
        .open(true)
        .min_width(216.0)
        .placement(Placement::BottomEnd)
        .on_close(|st: &mut LauncherState| st.context_menu = None);

    if cm.component_name == "Options Creator" {
        menu = menu.item(
            MenuItem::new("Launch Legacy Options Creator")
                .key("ctx-launch-legacy-options")
                .icon(&ICON_EXTERNAL)
                .on_select_tx(|st: &mut LauncherState, tx| {
                    st.context_menu = None;
                    st.launch_component_external("Options Creator", &[], tx);
                }),
        );
    }

    menu = menu
        .item(
            MenuItem::new("Add shortcut on desktop")
                .key("ctx-shortcut")
                .icon(&ICON_SHORTCUT)
                .on_select_tx(move |st: &mut LauncherState, tx| {
                    st.context_menu = None;
                    st.create_shortcut_for(&name_for_shortcut, tx);
                }),
        )
        .item(
            MenuItem::new("Copy component name")
                .key("ctx-copy-name")
                .icon(k.glyph.copy)
                .on_select_tx(move |st: &mut LauncherState, tx| {
                    st.context_menu = None;
                    tx.copy(name_for_copy.clone());
                    st.push_toast(ToastKind::Success, "Copied to clipboard.", Some(name_for_copy.clone()), tx);
                }),
        );

    if let Some(pt) = cm.point {
        menu = menu.at(pt.x, pt.y);
    }

    let _ = slug;
    let _ = menu.build(k, layer);
}
