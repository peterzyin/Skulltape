//! Decides which keys are written down. Pure logic: `input` reads the keyboard and the mouse.
//!
//! Only `KeyAction`s leave this file, never which key it was. Nothing is written down while something may be
//! typed: the chat, the console, the Steam overlay, a menu. In doubt a key is left out.
use skulltape_types::{
    keys::{KeyAction, KeyEvent},
    recorder::{Key, Keys},
};
use std::collections::VecDeque;

const ESCAPE: Key = Key::Scan(0x01);
const TAB: Key = Key::Scan(0x0F);
/// Not the one on the number pad: nobody promised that it sends a chat message too.
const ENTER: Key = Key::Scan(0x1C);
const SHIFTS: [Key; 2] = [Key::Scan(0x2A), Key::Scan(0x36)];
const ALTS: [Key; 2] = [Key::Scan(0x38), Key::Scan(0xE038)];

/// CS2 may say late that the player is typing. What was pressed this long before is dropped again.
const TAKE_BACK_MS: u64 = 1_000;
/// So events wait here a little longer than that, and typing never gets as far as the disk.
const KEEP_BACK_MS: u64 = 1_500;
/// What CS2 says can be about a moment this long ago.
const NEWS_LAG_MS: u64 = 1_000;
/// One notch of the wheel. Finer wheels send parts of it.
const NOTCH: i32 = 120;

const ACTIONS: usize = KeyAction::ALL.len();

struct Down {
    key: Key,
    /// It was pressed to play, not to type.
    counts: bool,
}

pub struct Filter {
    keys: Keys,
    /// CS2 is the window in front.
    front: bool,
    /// CS2 says so. False until it has spoken.
    playing: bool,
    /// Open since.
    chat: Option<u64>,
    console: Option<u64>,
    overlay: Option<u64>,
    /// Last press of the fire key while the overlay seemed to be open.
    fired: u64,
    /// Only keys that mean something here.
    down: Vec<Down>,
    /// By `KeyAction`, as the last event left it.
    held: [bool; ACTIONS],
    waiting: VecDeque<KeyEvent>,
    /// Time of the last event handed out.
    last: u64,
    turned: i32,
}

impl Filter {
    pub fn new(keys: Keys) -> Self {
        Self {
            keys,
            front: false,
            playing: false,
            chat: None,
            console: None,
            overlay: None,
            fired: 0,
            down: Vec::with_capacity(32),
            held: [false; ACTIONS],
            waiting: VecDeque::with_capacity(256),
            last: 0,
            turned: 0,
        }
    }

    pub fn set_keys(&mut self, at: u64, keys: Keys) {
        self.stop(at);
        self.keys = keys;
    }

    /// Whether CS2 is in front. A chat that was open stays open while the player is elsewhere.
    pub fn front(&mut self, at: u64, front: bool) {
        self.stop(at);
        self.down.clear();
        self.front = front;
    }

    /// What CS2 says about it. `at` is when it said so.
    pub fn playing(&mut self, at: u64, playing: bool) {
        if playing == self.playing {
            return;
        }
        self.playing = playing;
        if playing {
            // It noticed the typing, so it also knows when that is over, however it was closed. But it may
            // not know yet about a chat that was opened just now.
            for open in [&mut self.chat, &mut self.console] {
                *open = open.filter(|since| since + NEWS_LAG_MS > at);
            }
        } else if self.chat.is_none() && self.console.is_none() {
            // A way into the chat or a menu that we did not see.
            let since = at.saturating_sub(TAKE_BACK_MS);
            while let Some(e) = self.waiting.pop_back_if(|e| e.at >= since) {
                self.held[e.action as usize] = !e.down;
            }
            self.stop(since);
        } else {
            self.stop(at);
        }
    }

    /// CS2 says the weapon was fired. Shift is the walk key and Tab shows the score, so without the Steam
    /// overlay its keys mean nothing; a shot shows that the game, and not the overlay, gets the input.
    pub fn shot(&mut self, at: u64) {
        let proof = |since| self.fired >= since && at >= self.fired && at >= since + NEWS_LAG_MS;
        if !self.playing || !self.overlay.is_some_and(proof) {
            return;
        }
        self.overlay = None;
        if self.writing() {
            self.down.iter_mut().for_each(|d| d.counts = true);
            self.sync(at);
        }
    }

