//! Which keys the player uses in CS2: its defaults, and over them what the player changed.
//!
//! CS2 names a key by its place on a US keyboard, so the scan code follows from the name on every layout.
//! Only what the key looks like on the overlay depends on the layout.
use crate::gsi::steam_folders;
use skulltape_types::{
    keys::{KeyAction, KeyLabel},
    recorder::{Key, Keys},
};
use std::{
    fs,
    path::{Path, PathBuf},
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, MapVirtualKeyExW, MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK_EX,
};

/// In CS2's cfg folder.
const DEFAULTS_FILE: &str = "user_keys_default.vcfg";
/// The part we need, as CS2 ships it, for when that file cannot be read.
const DEFAULTS: &str = r#""config" { "bindings" {
    "`" "toggleconsole"  "y" "messagemode"  "u" "messagemode2"
    "w" "+forward"  "s" "+back"  "a" "+left"  "d" "+right"
    "SPACE" "+jump"  "CTRL" "+duck"  "SHIFT" "+sprint"  "e" "+use"  "r" "+reload"
    "MOUSE1" "+attack"  "MOUSE2" "+attack2"
} }"#;

/// Reads the files each time, because the player may have changed a key. `cfg` is CS2's cfg folder.
pub fn read(cfg: Option<&Path>, steam: Option<&Path>, account: Option<u32>) -> Keys {
    let text = |file: PathBuf| {
        let bytes = fs::read(file).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    let defaults = cfg.and_then(|dir| text(dir.join(DEFAULTS_FILE)));
    let own = match steam {
        Some(steam) => own_file(steam, account),
        None => None,
    };
    resolve(
        &defaults.unwrap_or_default(),
        &own.and_then(text).unwrap_or_default(),
        letter,
    )
}

/// Steam's folder, where it keeps each account's CS2 settings.
pub fn find_steam() -> Option<PathBuf> {
    steam_folders().find(|s| s.join("userdata").is_dir())
}

/// The key settings of this account, or while it is not known, the ones that were changed last.
fn own_file(steam: &Path, account: Option<u32>) -> Option<PathBuf> {
    let of = |account: PathBuf| account.join("730/local/cfg/cs2_user_keys_0_slot0.vcfg");
    let accounts = steam.join("userdata");
    if let Some(account) = account {
        return Some(of(accounts.join(account.to_string())));
    }
    fs::read_dir(accounts)
        .ok()?
        .flatten()
        .map(|e| of(e.path()))
        .filter_map(|file| Some((fs::metadata(&file).ok()?.modified().ok()?, file)))
        .max()
        .map(|(_, file)| file)
}

/// `letter` is what the current keyboard layout has at a scan code.
fn resolve(defaults: &str, own: &str, letter: impl Fn(u16) -> Option<char>) -> Keys {
    let mut binds = parse(defaults);
    if binds.is_empty() {
        binds = parse(DEFAULTS);
    }
    for (name, command) in parse(own) {
        // `<unbound>` is a command like any other that means nothing to us.
        match binds.iter_mut().find(|b| b.0.eq_ignore_ascii_case(&name)) {
            Some(bind) => bind.1 = command,
            None => binds.push((name, command)),
        }
    }

    let mut keys = Keys::default();
    for (name, command) in &binds {
        let Some(key) = key(name) else { continue };
        for command in command.split(';') {
            let word = command.split_whitespace().next().unwrap_or_default();
            match word.to_ascii_lowercase().as_str() {
                "messagemode" | "messagemode2" | "messagemode3" => keys.chat.push(key),
                "toggleconsole" | "showconsole" => keys.console.push(key),
                word => {
                    let bind = action(word).map(|a| (key, a));
                    keys.actions
                        .extend(bind.filter(|b| !keys.actions.contains(b)));
                }
            }
        }
    }
    for action in KeyAction::ALL {
        let mut all = keys.actions.iter().filter(|b| b.1 == action).map(|b| b.0);
        let first = all.clone().next();
        let on_keyboard = all.find(|k| matches!(k, Key::Scan(_)));
        keys.labels
            .extend(on_keyboard.or(first).map(|key| KeyLabel {
                action,
                label: label(key, &letter),
            }));
    }
    keys
}

fn action(command: &str) -> Option<KeyAction> {
    Some(match command {
        "+forward" => KeyAction::Forward,
        "+back" => KeyAction::Back,
        // Sideways, not turning. CS:GO had the other names.
        "+left" | "+moveleft" => KeyAction::Left,
        "+right" | "+moveright" => KeyAction::Right,
        "+jump" => KeyAction::Jump,
        "+duck" => KeyAction::Duck,
        // The walk key, whatever CS2 calls it.
        "+sprint" | "+speed" => KeyAction::Walk,
        "+use" => KeyAction::Use,
        "+reload" => KeyAction::Reload,
        "+attack" => KeyAction::Fire,
        "+attack2" => KeyAction::AltFire,
        _ => return None,
    })
}

/// The pairs in `"config" { "bindings" { "w" "+forward" } }`, in order. What makes no sense is passed over.
fn parse(text: &str) -> Vec<(String, String)> {
    let mut binds = vec![];
    // The names of the blocks we are in, and a word that waits for what belongs to it.
    let (mut blocks, mut waiting): (Vec<String>, Option<String>) = (vec![], None);
    for token in tokens(text) {
        match token {
            Token::Open => blocks.push(waiting.take().unwrap_or_default()),
            Token::Close => {
                blocks.pop();
                waiting = None;
            }
            Token::Word(word) => match waiting.take() {
                None => waiting = Some(word),
                Some(name) => {
                    let inside = blocks.last();
                    if inside.is_some_and(|b| b.eq_ignore_ascii_case("bindings")) {
                        binds.push((name, word));
                    }
                }
            },
        }
    }
    binds
}

enum Token {
    Open,
    Close,
    Word(String),
}

fn tokens(text: &str) -> Vec<Token> {
    let mut out = vec![];
    // No word goes over the end of a line, so a missing quote spoils only its own line.
    for line in text.lines() {
        let mut rest = line.trim_start();
        while let Some(c) = rest.chars().next() {
            let length = match c {
                '{' => {
                    out.push(Token::Open);
                    1
                }
                '}' => {
                    out.push(Token::Close);
                    1
                }
                '"' => {
                    let (word, length) = quoted(&rest[1..]);
                    out.push(Token::Word(word));
                    1 + length
                }
                _ if rest.starts_with("//") => break,
                _ => {
                    let end = rest.find(|c: char| c.is_whitespace() || "{}\"".contains(c));
                    let end = end.unwrap_or(rest.len());
                    out.push(Token::Word(rest[..end].into()));
                    end
                }
            };
            rest = rest[length..].trim_start();
        }
    }
    out
}

/// The word up to the closing quote, and how long it was with that quote.
fn quoted(text: &str) -> (String, usize) {
    // The backslash key, if it is written without a second one.
    if text.starts_with("\\\"") && text[2..].starts_with([' ', '\t']) {
        return ("\\".into(), 2);
    }
    let mut word = String::new();
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return (word, i + 1),
            '\\' if text[i + 1..].starts_with(['"', '\\']) => {
                word.extend(chars.next().map(|(_, c)| c));
            }
            c => word.push(c),
        }
    }
    (word, text.len())
}

