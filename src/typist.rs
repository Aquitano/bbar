//! Follows the keyboard in other programs, so that `"email` and a space become an address.
//!
//! What is typed never leaves this thread and is never written down. The core only keeps the last word.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL,
    VK_APPS, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HHOOK, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP,
    WM_KEYDOWN, WM_SYSKEYDOWN,
};

use crate::core::Typist;
use crate::letters::{self, Held};
use crate::others;

/// Windows repeats a key after a second at the latest. Later it is a new one, and nobody saw the old one let go.
const LONGEST_REPEAT: Duration = Duration::from_millis(1200);

pub struct Watcher {
    snippets: Sender<String>,
    thread: u32,
}

struct Watch {
    typist: Typist,
    /// Gets the number of letters that have to go and the text to put there.
    expand: Rc<dyn Fn(usize, String)>,
}

thread_local! {
    /// Windows calls the hook without a way to pass this.
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
    /// The letter that went to the app letters, and when it last came. It comes again and again until it is let go.
    static TAKEN: Cell<[Option<Instant>; 26]> = const { Cell::new([None; 26]) };
    /// Which modifier releases still need a neutral keystroke to prevent Start or the menu bar.
    static MASK_MENU: Cell<u8> = const { Cell::new(0) };
}

impl Watcher {
    pub fn start(expand: impl Fn(usize, String) + Send + 'static) -> Option<Watcher> {
        let (snippets, news) = mpsc::channel();
        let (tell, thread) = mpsc::channel();
        std::thread::spawn(move || {
            WATCH.set(Some(Watch { typist: Typist::open(), expand: Rc::new(expand) }));
            // SAFETY: the message outlives the call, which makes the queue that messages can be posted to.
            unsafe { _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE) };
            // SAFETY: the call takes nothing.
            let _ = tell.send(unsafe { GetCurrentThreadId() });
            watch(&news);
        });
        Some(Watcher { snippets, thread: thread.recv().ok()? })
    }

    /// Takes the snippets as the core writes them. Without any the keyboard is left alone.
    pub fn learn(&self, text: String) {
        let _ = self.snippets.send(text);
        self.hook_again();
    }

    /// Windows takes a hook away, without a word, when the computer was once too busy to call it in time.
    pub fn hook_again(&self) {
        // SAFETY: the message has no memory with it.
        unsafe { _ = PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)) };
    }
}

/// Windows only calls a hook while its thread waits for messages.
fn watch(news: &Receiver<String>) {
    let mut hook: Option<HHOOK> = None;
    let mut is_needed = false;
    let mut message = MSG::default();
    loop {
        if let Some(text) = news.try_iter().last() {
            is_needed = !text.is_empty();
            WATCH.with_borrow_mut(|watch| watch.as_mut().map(|watch| watch.typist.learn(&text)));
        }
        if let Some(old) = hook.take() {
            // SAFETY: a hook that is gone only makes the call fail.
            unsafe { _ = UnhookWindowsHookEx(old) };
        }
        if is_needed || letters::enabled() {
            // SAFETY: the function lives as long as the program, and the hook belongs to this thread.
            hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0) }.ok();
        }
        // SAFETY: `message` outlives the call.
        if unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 <= 0 {
            return;
        }
    }
}

unsafe extern "system" fn on_key(code: i32, event: WPARAM, info: LPARAM) -> LRESULT {
    let is_down = event.0 as u32 == WM_KEYDOWN || event.0 as u32 == WM_SYSKEYDOWN;
    if code == 0 && letters::is_on() {
        // SAFETY: Windows passes this structure with every key.
        let key = unsafe { *(info.0 as *const KBDLLHOOKSTRUCT) };
        if key.dwExtraInfo != others::OURS && is_for_letters(VIRTUAL_KEY(key.vkCode as u16), is_down) {
            return LRESULT(1);
        }
    }
    if code == 0 && is_down {
        // SAFETY: Windows passes this structure with every key.
        let key = unsafe { *(info.0 as *const KBDLLHOOKSTRUCT) };
        if key.dwExtraInfo != others::OURS && follow(&key) {
            return LRESULT(1);
        }
    }
    // SAFETY: these are the arguments of this call.
    unsafe { CallNextHookEx(None, code, event, info) }
}

