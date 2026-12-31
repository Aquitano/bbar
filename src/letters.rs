//! App letters: while a key is held, usually Right Ctrl or Right Command, a letter switches to an open app.
//!
//! The keyboard hooks of both systems call this, so nothing here may wait. The core decides which app a letter means.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use crate::others;

/// Holding the key this long without another one shows the list.
const PEEK: Duration = Duration::from_millis(350);

/// The key to hold.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Right Ctrl, or Right Command on a Mac.
    Main,
    /// Right Alt, or Right Option on a Mac.
    Alt,
    #[cfg(windows)]
    CapsLock,
    /// A user-recorded native key or a combination of modifiers.
    Key(u16),
    Modifiers(u8),
}

enum Job {
    /// Shows the list, if no key came since this turn.
    Peek(u32),
    Press(char, bool),
    Release,
}

/// One thread does them all, so that they arrive in the order of the keys.
static JOBS: OnceLock<Sender<Job>> = OnceLock::new();
static IS_ON: AtomicBool = AtomicBool::new(false);
static HOLD: Hold = Hold(AtomicU8::new(0));
static KEY: AtomicU16 = AtomicU16::new(0);
static RECORDING: AtomicBool = AtomicBool::new(false);
/// Changes with every key, so that a list that waits knows it is not wanted anymore.
static TURN: AtomicU32 = AtomicU32::new(0);

pub fn start(tell: impl Fn(&'static str, String) + Send + 'static) {
    let (jobs, news) = mpsc::channel();
    _ = JOBS.set(jobs);
    std::thread::spawn(move || {
        // The window in front before the list came, because then it is the list.
        let mut before = None;
        for job in news {
            match job {
                Job::Peek(turn) if TURN.load(SeqCst) != turn || !is_held() => {}
                Job::Peek(_) => {
                    used();
                    before = others::front();
                    tell("letters", others::apps());
                }
                Job::Press(letter, is_pin) => tell(if is_pin { "letter-pin" } else { "letter" }, {
                    let front = others::front().or_else(|| before.clone()).unwrap_or_default();
                    format!("{letter}\t{front}\n{}", others::apps())
                }),
                Job::Release => {
                    before = None;
                    tell("letters-release", String::new());
                }
            }
        }
    });
}

fn add(job: Job) {
    if let Some(jobs) = JOBS.get() {
        _ = jobs.send(job);
    }
}

/// `key` is one of `letters_keys` in `core/letters.blood`.
pub fn turn(is_on: bool, key: &str) {
    // A native key fits in the low byte. A set of modifiers goes in the high byte.
    let code = match key {
        "ralt" | "ropt" => 1,
        "caps" => 2,
        _ => key.strip_prefix("custom:").map_or(0, custom_code),
    };
    if KEY.swap(code, SeqCst) != code || !is_on {
        held(false);
    }
    IS_ON.store(is_on, SeqCst);
}

pub fn recording(active: bool) {
    RECORDING.store(active, SeqCst);
    if active { held(false); }
}

pub fn key() -> Held {
    match KEY.load(SeqCst) {
        1 => Held::Alt,
        #[cfg(windows)]
        2 => Held::CapsLock,
        0..=2 => Held::Main,
        code if code > 255 => Held::Modifiers((code >> 8) as u8),
        code => Held::Key(code),
    }
}

pub const CTRL: u8 = 1;
pub const ALT: u8 = 2;
pub const SHIFT: u8 = 4;
pub const LOGO: u8 = 8;
const MODIFIERS: [(u8, &str); 4] = [(CTRL, "ctrl"), (ALT, "alt"), (SHIFT, "shift"), (LOGO, "super")];

pub fn modifiers(ctrl: bool, alt: bool, shift: bool, logo: bool) -> u8 {
    u8::from(ctrl) | (u8::from(alt) << 1) | (u8::from(shift) << 2) | (u8::from(logo) << 3)
}

pub fn modifier_names(mask: u8) -> String {
    MODIFIERS.iter().filter_map(|(bit, name)| (mask & bit != 0).then_some(*name)).collect::<Vec<_>>().join("+")
}

/// Extra Shift pins a letter. Shift sent by a Hyper remapper is part of the key.
pub fn matches_set(required: u8, down: u8) -> bool {
    down == required || down == required | SHIFT
}

fn custom_code(key: &str) -> u16 {
    if key.contains('+') {
        let mask: u8 = MODIFIERS.iter().filter(|(_, name)| key.split('+').any(|part| part == *name)).map(|(bit, _)| bit).sum();
        return if mask.count_ones() >= 2 && modifier_names(mask) == key { u16::from(mask) << 8 } else { 0 };
    }
    match key {
        #[cfg(windows)]
        "insert" => 45,
        #[cfg(windows)]
        "pause" => 19,
        #[cfg(windows)]
        "contextmenu" => 93,
        #[cfg(target_os = "macos")]
        "insert" => 114, // Help on an extended Apple keyboard.
        #[cfg(target_os = "macos")]
        "contextmenu" => 110,
        _ => {
            let Some(number) = key.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) else { return 0 };
            #[cfg(windows)]
            return if (1..=24).contains(&number) { 111 + number } else { 0 };
            #[cfg(target_os = "macos")]
            return [0, 122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90].get(number as usize).copied().unwrap_or(0);
        }
    }
}