/// The keys that write a character, by place: the first scan code of a row and its keys on a US keyboard.
const ROWS: [(u16, &str); 5] = [
    (0x02, "1234567890-="),
    (0x10, "qwertyuiop[]"),
    (0x1E, "asdfghjkl;'`"),
    (0x2B, "\\"),
    (0x2C, "zxcvbnm,./"),
];

/// The other ones: CS2's name, scan code, and what we call them.
const NAMED: [(&str, u16, &str); 59] = [
    ("SPACE", 0x39, "Space"),
    ("SHIFT", 0x2A, "Shift"),
    ("RSHIFT", 0x36, "Shift"),
    ("CTRL", 0x1D, "Ctrl"),
    ("RCTRL", 0xE01D, "Ctrl"),
    ("ALT", 0x38, "Alt"),
    ("RALT", 0xE038, "Alt"),
    ("TAB", 0x0F, "Tab"),
    ("CAPSLOCK", 0x3A, "Caps"),
    ("ENTER", 0x1C, "Enter"),
    ("BACKSPACE", 0x0E, "Back"),
    ("ESCAPE", 0x01, "Esc"),
    ("UPARROW", 0xE048, "Up"),
    ("DOWNARROW", 0xE050, "Down"),
    ("LEFTARROW", 0xE04B, "Left"),
    ("RIGHTARROW", 0xE04D, "Right"),
    ("INS", 0xE052, "Ins"),
    ("DEL", 0xE053, "Del"),
    ("HOME", 0xE047, "Home"),
    ("END", 0xE04F, "End"),
    ("PGUP", 0xE049, "PgUp"),
    ("PGDN", 0xE051, "PgDn"),
    ("NUMLOCK", 0x45, "Num"),
    ("SCROLLLOCK", 0x46, "Scroll"),
    ("LWIN", 0xE05B, "Win"),
    ("RWIN", 0xE05C, "Win"),
    ("APP", 0xE05D, "Menu"),
    ("KP_0", 0x52, "Num 0"),
    ("KP_1", 0x4F, "Num 1"),
    ("KP_2", 0x50, "Num 2"),
    ("KP_3", 0x51, "Num 3"),
    ("KP_4", 0x4B, "Num 4"),
    ("KP_5", 0x4C, "Num 5"),
    ("KP_6", 0x4D, "Num 6"),
    ("KP_7", 0x47, "Num 7"),
    ("KP_8", 0x48, "Num 8"),
    ("KP_9", 0x49, "Num 9"),
    ("KP_DEL", 0x53, "Num ."),
    ("KP_DIVIDE", 0xE035, "Num /"),
    ("KP_SLASH", 0xE035, "Num /"),
    ("KP_MULTIPLY", 0x37, "Num *"),
    ("KP_MINUS", 0x4A, "Num -"),
    ("KP_PLUS", 0x4E, "Num +"),
    ("KP_ENTER", 0xE01C, "Num Enter"),
    // Spelled out, because it separates commands.
    ("SEMICOLON", 0x27, ";"),
    ("F1", 0x3B, "F1"),
    ("F2", 0x3C, "F2"),
    ("F3", 0x3D, "F3"),
    ("F4", 0x3E, "F4"),
    ("F5", 0x3F, "F5"),
    ("F6", 0x40, "F6"),
    ("F7", 0x41, "F7"),
    ("F8", 0x42, "F8"),
    ("F9", 0x43, "F9"),
    ("F10", 0x44, "F10"),
    ("F11", 0x57, "F11"),
    ("F12", 0x58, "F12"),
    ("LBRACKET", 0x1A, "["),
    ("RBRACKET", 0x1B, "]"),
];

