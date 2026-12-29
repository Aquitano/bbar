//! Follows the keyboard in other programs, so that `"email` and a space become an address.
//!
//! What is typed never leaves this thread and is never written down. The core only keeps the last word.

use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use core_foundation::runloop::{CFRunLoop, CFRunLoopSource, kCFRunLoopDefaultMode};
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType, EventField};
use core_graphics::sys::CGEventRef;
use foreign_types::ForeignType;

use crate::core::Typist;
use crate::others;

/// How often to look for new snippets, for the permission, and whether macOS still passes the keys on.
const OFTEN: Duration = Duration::from_secs(1);

pub struct Watcher {
    snippets: Sender<String>,
}

impl Watcher {
    pub fn start(expand: impl Fn(usize, String) + Send + 'static) -> Option<Watcher> {
        let (snippets, news) = mpsc::channel();
        std::thread::spawn(move || watch(&news, &expand));
        Some(Watcher { snippets })
    }

    /// Takes the snippets as the core writes them. Without any the keyboard is left alone.
    pub fn learn(&self, text: String) {
        let _ = self.snippets.send(text);
    }

    /// The thread sees to that by itself.
    pub fn hook_again(&self) {}
}

fn watch(news: &Receiver<String>, expand: &dyn Fn(usize, String)) {
    let typist = RefCell::new(Typist::open());
    let keys = CFRunLoop::get_current();
    let mut tap: Option<(CGEventTap, CFRunLoopSource)> = None;
    let mut is_needed = false;
    loop {
        // The user can give the permission at any time.
        if is_needed && tap.is_none() && others::can_paste() {
            tap = listen(&typist, expand);
            if let Some((_, source)) = &tap {
                // SAFETY: the name of the mode is a constant.
                keys.add_source(source, unsafe { kCFRunLoopDefaultMode });
            }
        }
        let patience = if let Some((tap, _)) = &tap {
            // macOS stops a tap that was too slow once.
            tap.enable();
            // SAFETY: as above. The keys come in while this runs.
            CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, OFTEN, false);
            Duration::ZERO
        } else if is_needed {
            OFTEN
        } else {
            Duration::MAX
        };
        match news.recv_timeout(patience) {
            Ok(text) => {
                is_needed = !text.is_empty();
                typist.borrow_mut().learn(&text);
                if !is_needed && let Some((_, source)) = &tap {
                    // SAFETY: as above.
                    keys.remove_source(source, unsafe { kCFRunLoopDefaultMode });
                    tap = None;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Only listens. A tap that could hold keys back would stop the whole keyboard whenever bbar hangs.
fn listen<'a>(typist: &'a RefCell<Typist>, expand: &'a dyn Fn(usize, String)) -> Option<(CGEventTap<'a>, CFRunLoopSource)> {
    let events = vec![CGEventType::KeyDown, CGEventType::LeftMouseDown, CGEventType::RightMouseDown];
    let tap = CGEventTap::new(CGEventTapLocation::Session, CGEventTapPlacement::HeadInsertEventTap, CGEventTapOptions::ListenOnly, events, |_, kind, event| {
        // The others say that macOS stopped the tap, and have no event with them.
        let is_input = matches!(kind, CGEventType::KeyDown | CGEventType::LeftMouseDown | CGEventType::RightMouseDown);
        if !is_input || event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == others::OURS {
            return None;
        }
        let letter = if matches!(kind, CGEventType::KeyDown) { letter(event) } else { String::new() };
        let expansion = typist.borrow_mut().key(&letter);
        if let Some((letters, text)) = expansion {
            // The space behind the keyword is still on its way to the other program, and has to go, too.
            std::thread::sleep(Duration::from_millis(10));
            expand(letters + 1, text);
        }
        None
    })
    .ok()?;
    let source = tap.mach_port.create_runloop_source(0).ok()?;
    Some((tap, source))
}

/// The letter that a key writes, `\u{8}` for Backspace, or nothing for keys that write none.
fn letter(event: &CGEvent) -> String {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventKeyboardGetUnicodeString(event: CGEventRef, most: usize, len: *mut usize, text: *mut u16);
    }
    if event.get_flags().intersects(CGEventFlags::CGEventFlagCommand | CGEventFlags::CGEventFlagControl) || others::is_ours_in_front() {
        return String::new();
    }
    if event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) == i64::from(others::BACKSPACE) {
        return "\u{8}".to_owned();
    }
    let (mut text, mut len) = ([0; 8], 0);
    // SAFETY: the call writes no more than `text` holds.
    unsafe { CGEventKeyboardGetUnicodeString(event.as_ptr(), text.len(), &raw mut len, text.as_mut_ptr()) };
    let text = String::from_utf16_lossy(&text[..len.min(text.len())]);
    // Arrows and function keys have letters that nobody sees.
    if text.contains(|letter| matches!(letter, '\u{7f}' | '\u{f700}'..='\u{f8ff}')) { String::new() } else { text }
}
