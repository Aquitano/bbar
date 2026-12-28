//! Follows the keyboard in other programs, so that `"email` and a space become an address.
//!
//! What is typed never leaves this thread and is never written down. The core only keeps the last word.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HHOOK, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP,
    WM_KEYDOWN, WM_SYSKEYDOWN,
};

use crate::core::Typist;
use crate::others;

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
        if is_needed {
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
    fn a_key_that_comes_while_a_text_is_sent_does_not_end_bbar() {
        let mut typist = Typist::open();
        typist.learn("a\ttext\n");
        WATCH.set(Some(Watch { typist, expand: Rc::new(|_, _| assert!(!take("x"))) }));
        assert!(!take("\"") && !take("a") && take(" "));
    }
}
