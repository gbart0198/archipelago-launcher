//! Archipelago-flavored Rune / `rune-kit` dark & light theme and crisp SVG icon catalog.

use rune::{Color, Icon};
use rune_kit::{Kit, PaletteFocus, PaletteSeed};

/// Embedded Archipelago fallback icon (from `data/icon.png`).
pub const AP_ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");

/// Embedded Discord icon (from `data/discord-mark-blue.png`).
pub const DISCORD_ICON_PNG: &[u8] = include_bytes!("../../assets/discord-mark-blue.png");

#[derive(Clone, Copy, Debug)]
pub struct ApColors {
    pub star_gold: Color,
    pub sidebar_bg: Color,
    pub card_bg: Color,
    pub card_border: Color,
    pub active_nav_bg: Color,
    pub active_nav_fg: Color,
    pub badge_client_bg: Color,
    pub badge_client_fg: Color,
    pub badge_tool_bg: Color,
    pub badge_tool_fg: Color,
    pub badge_adjuster_bg: Color,
    pub badge_adjuster_fg: Color,
    pub badge_misc_bg: Color,
    pub badge_misc_fg: Color,
}

fn hex(h: &str) -> Color {
    rune::color::hex(h).unwrap_or(Color::WHITE)
}

pub fn build_kit(dark: bool) -> (Kit, ApColors) {
    let seed = if dark {
        PaletteSeed {
            bg: hex("#11151d"),
            fg: hex("#eef2f8"),
            accent: hex("#4fa3ff"),
        }
    } else {
        PaletteSeed {
            bg: hex("#f4f6fa"),
            fg: hex("#171c26"),
            accent: hex("#2368d8"),
        }
    };

    let mut kit = Kit::from_palette_focus(seed, PaletteFocus::Accent);
    kit.radius.sm = 5.0;
    kit.radius.md = 7.0;
    kit.radius.lg = 10.0;
    kit.radius.xl = 14.0;

    let extra = if dark {
        ApColors {
            star_gold: hex("#f5be41"),
            sidebar_bg: hex("#0d1017"),
            card_bg: hex("#171c27"),
            card_border: Color::WHITE.alpha(0.085),
            active_nav_bg: hex("#4fa3ff").alpha(0.16),
            active_nav_fg: hex("#82beff"),
            badge_client_bg: hex("#4fa3ff").alpha(0.14),
            badge_client_fg: hex("#7ec0ff"),
            badge_tool_bg: hex("#45c997").alpha(0.14),
            badge_tool_fg: hex("#66dfb0"),
            badge_adjuster_bg: hex("#b388ff").alpha(0.15),
            badge_adjuster_fg: hex("#cca8ff"),
            badge_misc_bg: hex("#94a3b8").alpha(0.15),
            badge_misc_fg: hex("#b4c0d1"),
        }
    } else {
        ApColors {
            star_gold: hex("#d98b04"),
            sidebar_bg: hex("#ebeff6"),
            card_bg: hex("#ffffff"),
            card_border: Color::BLACK.alpha(0.085),
            active_nav_bg: hex("#2368d8").alpha(0.12),
            active_nav_fg: hex("#1a52b0"),
            badge_client_bg: hex("#2368d8").alpha(0.10),
            badge_client_fg: hex("#1a52b0"),
            badge_tool_bg: hex("#158f61").alpha(0.10),
            badge_tool_fg: hex("#11724d"),
            badge_adjuster_bg: hex("#7c4dff").alpha(0.10),
            badge_adjuster_fg: hex("#5e35cc"),
            badge_misc_bg: hex("#64748b").alpha(0.11),
            badge_misc_fg: hex("#475569"),
        }
    };

    (kit, extra)
}

// ── Custom crisp 16x16 SVG icons ─────────────────────────────────────────────

pub static ICON_ALL: Icon = Icon {
    name: "ap-all",
    view: 16.0,
    body: r#"<rect x="2" y="2" width="5" height="5" rx="1.2" stroke="currentColor" stroke-width="1.35"/><rect x="9" y="2" width="5" height="5" rx="1.2" stroke="currentColor" stroke-width="1.35"/><rect x="2" y="9" width="5" height="5" rx="1.2" stroke="currentColor" stroke-width="1.35"/><rect x="9" y="9" width="5" height="5" rx="1.2" stroke="currentColor" stroke-width="1.35"/>"#,
};