fn key(name: &str) -> Option<Key> {
    let name = name.to_ascii_uppercase();
    match name.as_str() {
        "MWHEELUP" => return Some(Key::WheelUp),
        "MWHEELDOWN" => return Some(Key::WheelDown),
        _ => {}
    }
    if let Some(n) = name.strip_prefix("MOUSE") {
        let n = n.parse().ok().filter(|n| (1..=5).contains(n));
        return n.map(Key::Mouse);
    }
    let named = NAMED.iter().find(|(n, ..)| *n == name).map(|k| k.1);
    let on_row = |(first, keys): &(u16, &str)| {
        let place = keys
            .chars()
            .position(|c| name == c.to_ascii_uppercase().to_string())?;
        Some(first + place as u16)
    };
    named
        .or_else(|| ROWS.iter().find_map(on_row))
        .map(Key::Scan)
}

fn label(key: Key, letter: impl Fn(u16) -> Option<char>) -> String {
    let code = match key {
        Key::Mouse(n) => return format!("Mouse {n}"),
        Key::WheelUp => return "Wheel up".into(),
        Key::WheelDown => return "Wheel down".into(),
        Key::Scan(code) => code,
    };
    let us = ROWS.iter().find_map(|(first, keys)| {
        let place = code.checked_sub(*first)?;
        keys.chars().nth(place.into())
    });
    if let Some(us) = us {
        let c = letter(code).unwrap_or(us);
        let mut upper = c.to_uppercase();
        // One `ß` would become two letters.
        return match (upper.next(), upper.next()) {
            (Some(c), None) => c.into(),
            _ => c.into(),
        };
    }
    let named = NAMED.iter().find(|(_, scan, _)| *scan == code);
    named.map_or(String::new(), |k| k.2.into())
}

