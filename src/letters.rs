//! App letters: while a key is held, usually Right Ctrl or Right Command, a letter switches to an open app.
//!
//! The keyboard hooks of both systems call this, so nothing here may wait. The core decides which app a letter means.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::SeqCst};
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
static IS_HELD: AtomicBool = AtomicBool::new(false);
static KEY: AtomicU8 = AtomicU8::new(0);
/// Whether the key did something since it is down. Otherwise it is an ordinary press of it.
static WAS_USED: AtomicBool = AtomicBool::new(false);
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
                Job::Peek(turn) if TURN.load(SeqCst) != turn => {}
                Job::Peek(_) => {
                    WAS_USED.store(true, SeqCst);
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
    KEY.store(match key { "ralt" | "ropt" => 1, "caps" => 2, _ => 0 }, SeqCst);
    IS_ON.store(is_on, SeqCst);
}

pub fn key() -> Held {
    match KEY.load(SeqCst) {
        1 => Held::Alt,
        #[cfg(windows)]
        2 => Held::CapsLock,
        _ => Held::Main,
    }
}

/// Whether the key did something, once after it is let go.
#[cfg(windows)]
pub fn was_used() -> bool {
    WAS_USED.swap(false, SeqCst)
}

pub fn is_on() -> bool {
    IS_ON.load(SeqCst)
}

pub fn is_held() -> bool {
    IS_HELD.load(SeqCst)
}

/// The key itself. A key that stays down comes again and again.
pub fn held(is_down: bool) {
    if IS_HELD.swap(is_down, SeqCst) == is_down || !is_on() {
        return;
    }
    TURN.fetch_add(1, SeqCst);
    if is_down {
        WAS_USED.store(false, SeqCst);
        peek();
    } else {
        add(Job::Release);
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
    WAS_USED.store(true, SeqCst);
    add(Job::Press(letter, is_pin));
}

/// Any other key. The key is held for a shortcut of the program in front then, such as Ctrl+Left.
pub fn other() {
    TURN.fetch_add(1, SeqCst);
}
