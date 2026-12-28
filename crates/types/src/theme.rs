//! The colours of the windows. A theme is two of them; `ui/src/lib/theme.ts` works out all others.
use crate::Settings;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Theme {
    /// `#rrggbb`, as the other one.
    pub background: String,
    pub accent: String,
}

/// Name, background and accent. The first is the standard one. To add a theme, add a line.
pub const THEMES: [(&str, &str, &str); 6] = [
    ("Graphite", "#1d1d1d", "#2f6bdf"),
    ("Carbon", "#0a0a0a", "#d6d6d6"),
    ("Midnight", "#141b2b", "#4a7dff"),
    ("Ember", "#221a17", "#d9622b"),
    ("Nuke", "#17201c", "#3f9a5f"),
    ("Paper", "#f2f1ee", "#2f6bdf"),
];

/// Stands for `Settings::custom_theme`.
pub const CUSTOM: &str = "Custom";

impl Default for Theme {
    /// What a theme of one's own starts from.
    fn default() -> Self {
        Self {
            background: "#1b1a26".into(),
            accent: "#e0558f".into(),
        }
    }
}

/// Red, green and blue of `#rrggbb`.
pub fn rgb(colour: &str) -> Option<[u8; 3]> {
    let hex = colour
        .strip_prefix('#')
        .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

impl Settings {
    /// What a window shows until its page is there.
    pub fn background(&self) -> [u8; 3] {
        let preset = THEMES.iter().find(|(name, ..)| *name == self.theme);
        let colour = match preset {
            Some((_, background, _)) => background,
            None if self.theme == CUSTOM => self.custom_theme.background.as_str(),
            None => THEMES[0].1,
        };
        rgb(colour).unwrap_or([0x1d; 3])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_are_colours_and_reach_the_window() {
        let list: Vec<_> = THEMES
            .iter()
            .map(|(name, background, accent)| {
                assert!(rgb(background).is_some() && rgb(accent).is_some(), "{name}");
                serde_json::json!({"name": name, "background": background, "accent": accent})
            })
            .collect();
        let to = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/bindings");
        let mut text = serde_json::to_string_pretty(&list).unwrap();
        text.push('\n');
        std::fs::write(to.join("themes.json"), text).unwrap();
    }

    #[test]
    fn the_background_follows_the_theme() {
        let mut s = Settings::default();
        assert_eq!(s.background(), [0x1d; 3]);
        s.theme = "Paper".into();
        assert_eq!(s.background(), [0xf2, 0xf1, 0xee]);
        s.theme = CUSTOM.into();
        s.custom_theme.background = "#010203".into();
        assert_eq!(s.background(), [1, 2, 3]);
        s.theme = "Gone".into();
        assert_eq!(s.background(), [0x1d; 3]);
    }

    #[test]
    fn only_whole_colours_count() {
        for bad in ["", "1d1d1d", "#1d1d1", "#1d1d1g", "#+d1d1d", "red"] {
            assert_eq!(rgb(bad), None, "{bad}");
        }
    }
}