/// AltGr is reported as Ctrl+Alt. Test the current layout without changing its dead-key state.
pub fn uses_altgr() -> bool {
    let mut keys = [0; 256];
    keys[VK_CONTROL.0 as usize] = 0x80;
    keys[VK_MENU.0 as usize] = 0x80;
    // SAFETY: this is the settings thread's layout. Both buffers have the documented sizes.
    unsafe {
        let layout = GetKeyboardLayout(0);
        (b'A'..=b'Z').any(|key| ToUnicodeEx(key.into(), 0, &keys, &mut [0; 8], 4, Some(layout)) != 0)
    }
}

/// The key of the app letters and a letter are for those. With Shift they pin the letter to the app in front.
fn is_for_letters(code: VIRTUAL_KEY, is_down: bool) -> bool {
    // SAFETY: the call takes a number.
    let is_held = |code: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(code.0)) < 0 };
    let (active, pin) = match letters::key() {
        Held::Modifiers(required) => {
            let down = after_event(code, is_down, is_held);
            let active = letters::matches_set(required, down);
            let released = if is_down { 0 } else { menu_bit(code) };
            // Remember both until their individual key-ups, even when Ctrl or Shift goes up first.
            if letters::is_held() && !active && letters::was_used() {
                MASK_MENU.set(required & (letters::ALT | letters::LOGO));
            }
            let mask = MASK_MENU.get();
            MASK_MENU.set(mask & down & !menu_bit(code));
            letters::held(active);
            if mask & released != 0 { return let_go(code); }
            if matches!(code, VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN) {
                return false;
            }
            (active, required & letters::SHIFT == 0 && down & letters::SHIFT != 0)
        }
        held => {
            // Never steal AltGr text, including after a change of keyboard layout.
            let (key, others) = match held {
                Held::Main => (VK_RCONTROL, [VK_LCONTROL, VK_MENU, VK_LWIN, VK_RWIN]),
                Held::Alt => (VK_RMENU, [VK_CONTROL, VK_LMENU, VK_LWIN, VK_RWIN]),
                Held::CapsLock => (VK_CAPITAL, [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]),
                Held::Key(key) => (VIRTUAL_KEY(key), [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]),
                Held::Modifiers(_) => unreachable!(),
            };
            // No hook sees a key released in an administrator's window.
            if !is_held(key) && (code != key || is_down) { letters::held(false); }
            if code == key {
                if is_down && key == VK_RMENU && is_held(VK_LCONTROL) { return false; }
                if is_down && letters::is_held() { return true; }
                letters::held(is_down);
                return !is_down && letters::was_used() && let_go(key);
            }
            if (key, code) == (VK_RMENU, VK_LCONTROL) { return false; }
            (letters::is_held() && !others.into_iter().any(is_held), is_held(VK_SHIFT))
        }
    };
    let letter = u8::try_from(code.0).ok().filter(u8::is_ascii_uppercase);
    let now = Instant::now();
    if let Some(letter) = letter {
        let mut taken = TAKEN.get();
        let last = &mut taken[(letter - b'A') as usize];
        if last.is_some_and(|last| now - last < LONGEST_REPEAT) {
            *last = is_down.then_some(now);
            TAKEN.set(taken);
            return true;
        }
    }
    if !is_down { return false; }
    let Some(letter) = letter.filter(|_| active) else {
        letters::other();
        return false;
    };
    let mut taken = TAKEN.get();
    taken[(letter - b'A') as usize] = Some(now);
    TAKEN.set(taken);
    // The next word belongs to another program.
    take("");
    letters::press(char::from(letter.to_ascii_lowercase()), pin);
    true
}

fn menu_bit(code: VIRTUAL_KEY) -> u8 {
    match code {
        VK_MENU | VK_LMENU | VK_RMENU => letters::ALT,
        VK_LWIN | VK_RWIN => letters::LOGO,
        _ => 0,
    }
}

/// Windows updates the asynchronous state only after this hook returns.
fn after_event(code: VIRTUAL_KEY, is_down: bool, before: impl Fn(VIRTUAL_KEY) -> bool) -> u8 {
    let down = |key| if key == code { is_down } else { before(key) };
    let pair = |both, left, right| if code == both { is_down } else { down(left) || down(right) };
    letters::modifiers(pair(VK_CONTROL, VK_LCONTROL, VK_RCONTROL), pair(VK_MENU, VK_LMENU, VK_RMENU),
        pair(VK_SHIFT, VK_LSHIFT, VK_RSHIFT), down(VK_LWIN) || down(VK_RWIN))
}

