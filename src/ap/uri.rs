//! `archipelago://` URI parsing and component resolution (parity with `Launcher.handle_uri`).

use url::Url;

use crate::ap::ComponentEntry;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedApUri {
    pub raw: String,
    pub game: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub slot: Option<String>,
    pub has_password: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UriResolution {
    pub uri: ParsedApUri,
    pub text_client: Option<ComponentEntry>,
    pub game_clients: Vec<ComponentEntry>,
}

impl UriResolution {
    /// Returns all candidate components in Archipelago Launcher order (`Text Client` first, then game clients).
    pub fn all_options(&self) -> Vec<ComponentEntry> {
        let mut out = Vec::new();
        if let Some(tc) = &self.text_client {
            out.push(tc.clone());
        }
        out.extend(self.game_clients.iter().cloned());
        out
    }

    /// True if there is at least one game-specific URI client besides Text Client (requires chooser modal).
    pub fn needs_chooser(&self) -> bool {
        !self.game_clients.is_empty()
    }
}

pub fn is_archipelago_uri(s: &str) -> bool {
    s.trim().starts_with("archipelago://")
}

pub fn parse_archipelago_uri(raw: &str) -> Result<ParsedApUri, String> {
    let trimmed = raw.trim();
    if !trimmed.starts_with("archipelago://") {
        return Err(format!("Not an archipelago:// URI: {trimmed}"));
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid archipelago:// URI: {e}"))?;
    let game = parsed
        .query_pairs()
        .find(|(k, _)| k == "game")
        .map(|(_, v)| v.into_owned())
        .filter(|g| !g.is_empty());

    let slot = (!parsed.username().is_empty()).then(|| percent_decode_basic(parsed.username()));
    let has_password = parsed.password().is_some();

    Ok(ParsedApUri {
        raw: trimmed.to_owned(),
        game,
        host: parsed.host_str().map(str::to_owned),
        port: parsed.port(),
        slot,
        has_password,
    })
}

pub fn resolve_uri(raw: &str, components: &[ComponentEntry]) -> Result<UriResolution, String> {
    let uri = parse_archipelago_uri(raw)?;
    let mut text_client = None;
    let mut game_clients = Vec::new();

    for comp in components {
        if comp.supports_uri {
            if let (Some(expected), Some(comp_game)) = (&uri.game, &comp.game_name) {
                if comp_game == expected {
                    game_clients.push(comp.clone());
                    continue;
                }
            }
        }
        if comp.display_name == "Text Client" {
            text_client = Some(comp.clone());
        }
    }

    Ok(UriResolution { uri, text_client, game_clients })
}

fn percent_decode_basic(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ap::ComponentType;

    fn sample_components() -> Vec<ComponentEntry> {
        vec![
            ComponentEntry {
                display_name: "Text Client".into(),
                description: "Text client".into(),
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
                display_name: "KH2 Client".into(),
                description: "Kingdom Hearts 2 Client".into(),
                component_type: ComponentType::Client,
                script_name: None,
                frozen_name: None,
                cli: false,
                icon_key: "kh2".into(),
                icon_path: None,
                game_name: Some("Kingdom Hearts 2".into()),
                supports_uri: true,
                suffixes: vec![],
                has_custom_file_identifier: false,
                has_func: true,
            },
        ]
    }

    #[test]
    fn resolves_text_client_only_vs_multi_client_uri() {
        let comps = sample_components();

        let only_tc = resolve_uri("archipelago://Player1@archipelago.gg:38281?game=A%20Link%20to%20the%20Past", &comps)
            .unwrap();
        assert!(!only_tc.needs_chooser());
        assert_eq!(only_tc.uri.host.as_deref(), Some("archipelago.gg"));
        assert_eq!(only_tc.uri.port, Some(38281));
        assert_eq!(only_tc.uri.slot.as_deref(), Some("Player1"));
        assert_eq!(only_tc.uri.game.as_deref(), Some("A Link to the Past"));
        assert_eq!(only_tc.all_options().len(), 1);
        assert_eq!(only_tc.all_options()[0].display_name, "Text Client");

        let multi = resolve_uri("archipelago://Sora:pw@archipelago.gg:12345?game=Kingdom%20Hearts%202", &comps)
            .unwrap();
        assert!(multi.needs_chooser());
        assert!(multi.uri.has_password);
        let names: Vec<_> = multi.all_options().into_iter().map(|c| c.display_name).collect();
        assert_eq!(names, vec!["Text Client", "KH2 Client"]);
    }
}