    pub fn key(&mut self, at: u64, key: Key, pressed: bool) {
        if !self.front {
            return;
        }
        if !pressed {
            self.down.retain(|d| d.key != key);
            self.sync(at);
            return;
        }
        // Windows repeats a key that is held.
        if !self.means_something(key) || self.is_down(&[key]) {
            return;
        }
        let mut counts = false;
        match key {
            ESCAPE => {
                // Closes what is on top.
                let open = [&mut self.overlay, &mut self.console, &mut self.chat];
                if let Some(top) = open.into_iter().find(|o| o.is_some()) {
                    *top = None;
                }
            }
            // With Alt it is a way to another window.
            TAB if self.is_down(&SHIFTS) && !self.is_down(&ALTS) => toggle(&mut self.overlay, at),
            _ if self.overlay.is_some() => {
                if self.keys.actions.contains(&(key, KeyAction::Fire)) {
                    self.fired = at;
                }
            }
            _ if self.keys.console.contains(&key) => toggle(&mut self.console, at),
            // Enter runs a command here and leaves the console open.
            _ if self.console.is_some() => {}
            ENTER if self.chat.is_some() => self.chat = None,
            _ if self.chat.is_some() => {}
            _ if self.keys.chat.contains(&key) => self.chat = Some(at),
            _ => counts = self.writing(),
        }
        self.down.push(Down { key, counts });
        if self.writing() {
            self.sync(at);
        } else {
            self.stop(at);
        }
    }

    /// `delta` as Windows gives it, positive away from the player.
    pub fn wheel(&mut self, at: u64, delta: i16) {
        let delta = i32::from(delta);
        if delta.signum() != self.turned.signum() {
            self.turned = 0;
        }
        self.turned += delta;
        let key = if delta > 0 {
            Key::WheelUp
        } else {
            Key::WheelDown
        };
        while self.turned.abs() >= NOTCH {
            self.turned -= NOTCH * delta.signum();
            self.key(at, key, true);
            self.key(at, key, false);
        }
    }

    /// The next event that nothing can take back any more.
    pub fn next(&mut self, now: u64) -> Option<KeyEvent> {
        let e = self.waiting.pop_front_if(|e| e.at + KEEP_BACK_MS <= now)?;
        self.last = e.at;
        Some(e)
    }

    /// The recording is over, so nothing waits any longer.
    pub fn finish(&mut self, at: u64) -> impl Iterator<Item = KeyEvent> + '_ {
        self.stop(at);
        self.waiting.drain(..)
    }

    fn writing(&self) -> bool {
        self.front
            && self.playing
            && self.chat.is_none()
            && self.console.is_none()
            && self.overlay.is_none()
    }

    fn means_something(&self, key: Key) -> bool {
        [ESCAPE, TAB, ENTER].contains(&key)
            || SHIFTS.contains(&key)
            || ALTS.contains(&key)
            || self.keys.chat.contains(&key)
            || self.keys.console.contains(&key)
            || self.keys.actions.iter().any(|(k, _)| *k == key)
    }

    fn is_down(&self, any: &[Key]) -> bool {
        self.down.iter().any(|d| any.contains(&d.key))
    }

    /// Releases everything. A key that stays down means nothing until it is pressed again.
    fn stop(&mut self, at: u64) {
        self.down.iter_mut().for_each(|d| d.counts = false);
        self.sync(at);
    }

    /// Writes down how the actions differ from before. Two keys for one action are one press.
    fn sync(&mut self, at: u64) {
        let mut wanted = [false; ACTIONS];
        for d in self.down.iter().filter(|d| d.counts) {
            for (_, action) in self.keys.actions.iter().filter(|(k, _)| *k == d.key) {
                wanted[*action as usize] = true;
            }
        }
        // By time, whatever the clock does.
        let at = at.max(self.waiting.back().map_or(self.last, |e| e.at));
        for action in KeyAction::ALL {
            let down = wanted[action as usize];
            if std::mem::replace(&mut self.held[action as usize], down) != down {
                self.waiting.push_back(KeyEvent { at, action, down });
            }
        }
    }
}