/// Takes back what the key does by itself. Returns whether that already let go of it.
fn let_go(key: VIRTUAL_KEY) -> bool {
    match key {
        // It has turned the capitals on or off, and does so again. For Windows it is still down here, so it has to go up first.
        VK_CAPITAL => others::send_keys(&[(VK_CAPITAL, false), (VK_CAPITAL, true), (VK_CAPITAL, false)]),
        // Win and Menu would open something after a consumed letter.
        VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN | VK_APPS => others::send_keys(&[(others::UNUSED, true), (others::UNUSED, false), (key, false)]),
        _ => return false,
    }
    true
}

/// Returns whether the key must not reach the other program.
fn follow(key: &KBDLLHOOKSTRUCT) -> bool {
    let code = VIRTUAL_KEY(key.vkCode as u16);
    let is_modifier = [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN, VK_CAPITAL].contains(&code);
    if is_modifier {
        return false;
    }
    // SAFETY: the call takes a number. The low bit says that the button was pressed since the last call.
    let is_clicked = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } != 0;
    if is_clicked {
        take("");
    }
    take(&letter(key, code))
}

/// Passes a letter on, and puts a text in the place of a keyword. Returns whether it did.
fn take(letter: &str) -> bool {
    let expansion = WATCH.with_borrow_mut(|watch| watch.as_mut().and_then(|watch| Some((watch.typist.key(letter)?, watch.expand.clone()))));
    let Some(((letters, text), expand)) = expansion else { return false };
    // Outside of the borrow: Windows calls the hook again for the next key while this one still sends its own.
    expand(letters, text);
    true
}

/// The letter that a key writes, `\u{8}` for Backspace, or nothing for keys that write none.
fn letter(key: &KBDLLHOOKSTRUCT, code: VIRTUAL_KEY) -> String {
    let is_held = |code: VIRTUAL_KEY| {
        // SAFETY: the call takes a number.
        unsafe { GetAsyncKeyState(i32::from(code.0)) < 0 }
    };
    let (ctrl, alt) = (is_held(VK_CONTROL), is_held(VK_MENU));
    // AltGr is both, and writes letters.
    if ctrl != alt || is_held(VK_LWIN) || is_held(VK_RWIN) || others::is_ours_in_front() {
        return String::new();
    }
    if code == VK_BACK {
        return "\u{8}".to_owned();
    }
    if code == VK_SPACE {
        return " ".to_owned();
    }
    let mut state = [0u8; 256];
    for (held, code) in [(is_held(VK_SHIFT), VK_SHIFT), (ctrl, VK_CONTROL), (alt, VK_MENU)] {
        state[code.0 as usize] = if held { 0x80 } else { 0 };
    }
    let mut text = [0u16; 8];
    // SAFETY: the arrays have the sizes that Windows expects.
    let len = unsafe {
        state[VK_CAPITAL.0 as usize] = (GetKeyState(i32::from(VK_CAPITAL.0)) & 1) as u8;
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        /// Leaves an accent that waits for its letter alone.
        const KEEP_STATE: u32 = 4;
        ToUnicodeEx(key.vkCode, key.scanCode, &state, &mut text, KEEP_STATE, Some(layout))
    };
    if len <= 0 { String::new() } else { String::from_utf16_lossy(&text[..len as usize]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyper_starts_on_the_last_down_and_ends_on_the_first_up() {
        let keys = [VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN];
        for a in keys { for b in keys { for c in keys {
            if a == b || b == c || a == c { continue; }
            let d = keys.into_iter().find(|k| ![a, b, c].contains(k)).unwrap();
            let order = [a, b, c, d];
            for (i, code) in order.into_iter().enumerate() {
                assert_eq!(letters::matches_set(15, after_event(code, true, |k| order[..i].contains(&k))), i == 3);
                assert!(!letters::matches_set(15, after_event(code, false, |k| order[i..].contains(&k))));
            }
        }}}
        // No time needs to pass between the remapper's events. Later the OS
        // snapshot recovers even if the hook saw no releases on the lock screen.
        let letter = VIRTUAL_KEY(b'A'.into());
        assert!(letters::matches_set(15, after_event(letter, true, |k| keys.contains(&k))));
        assert!(!letters::matches_set(15, after_event(letter, true, |_| false)));
    }

    #[test]
    fn a_key_that_comes_while_a_text_is_sent_does_not_end_bbar() {
        let mut typist = Typist::open();
        typist.learn("a\ttext\n");
        WATCH.set(Some(Watch { typist, expand: Rc::new(|_, _| assert!(!take("x"))) }));
        assert!(!take("\"") && !take("a") && take(" "));
    }
}