pub static ICON_CLIENT: Icon = Icon {
    name: "ap-client",
    view: 16.0,
    body: r#"<rect x="1.5" y="4.2" width="13" height="7.6" rx="3.4" stroke="currentColor" stroke-width="1.35"/><path d="M5 6.5V9.5M3.5 8H6.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/><circle cx="10.4" cy="7.2" r="0.85" fill="currentColor"/><circle cx="12.1" cy="8.8" r="0.85" fill="currentColor"/>"#,
};

pub static ICON_TOOL: Icon = Icon {
    name: "ap-tool",
    view: 16.0,
    body: r#"<rect x="2" y="2.5" width="12" height="11" rx="1.8" stroke="currentColor" stroke-width="1.35"/><path d="M4.8 6.3L7 8.2L4.8 10.1M8.2 10.1H11.2" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static ICON_ADJUSTER: Icon = Icon {
    name: "ap-adjuster",
    view: 16.0,
    body: r#"<path d="M3 4.5H13M3 8H13M3 11.5H13" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/><circle cx="6" cy="4.5" r="1.5" fill="currentColor"/><circle cx="10.5" cy="8" r="1.5" fill="currentColor"/><circle cx="5.5" cy="11.5" r="1.5" fill="currentColor"/>"#,
};

pub static ICON_MISC: Icon = Icon {
    name: "ap-misc",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="1.35"/><circle cx="5.4" cy="8" r="0.9" fill="currentColor"/><circle cx="8" cy="8" r="0.9" fill="currentColor"/><circle cx="10.6" cy="8" r="0.9" fill="currentColor"/>"#,
};

pub static ICON_ALERT: Icon = Icon {
    name: "ap-alert",
    view: 16.0,
    body: r#"<path d="M8 2.2L14.2 13.2H1.8L8 2.2Z" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round"/><path d="M8 6.2V9.4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><circle cx="8" cy="11.4" r="0.8" fill="currentColor"/>"#,
};

pub static ICON_REFRESH: Icon = Icon {
    name: "ap-refresh",
    view: 16.0,
    body: r#"<path d="M13 8A5 5 0 1 1 11.3 4.2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><path d="M11.6 2V4.7H8.9" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static ICON_MORE: Icon = Icon {
    name: "ap-more",
    view: 16.0,
    body: r#"<circle cx="3.5" cy="8" r="1.25" fill="currentColor"/><circle cx="8" cy="8" r="1.25" fill="currentColor"/><circle cx="12.5" cy="8" r="1.25" fill="currentColor"/>"#,
};

pub static ICON_SHORTCUT: Icon = Icon {
    name: "ap-shortcut",
    view: 16.0,
    body: r#"<rect x="2" y="3" width="12" height="8.5" rx="1.4" stroke="currentColor" stroke-width="1.35"/><path d="M5.5 13.5H10.5M8 11.5V13.5" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>"#,
};

