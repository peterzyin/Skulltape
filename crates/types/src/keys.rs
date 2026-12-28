//! The keys that were pressed during a round. Only what a player does is ever written down, never which key
//! was pressed elsewhere: a key that belongs to no `KeyAction` is dropped where it is read.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum KeyAction {
    Forward,
    Back,
    Left,
    Right,
    Jump,
    Duck,
    Walk,
    Use,
    Reload,
    Fire,
    AltFire,
}

impl KeyAction {
    pub const ALL: [KeyAction; 11] = [
        KeyAction::Forward,
        KeyAction::Back,
        KeyAction::Left,
        KeyAction::Right,
        KeyAction::Jump,
        KeyAction::Duck,
        KeyAction::Walk,
        KeyAction::Use,
        KeyAction::Reload,
        KeyAction::Fire,
        KeyAction::AltFire,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KeyEvent {
    /// Wall clock, like `Kill::at`.
    #[ts(type = "number")]
    pub at: u64,
    pub action: KeyAction,
    /// A turn of the wheel is a press and a release.
    pub down: bool,
}

/// What a key is called on the overlay, for example `Ctrl` or `W`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KeyLabel {
    pub action: KeyAction,
    pub label: String,
}

/// The file beside a clip (`.keys`, JSON). It holds the whole round, so that extending the clip needs nothing
/// new.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct KeyLog {
    pub labels: Vec<KeyLabel>,
    /// By time.
    pub events: Vec<KeyEvent>,
}
