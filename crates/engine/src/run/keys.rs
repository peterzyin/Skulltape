//! What the recorder has to be told while it writes down the player's keys. Whose keys they are and whether
//! the player is typing comes from CS2's own data.
use super::Loop;
use crate::binds;
use serde_json::Value;
use skulltape_types::recorder::{Command, Keys};

/// The player, as CS2 last described them.
#[derive(Default)]
pub(super) struct Player {
    /// The part of the Steam ID that names their folder in Steam. Never logged.
    account: Option<u32>,
    /// Not in a menu, the chat or the console.
    pub playing: bool,
    /// The weapon in their hands and the rounds in it.
    ammo: Option<(String, u64)>,
}

#[derive(Debug, Default, PartialEq)]
struct News {
    account: bool,
    playing: Option<bool>,
    shot: bool,
}

impl Player {
    /// CS2 was closed. The next player on this PC is most likely the same.
    pub fn left(&mut self) {
        *self = Self {
            account: self.account,
            ..Self::default()
        };
    }

    fn update(&mut self, v: &Value) -> News {
        let mut news = News::default();
        let (id, me) = (&v["provider"]["steamid"], &v["player"]);
        let id64 = id.as_str().and_then(|id| id.parse::<u64>().ok());
        if let Some(account) = id64.map(|id| id as u32) {
            news.account = self.account != Some(account);
            self.account = Some(account);
        }
        // The other values are `menu` and `textinput`. Without one we cannot be sure.
        let playing = me["activity"] == "playing";
        if playing != self.playing {
            self.playing = playing;
            news.playing = Some(playing);
        }
        // After death it is somebody else's weapon.
        let weapons = me["weapons"].as_object().filter(|_| me["steamid"] == *id);
        let in_hand = weapons
            .into_iter()
            .flat_map(|w| w.values())
            .find(|w| w["state"] == "active");
        let ammo =
            in_hand.and_then(|w| Some((w["name"].as_str()?.into(), w["ammo_clip"].as_u64()?)));
        if let (Some((before, had)), Some((now, has))) = (&self.ammo, &ammo) {
            news.shot = before == now && has < had;
        }
        self.ammo = ammo;
        news
    }
}

impl Loop {
    /// The player's keys as CS2's files have them now.
    pub(super) fn binds(&self) -> Keys {
        // Another game than CS2 is a test, and a test must not depend on this PC's Steam.
        let steam = self.targets.steam_dir.clone();
        let steam = steam.or_else(|| binds::find_steam().filter(|_| self.is_cs2()));
        binds::read(
            self.cfg_dir().as_deref(),
            steam.as_deref(),
            self.player.account,
        )
    }

    /// If any of this gets lost, there are fewer keys. If the recorder is gone, `RecorderGone` says so.
    pub(super) fn tell_about_keys(&mut self, at: u64, v: &Value) {
        let news = self.player.update(v);
        let known = self.recording.as_ref().and_then(|r| r.keys.as_ref());
        if known.is_none() {
            return;
        }
        // Back from the menu, where keys can be changed.
        let keys = (news.account || news.playing == Some(true)).then(|| self.binds());
        let keys = keys.filter(|k| Some(k) != known);
        let Some(r) = &mut self.recording else { return };
        if let Some(keys) = keys {
            r.keys = Some(keys.clone());
            let _ = r.recorder.send(&Command::Keys(keys));
        }
        if let Some(playing) = news.playing {
            let _ = r.recorder.send(&Command::Playing { at, playing });
        }
        if news.shot {
            let _ = r.recorder.send(&Command::Shot { at });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn update(id: &str, activity: &str, weapon: &str, ammo: u32) -> Value {
        json!({
            "provider": {"steamid": "76561197960265729"},
            "player": {"steamid": id, "activity": activity, "weapons": {
                "weapon_0": {"name": "weapon_knife", "state": "holstered"},
                "weapon_1": {"name": weapon, "state": "active", "ammo_clip": ammo}
            }}
        })
    }

    #[test]
    fn what_is_new_about_the_player() {
        let me = "76561197960265729";
        let mut p = Player::default();
        let first = p.update(&update(me, "playing", "weapon_ak47", 30));
        assert_eq!(
            first,
            News {
                account: true,
                playing: Some(true),
                shot: false
            }
        );
        assert_eq!(p.account, Some(1));
        let mut shot = |id, weapon, ammo| p.update(&update(id, "playing", weapon, ammo)).shot;
        assert!(shot(me, "weapon_ak47", 28));
        assert!(!shot(me, "weapon_ak47", 28));
        assert!(!shot(me, "weapon_ak47", 30), "reloaded");
        assert!(!shot(me, "weapon_glock", 20), "another weapon");
        assert!(!shot("2", "weapon_glock", 10), "somebody else's");
        assert!(!shot("2", "weapon_glock", 9));
        for (activity, news) in [
            ("textinput", Some(false)),
            ("menu", None),
            ("playing", Some(true)),
            ("", Some(false)),
        ] {
            let update = update(me, activity, "weapon_ak47", 30);
            assert_eq!(p.update(&update).playing, news, "{activity}");
        }
        assert_eq!(p.update(&json!({"player": 7})), News::default());
        p.left();
        assert_eq!((p.account, p.playing), (Some(1), false));
    }
}