pub static ICON_EXTERNAL: Icon = Icon {
    name: "ap-external",
    view: 16.0,
    body: r#"<path d="M6.5 3.5H12.5V9.5M12.5 3.5L5.5 10.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/><path d="M10.5 12.5H3.5V5.5" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static ICON_LAYERS: Icon = Icon {
    name: "ap-layers",
    view: 16.0,
    body: r#"<path d="M8 2.2L14 5.5L8 8.8L2 5.5L8 2.2Z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round"/><path d="M2 8.5L8 11.8L14 8.5M2 11.2L8 14.2L14 11.2" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static ICON_DROP: Icon = Icon {
    name: "ap-drop",
    view: 16.0,
    body: r#"<path d="M8 2.5V10.5M5 7.5L8 10.5L11 7.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/><path d="M2.5 11.5V13.2H13.5V11.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static ICON_CHECK_CIRCLE: Icon = Icon {
    name: "ap-check-circle",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="1.35"/><path d="M5.3 8.2L7.2 10.1L10.9 6.1" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static ICON_INFO: Icon = Icon {
    name: "ap-info",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="1.35"/><path d="M8 7.3V11.2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><circle cx="8" cy="5.1" r="0.85" fill="currentColor"/>"#,
};

pub static ICON_PIN: Icon = Icon {
    name: "ap-pin",
    view: 16.0,
    body: r#"<path d="M5.5 2.5H10.5L9.8 6.5L12 8.5V9.5H4V8.5L6.2 6.5L5.5 2.5Z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round"/><path d="M8 9.5V14" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};

pub static ICON_OPTIONS_EDITOR: Icon = Icon {
    name: "ap-options-editor",
    view: 16.0,
    body: r#"<path d="M3 3.5H13M3 8H13M3 12.5H13" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/><circle cx="6" cy="3.5" r="1.6" fill="currentColor"/><circle cx="10.5" cy="8" r="1.6" fill="currentColor"/><circle cx="5.2" cy="12.5" r="1.6" fill="currentColor"/>"#,
};

pub static ICON_IMPORT: Icon = Icon {
    name: "ap-import",
    view: 16.0,
    body: r#"<path d="M8 2.5V10M5.2 7.2L8 10L10.8 7.2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/><path d="M2.5 11.2V13.2H13.5V11.2" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static ICON_EXPORT: Icon = Icon {
    name: "ap-export",
    view: 16.0,
    body: r#"<path d="M8 10V2.5M5.2 5.3L8 2.5L10.8 5.3" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/><path d="M2.5 11.2V13.2H13.5V11.2" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static ICON_SAVE: Icon = Icon {
    name: "ap-save",
    view: 16.0,
    body: r#"<path d="M3 2.5H11L13.5 5V13.5H2.5V2.5H3Z" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round"/><path d="M5 2.5V6H10.5V2.5" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><rect x="4.8" y="9" width="6.4" height="4.5" rx="0.6" stroke="currentColor" stroke-width="1.25"/>"#,
};

pub static ICON_SHUFFLE: Icon = Icon {
    name: "ap-shuffle",
    view: 16.0,
    body: r#"<path d="M2.5 5H5.2L10.2 11H13.5M11.5 9L13.5 11L11.5 13" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/><path d="M2.5 11H5.2L6.8 9M9.2 6.8L10.2 5H13.5M11.5 3L13.5 5L11.5 7" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static ICON_FILE_YAML: Icon = Icon {
    name: "ap-file-yaml",
    view: 16.0,
    body: r#"<path d="M4 2H9.5L12.5 5V14H3.5V2H4Z" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round"/><path d="M9.5 2V5H12.5" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><path d="M5.5 8.5H10.5M5.5 11H9" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

pub static ICON_PLUS: Icon = Icon {
    name: "ap-plus",
    view: 16.0,
    body: r#"<path d="M8 3.2V12.8M3.2 8H12.8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub static ICON_MINUS: Icon = Icon {
    name: "ap-minus",
    view: 16.0,
    body: r#"<path d="M3.2 8H12.8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub static ICON_RESET: Icon = Icon {
    name: "ap-reset",
    view: 16.0,
    body: r#"<path d="M3.5 8A4.8 4.8 0 1 0 5 4.5" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/><path d="M3 2.5V5.3H5.8" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub static ICON_WEIGHTS: Icon = Icon {
    name: "ap-weights",
    view: 16.0,
    body: r#"<path d="M2.5 12.5H13.5M4 12.5V8.5M8 12.5V4.5M12 12.5V6.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub static ICON_PLAY: Icon = Icon {
    name: "ap-play",
    view: 16.0,
    body: r#"<path d="M4.5 3.2L12.8 8L4.5 12.8V3.2Z" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round"/>"#,
};

pub static ICON_STOP: Icon = Icon {
    name: "ap-stop",
    view: 16.0,
    body: r#"<rect x="3.5" y="3.5" width="9" height="9" rx="1.4" stroke="currentColor" stroke-width="1.35"/>"#,
};

pub static ICON_FOLDER: Icon = Icon {
    name: "ap-folder",
    view: 16.0,
    body: r#"<path d="M2 4.2C2 3.5 2.5 3 3.2 3H6.2L7.6 4.6H12.8C13.5 4.6 14 5.1 14 5.8V11.8C14 12.5 13.5 13 12.8 13H3.2C2.5 13 2 12.5 2 11.8V4.2Z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round"/>"#,
};

pub static ICON_SERVER: Icon = Icon {
    name: "ap-server",
    view: 16.0,
    body: r#"<rect x="2.2" y="2.8" width="11.6" height="4.2" rx="1.2" stroke="currentColor" stroke-width="1.3"/><rect x="2.2" y="9" width="11.6" height="4.2" rx="1.2" stroke="currentColor" stroke-width="1.3"/><circle cx="4.8" cy="4.9" r="0.8" fill="currentColor"/><circle cx="4.8" cy="11.1" r="0.8" fill="currentColor"/>"#,
};