/// The hook and the overview timer can both claim a press. Only the first
/// one needs to block system shortcuts, and neither can claim it after release.
#[derive(Default)]
struct Hold(AtomicU8);

impl Hold {
    const UP: u8 = 0;
    const WAITING: u8 = 1;
    const USED: u8 = 2;

    fn start(&self) -> bool {
        self.0.compare_exchange(Self::UP, Self::WAITING, SeqCst, SeqCst).is_ok()
    }

    fn take(&self) -> bool {
        self.0.compare_exchange(Self::WAITING, Self::USED, SeqCst, SeqCst).is_ok()
    }

    fn release(&self) -> Option<bool> {
        match self.0.swap(Self::UP, SeqCst) {
            Self::UP => None,
            state => Some(state == Self::USED),
        }
    }
}

fn used() {
    #[cfg(target_os = "macos")]
    HOLD.take();
    // Before any modifier goes up, prevent Office, Start, menus and layout changes.
    #[cfg(windows)]
    if HOLD.take() && matches!(key(), Held::Modifiers(_) | Held::Alt) {
        others::send_keys(&[(others::UNUSED, true), (others::UNUSED, false)]);
    }
}

pub fn enabled() -> bool {
    IS_ON.load(SeqCst)
}

pub fn is_on() -> bool {
    enabled() && !RECORDING.load(SeqCst)
}

pub fn is_held() -> bool {
    HOLD.0.load(SeqCst) != Hold::UP
}

/// Returns whether a released key was used. Repeats and stray releases do nothing.
pub fn held(is_down: bool) -> Option<bool> {
    if is_down {
        if is_on() && HOLD.start() {
            TURN.fetch_add(1, SeqCst);
            peek();
            #[cfg(windows)]
            if matches!(key(), Held::Key(_)) {
                std::thread::spawn(|| {
                    // GetAsyncKeyState never reports a down event that the hook swallowed.
                    while is_held() && matches!(key(), Held::Key(_)) {
                        let turn = TURN.load(SeqCst);
                        if !others::can_follow_keys() && TURN.load(SeqCst) == turn {
                            held(false);
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                });
            }
        }
        None
    } else {
        let used = HOLD.release()?;
        TURN.fetch_add(1, SeqCst);
        add(Job::Release);
        Some(used)
    }
}

/// Shows the list in a moment if the key is still held then, and no other key came.
pub fn peek() {
    if !is_held() {
        return;
    }
    let turn = TURN.load(SeqCst);
    std::thread::spawn(move || {
        std::thread::sleep(PEEK);
        add(Job::Peek(turn));
    });
}

pub fn press(letter: char, is_pin: bool) {
    other();
    used();
    add(Job::Press(letter, is_pin));
}

/// Any other key. The key is held for a shortcut of the program in front then, such as Ctrl+Left.
pub fn other() {
    TURN.fetch_add(1, SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_short_unused_press_is_replayed() {
        let hold = Hold::default();
        for used in [false, true] {
            assert!(hold.start());
            assert!(!hold.start()); // key repeat
            if used {
                assert!(hold.take()); // letter or delayed overview masks the set
                assert!(!hold.take()); // no second mask or tap
            }
            assert_eq!(hold.release(), Some(used));
            assert_eq!(hold.release(), None);
            assert!(!hold.take()); // a late timer cannot consume a release
        }
    }
}