/// What the key at this place writes with the keyboard layout in use.
fn letter(scan_code: u16) -> Option<char> {
    // SAFETY: calls without pointers.
    let c = unsafe {
        let layout = GetKeyboardLayout(0);
        let key = MapVirtualKeyExW(scan_code.into(), MAPVK_VSC_TO_VK_EX, layout);
        MapVirtualKeyExW(key, MAPVK_VK_TO_CHAR, layout)
    };
    // The top bit marks an accent that waits for its letter.
    char::from_u32(c & 0x7FFF_FFFF).filter(|c| !c.is_control() && !c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyAction::*;

    fn us(own: &str) -> Keys {
        resolve("", own, |_| None)
    }

    fn own(binds: &str) -> String {
        format!("\"config\"\r\n{{\r\n\t\"bindings\"\r\n\t{{\r\n{binds}\r\n\t}}\r\n}}\r\n")
    }

    fn keys_for(keys: &Keys, action: KeyAction) -> Vec<Key> {
        let all = keys.actions.iter().filter(|b| b.1 == action);
        all.map(|b| b.0).collect()
    }

    fn label_of(keys: &Keys, action: KeyAction) -> Option<&str> {
        let label = keys.labels.iter().find(|l| l.action == action);
        label.map(|l| l.label.as_str())
    }

    #[test]
    fn the_defaults() {
        for empty in [
            "",
            "\"config\"\r\n{\r\n}\r\n",
            "junk",
            "{{{",
            "}}}\"",
            "\"config",
        ] {
            let keys = us(empty);
            assert_eq!(keys.actions.len(), 11, "{empty:?}");
            assert_eq!(keys_for(&keys, Forward), [Key::Scan(0x11)]);
            assert_eq!(keys_for(&keys, AltFire), [Key::Mouse(2)]);
            assert_eq!(keys.chat, [Key::Scan(0x15), Key::Scan(0x16)]);
            assert_eq!(keys.console, [Key::Scan(0x29)]);
            let labels: Vec<_> = keys.labels.iter().map(|l| l.label.as_str()).collect();
            assert_eq!(
                labels,
                ["W", "S", "A", "D", "Space", "Ctrl", "Shift", "E", "R", "Mouse 1", "Mouse 2"]
            );
        }
    }

    #[test]
    fn the_players_own_keys_go_over_the_defaults() {
        let keys = us(&own(
            "\t\t\"MWHEELDOWN\"\t\t\"+jump\"\r\n\t\t\"w\"\t\t\"<unbound>\"\r\n\t\t\"UPARROW\"\t\t\"+forward\"\r\n\
             \t\t\"MOUSE4\"\t\t\"messagemode2\"\r\n\t\t\"u\"\t\t\"<unbound>\"\r\n\t\t\"r\"\t\t\"+use\"\r\n",
        ));
        let space = Key::Scan(0x39);
        assert_eq!(keys_for(&keys, Jump), [space, Key::WheelDown]);
        assert_eq!(label_of(&keys, Jump), Some("Space"));
        assert_eq!(keys_for(&keys, Forward), [Key::Scan(0xE048)]);
        assert_eq!(label_of(&keys, Forward), Some("Up"));
        assert_eq!(keys.chat, [Key::Scan(0x15), Key::Mouse(4)]);
        assert_eq!(keys_for(&keys, Reload), []);
        assert_eq!(label_of(&keys, Reload), None);
    }

    #[test]
    fn the_first_keyboard_key_gives_the_name() {
        let keys = us(&own(
            r#""SPACE" "<unbound>" "MWHEELUP" "+jump" "MOUSE5" "+jump""#,
        ));
        assert_eq!(label_of(&keys, Jump), Some("Wheel up"));
        let keys = us(&own(
            r#""SPACE" "<unbound>" "MWHEELUP" "+jump" "v" "+jump""#,
        ));
        assert_eq!(label_of(&keys, Jump), Some("V"));
    }

    #[test]
    fn several_commands_on_one_key() {
        let keys = us(&own(
            "\"x\" \"+JUMP; -attack;+duck ;+jump;say +reload\"\n\"z\" \"r_cleardecals;messagemode\"",
        ));
        let x = Key::Scan(0x2D);
        assert_eq!(keys_for(&keys, Jump), [Key::Scan(0x39), x]);
        assert_eq!(keys_for(&keys, Duck), [Key::Scan(0x1D), x]);
        assert!(!keys_for(&keys, Fire).contains(&x));
        assert!(!keys_for(&keys, Reload).contains(&x));
        assert!(keys.chat.contains(&Key::Scan(0x2C)));
    }

    #[test]
    fn odd_text_spoils_only_itself() {
        let text = own(
            "// \"w\" \"+back\"\n\"\\\" \"+use\"\n\"broken \n\"q\" \"say \\\"hi\\\"\"\nf +use // \"e\" \"+back\"\n\"NOSUCHKEY\" \"+use\"\n\"MOUSE9\" \"+use\"",
        );
        let text = text + "\"analogbindings\" { \"w\" \"+back\" }";
        let keys = us(&text);
        assert_eq!(keys_for(&keys, Forward), [Key::Scan(0x11)]);
        let (e, backslash) = (Key::Scan(0x12), Key::Scan(0x2B));
        assert!(keys_for(&keys, Use).starts_with(&[e, backslash]));
        assert_eq!(keys_for(&keys, Back), [Key::Scan(0x1F)]);
        assert_eq!(
            us(&own(r#""\\" "+use""#)).actions.last(),
            Some(&(backslash, Use))
        );
    }

    #[test]
    fn cs2s_own_defaults_win_over_ours() {
        let keys = resolve(&own("\"8\" \"+forward\""), "", |_| None);
        assert_eq!(keys.actions, [(Key::Scan(0x09), Forward)]);
    }

    #[test]
    fn every_name_is_a_place_of_its_own() {
        for (name, code, label) in NAMED {
            assert_eq!(key(name), Some(Key::Scan(code)), "{name}");
            assert!(!label.is_empty());
        }
        let places = [
            ("1", 0x02),
            ("=", 0x0D),
            ("p", 0x19),
            ("P", 0x19),
            ("]", 0x1B),
            ("a", 0x1E),
            (";", 0x27),
            ("'", 0x28),
            ("`", 0x29),
            ("z", 0x2C),
            ("/", 0x35),
        ];
        for (name, code) in places {
            assert_eq!(key(name), Some(Key::Scan(code)), "{name}");
        }
        for name in ["", "qw", "MOUSE0", "MOUSE6", "MOUSE", "MOUSE_X", "ä"] {
            assert_eq!(key(name), None, "{name}");
        }
    }

    #[test]
    fn names_follow_the_layout() {
        // French: Z where a US keyboard has W.
        let french = |code| (code == 0x11).then_some('z');
        let keys = resolve("", "", french);
        assert_eq!(label_of(&keys, Forward), Some("Z"));
        assert_eq!(label_of(&keys, Back), Some("S"));
        assert_eq!(label_of(&keys, Jump), Some("Space"));
        assert_eq!(label(Key::Scan(0x0C), |_| Some('ß')), "ß");
        // Whatever this PC has, it is one visible character.
        assert_eq!(label(Key::Scan(0x11), letter).chars().count(), 1);
    }

    #[test]
    fn the_account_in_the_game_decides_or_the_newest_file() {
        let dir = std::env::temp_dir().join(format!("skulltape-binds-{}", std::process::id()));
        let write = |account: &str, bind: &str| {
            let cfg = dir.join("userdata").join(account).join("730/local/cfg");
            fs::create_dir_all(&cfg).unwrap();
            fs::write(cfg.join("cs2_user_keys_0_slot0.vcfg"), own(bind)).unwrap();
        };
        write("22", "\"i\" \"+forward\"");
        std::thread::sleep(std::time::Duration::from_millis(30));
        write("11", "\"o\" \"+forward\"");
        fs::create_dir_all(dir.join("userdata/33")).unwrap();
        let forward = |account| {
            let keys = read(None, Some(&dir), account);
            keys_for(&keys, Forward).last().copied()
        };
        let (w, i, o) = (Key::Scan(0x11), Key::Scan(0x17), Key::Scan(0x18));
        assert_eq!(forward(Some(22)), Some(i));
        assert_eq!(forward(Some(11)), Some(o));
        assert_eq!(
            forward(Some(33)),
            Some(w),
            "nothing changed on this account"
        );
        assert_eq!(forward(None), Some(o));
        assert_eq!(
            read(None, None, None),
            read(None, Some(&dir.join("gone")), None)
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