fn toggle(open: &mut Option<u64>, at: u64) {
    *open = if open.is_some() { None } else { Some(at) };
}

/// Flags of Windows' `RAWKEYBOARD`.
const BREAK: u16 = 1;
const E0: u16 = 2;
const E1: u16 = 4;

/// The key in a `RAWKEYBOARD`, and whether it went down.
pub fn keyboard(make_code: u16, flags: u16) -> Option<(Key, bool)> {
    // 0xFF: more keys at once than the keyboard can tell apart. Only the pause key has E1.
    if !(1..0xFF).contains(&make_code) || flags & E1 != 0 {
        return None;
    }
    let extended = if flags & E0 != 0 { 0xE000 } else { 0 };
    Some((Key::Scan(extended | make_code), flags & BREAK == 0))
}

/// The buttons in the `usButtonFlags` of a `RAWMOUSE`: two bits for each, down and up.
pub fn buttons(flags: u16) -> impl Iterator<Item = (Key, bool)> {
    (0..10)
        .filter(move |bit| flags & (1 << bit) != 0)
        .map(|bit| (Key::Mouse(bit / 2 + 1), bit % 2 == 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyAction::*;

    const W: Key = Key::Scan(0x11);
    const CHAT: Key = Key::Scan(0x15);
    const CONSOLE: Key = Key::Scan(0x29);
    const SPACE: Key = Key::Scan(0x39);
    const SHIFT: Key = Key::Scan(0x2A);
    const LEFT: Key = Key::Mouse(1);

    fn keys() -> Keys {
        Keys {
            actions: vec![
                (W, Forward),
                (SPACE, Jump),
                (Key::WheelDown, Jump),
                (SHIFT, Walk),
                (LEFT, Fire),
            ],
            chat: vec![CHAT],
            console: vec![CONSOLE],
            labels: vec![],
        }
    }

    /// In front, and CS2 has said that the player plays.
    fn playing() -> Filter {
        let mut f = Filter::new(keys());
        f.front(0, true);
        f.playing(0, true);
        f
    }

    fn tap(f: &mut Filter, at: u64, key: Key) {
        f.key(at, key, true);
        f.key(at + 10, key, false);
    }

    fn all(mut f: Filter) -> Vec<(u64, KeyAction, bool)> {
        f.finish(99_999).map(|e| (e.at, e.action, e.down)).collect()
    }

    /// Whether a key pressed now is written down.
    fn writes(f: &mut Filter, at: u64) -> bool {
        let before = f.waiting.len();
        tap(f, at, W);
        f.waiting.len() > before
    }

    #[test]
    fn presses_and_releases_without_repeats() {
        let mut f = playing();
        for at in [100, 130, 160] {
            f.key(at, W, true);
        }
        f.key(170, Key::Scan(0x1E), true); // bound to nothing
        f.key(200, W, false);
        f.key(210, W, false);
        assert_eq!(all(f), [(100, Forward, true), (200, Forward, false)]);
    }

    #[test]
    fn two_keys_for_one_action_are_one_press() {
        let mut f = playing();
        f.key(100, SPACE, true);
        f.wheel(110, -120);
        f.key(200, SPACE, false);
        f.wheel(300, -120);
        assert_eq!(
            all(f),
            [
                (100, Jump, true),
                (200, Jump, false),
                (300, Jump, true),
                (300, Jump, false)
            ]
        );
    }

    #[test]
    fn a_fine_wheel_turns_in_parts() {
        let mut f = playing();
        f.wheel(100, -60);
        f.wheel(110, 60); // the other way starts again
        f.wheel(120, -60);
        f.wheel(130, -60);
        f.wheel(140, -240);
        let presses = all(f).iter().filter(|e| e.2).count();
        assert_eq!(presses, 3);
    }

    #[test]
    fn nothing_before_cs2_has_spoken_or_while_it_is_not_in_front() {
        let mut f = Filter::new(keys());
        f.front(0, true);
        assert!(!writes(&mut f, 100));
        f.playing(200, true);
        assert!(writes(&mut f, 300));
        f.front(400, false);
        assert!(!writes(&mut f, 500));
        f.front(600, true);
        assert!(writes(&mut f, 700));
    }

    #[test]
    fn losing_the_focus_releases_everything() {
        let mut f = playing();
        f.key(100, W, true);
        f.key(110, LEFT, true);
        f.front(200, false);
        f.front(300, true);
        f.key(310, W, false); // let go of elsewhere, or just now
        assert_eq!(
            all(f),
            [
                (100, Forward, true),
                (110, Fire, true),
                (200, Forward, false),
                (200, Fire, false)
            ]
        );
    }

    #[test]
    fn the_chat_is_closed_with_enter_or_escape() {
        for close in [ENTER, ESCAPE] {
            let mut f = playing();
            f.key(100, W, true);
            tap(&mut f, 200, CHAT);
            for at in [300, 400] {
                assert!(!writes(&mut f, at));
            }
            tap(&mut f, 450, CHAT); // a letter now
            f.key(480, SPACE, true);
            tap(&mut f, 500, close);
            f.key(510, SPACE, true); // still held from typing
            f.key(520, SPACE, false);
            assert!(writes(&mut f, 600));
            let expected = [(100, true), (200, false), (600, true), (610, false)];
            assert_eq!(all(f), expected.map(|(at, down)| (at, Forward, down)));
        }
    }

    #[test]
    fn the_number_pads_enter_is_not_trusted() {
        let mut f = playing();
        tap(&mut f, 100, CHAT);
        tap(&mut f, 200, Key::Scan(0xE01C));
        assert!(!writes(&mut f, 300));
    }

    #[test]
    fn enter_leaves_the_console_open() {
        for close in [CONSOLE, ESCAPE] {
            let mut f = playing();
            tap(&mut f, 100, CONSOLE);
            tap(&mut f, 200, ENTER);
            tap(&mut f, 250, CHAT); // a letter
            assert!(!writes(&mut f, 300));
            tap(&mut f, 400, close);
            assert!(writes(&mut f, 500));
        }
    }

    #[test]
    fn escape_closes_one_thing_at_a_time() {
        let mut f = playing();
        tap(&mut f, 100, CHAT);
        tap(&mut f, 200, CONSOLE);
        tap(&mut f, 300, ESCAPE);
        assert!(!writes(&mut f, 400));
        tap(&mut f, 500, ESCAPE);
        assert!(writes(&mut f, 600));
    }

    #[test]
    fn typing_that_cs2_reports_late_is_taken_back() {
        let mut f = playing();
        f.key(1_000, W, true);
        tap(&mut f, 2_000, SPACE);
        tap(&mut f, 5_100, SPACE); // typed: some other key opened the chat
        f.key(5_200, W, false);
        assert_eq!(f.next(2_600).map(|e| e.at), Some(1_000));
        f.playing(5_300, false);
        assert!(!writes(&mut f, 5_400));
        assert_eq!(
            all(f),
            [
                (2_000, Jump, true),
                (2_010, Jump, false),
                (4_300, Forward, false)
            ]
        );
    }

    #[test]
    fn typing_is_never_handed_out_before_it_could_be_taken_back() {
        let mut f = playing();
        tap(&mut f, 1_000, W);
        // Said 1 s after the first letter, and heard another 0.4 s later.
        assert_eq!(f.next(2_400), None);
        f.playing(2_000, false);
        assert_eq!(all(f), []);
    }

    #[test]
    fn a_chat_key_that_was_seen_takes_nothing_back() {
        let mut f = playing();
        tap(&mut f, 900, W);
        tap(&mut f, 1_000, CHAT);
        f.playing(1_100, false);
        assert_eq!(all(f).len(), 2);
    }

    #[test]
    fn cs2_knows_when_typing_is_over_but_not_what_just_began() {
        let mut f = playing();
        tap(&mut f, 1_000, CHAT);
        f.playing(1_100, false);
        f.playing(4_000, true); // closed with the mouse
        assert!(writes(&mut f, 4_100));

        let mut f = playing();
        f.playing(1_000, false); // the menu
        tap(&mut f, 2_900, CHAT); // right after it
        f.playing(3_000, true);
        assert!(!writes(&mut f, 3_100));
        f.playing(3_200, false);
        f.playing(9_000, true);
        assert!(writes(&mut f, 9_100));
    }

    fn overlay(f: &mut Filter, at: u64) {
        f.key(at, SHIFT, true);
        tap(f, at + 10, TAB);
        f.key(at + 30, SHIFT, false);
    }

    #[test]
    fn the_steam_overlay_stops_it() {
        for close in [true, false] {
            let mut f = playing();
            overlay(&mut f, 100);
            tap(&mut f, 200, ENTER);
            tap(&mut f, 250, LEFT);
            assert!(!writes(&mut f, 300));
            if close {
                overlay(&mut f, 400);
            } else {
                tap(&mut f, 400, ESCAPE);
            }
            assert!(writes(&mut f, 500));
        }
        let mut f = playing();
        f.key(100, Key::Scan(0x38), true);
        overlay(&mut f, 110);
        assert!(writes(&mut f, 200), "Alt+Shift+Tab is no overlay");
        tap(&mut f, 300, TAB);
        assert!(writes(&mut f, 400), "nor is Tab alone");
    }

    #[test]
    fn a_shot_shows_that_there_is_no_overlay() {
        let mut f = playing();
        overlay(&mut f, 1_000);
        f.shot(1_100); // fired before it
        f.shot(3_000); // without a press of our own it proves nothing
        assert!(!writes(&mut f, 3_100));
        f.key(3_200, W, true);
        f.key(3_300, LEFT, true);
        f.shot(3_350);
        f.key(3_400, LEFT, false);
        let after: Vec<_> = all(f).into_iter().filter(|e| e.0 > 2_000).collect();
        assert_eq!(
            after,
            [
                (3_350, Forward, true),
                (3_350, Fire, true),
                (3_400, Fire, false),
                (99_999, Forward, false)
            ]
        );
    }

    #[test]
    fn a_shot_says_nothing_about_the_chat() {
        let mut f = playing();
        tap(&mut f, 1_000, CHAT);
        tap(&mut f, 3_000, LEFT);
        f.shot(3_010);
        assert!(!writes(&mut f, 3_100));
    }

    #[test]
    fn new_binds_release_what_is_held() {
        let mut f = playing();
        f.key(100, W, true);
        f.set_keys(
            200,
            Keys {
                actions: vec![(W, Back)],
                ..keys()
            },
        );
        f.key(210, W, true); // a repeat
        f.key(300, W, false);
        tap(&mut f, 400, W);
        assert_eq!(
            all(f),
            [
                (100, Forward, true),
                (200, Forward, false),
                (400, Back, true),
                (410, Back, false)
            ]
        );
    }

    #[test]
    fn a_clock_that_goes_back_does_not_mix_up_the_events() {
        let mut f = playing();
        f.key(1_000, W, true);
        f.key(400, W, false);
        assert_eq!(all(f), [(1_000, Forward, true), (1_000, Forward, false)]);
    }

    #[test]
    fn raw_input_is_read_by_position() {
        assert_eq!(keyboard(0x11, 0), Some((W, true)));
        assert_eq!(keyboard(0x11, BREAK), Some((W, false)));
        assert_eq!(keyboard(0x1D, E0), Some((Key::Scan(0xE01D), true)));
        assert_eq!(keyboard(0xFF, 0), None);
        assert_eq!(keyboard(0, 0), None);
        assert_eq!(keyboard(0x1D, E1), None, "the pause key is not Ctrl");

        assert_eq!(buttons(0).count(), 0);
        let both: Vec<_> = buttons(0x1 | 0x8 | 0x400).collect();
        assert_eq!(both, [(LEFT, true), (Key::Mouse(2), false)]);
        let sides: Vec<_> = buttons(0x40 | 0x200).collect();
        assert_eq!(sides, [(Key::Mouse(4), true), (Key::Mouse(5), false)]);
    }
}
