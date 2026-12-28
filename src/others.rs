//! Other programs: their windows, what they put on the clipboard, and typing into them.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardOwner, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
    VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
    SW_RESTORE, SetForegroundWindow, ShowWindowAsync, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, HSTRING, PWSTR};

use rune::ClipboardContent;

use crate::desktop;

/// Marks keys that bbar sends itself.
pub const OURS: usize = 0x6262_6172;

// Windows

/// Every window that Alt+Tab shows, from front to back: its number, its title, its program and the file of that.
pub fn list() -> String {
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: `add` gets the vector back, which outlives the call.
    unsafe { _ = EnumWindows(Some(add), LPARAM(&raw mut found as isize)) };
    let mut list = String::new();
    for window in found.into_iter().filter(|&window| is_for_people(window)) {
        let title = title(window).replace(['\t', '\n', '\r'], " ");
        let Some(file) = program(window) else { continue };
        if !title.trim().is_empty() {
            list.push_str(&format!("{}\t{title}\t{}\t{file}\n", window.0 as isize, name(&file)));
        }
    }
    list
}

/// Collects windows into the `Vec` that `into` points to.
unsafe extern "system" fn add(window: HWND, into: LPARAM) -> BOOL {
    // SAFETY: both callers pass a vector that nothing else uses until they return.
    unsafe { (*(into.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

fn is_for_people(window: HWND) -> bool {
    // SAFETY: a window that is gone only makes these calls fail.
    unsafe {
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        let is_main = style & WS_EX_APPWINDOW.0 != 0 || style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0 && GetWindow(window, GW_OWNER).is_err();
        // Windows on other desktops and sleeping Store apps are visible, but nobody sees them.
        let mut cloaked = 0u32;
        _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        IsWindowVisible(window).as_bool() && is_main && cloaked == 0 && owner(window) != std::process::id()
    }
}

fn title(window: HWND) -> String {
    let mut text = [0; 512];
    // SAFETY: the call writes no more than `text` holds, and does not wait for a program that hangs.
    let len = unsafe { GetWindowTextW(window, &mut text) };
    String::from_utf16_lossy(&text[..len as usize])
}

fn owner(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: `process` outlives the call.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
    process
}

/// The file of the program behind a window.
fn program(window: HWND) -> Option<String> {
    let file = file_of(owner(window))?;
    if !file.ends_with(r"\ApplicationFrameHost.exe") {
        return Some(file);
    }
    // Windows only lends a frame to Store apps, and the app itself is in it.
    let mut inside: Vec<HWND> = Vec::new();
    // SAFETY: as in `list`.
    unsafe { _ = EnumChildWindows(Some(window), Some(add), LPARAM(&raw mut inside as isize)) };
    let frame = owner(window);
    inside.into_iter().map(owner).find(|&process| process != frame).and_then(file_of).or(Some(file))
}

fn file_of(process: u32) -> Option<String> {
    // SAFETY: the handle is closed again.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let file = file_behind(handle);
        _ = CloseHandle(handle);
        file
    }
}

pub fn file_behind(process: HANDLE) -> Option<String> {
    let mut path = [0; 1024];
    let mut len = path.len() as u32;
    // SAFETY: `len` says how much `path` holds, and a handle that is no good only makes the call fail.
    unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &raw mut len) }.ok()?;
    Some(String::from_utf16_lossy(&path[..len as usize]))
}

/// What a program calls itself, such as Visual Studio Code for `Code.exe`.
pub fn name(file: &str) -> String {
    static NAMES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);
    let mut names = NAMES.lock().unwrap_or_else(|error| error.into_inner());
    names
        .entry(file.to_owned())
        .or_insert_with(|| {
            let own = desktop::description(file).unwrap_or_default().replace(['\t', '\n', '\r'], " ");
            if own.trim().is_empty() { Path::new(file).file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { own.trim().to_owned() }
        })
        .clone()
}

pub fn switch(number: &str) {
    let Some(window) = window_of(number) else { return };
    // SAFETY: a window that is gone only makes these calls fail.
    unsafe {
        if IsIconic(window).as_bool() {
            // Without waiting for the other program, which may hang.
            _ = ShowWindowAsync(window, SW_RESTORE);
        }
        _ = SetForegroundWindow(window);
    }
}

/// Asks the window to close, as its own button does. It may ask the user back.
pub fn close(number: &str) {
    let Some(window) = window_of(number) else { return };
    // SAFETY: the message has no memory with it.
    unsafe { _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

fn window_of(number: &str) -> Option<HWND> {
    number.parse::<isize>().ok().map(|number| HWND(number as *mut _))
}

pub fn is_ours_in_front() -> bool { front() == std::process::id() }

/// How much height the display with the mouse has for windows, in the same units as the layout.
pub fn height_under_pointer() -> f32 {
    let mut at = POINT::default();
    let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut across, mut down) = (96, 96);
    // SAFETY: everything that these calls fill outlives them. A call that fails leaves its values as they are.
    unsafe {
        _ = GetCursorPos(&raw mut at);
        let display = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(display, &raw mut about).as_bool() {
            return f32::MAX;
        }
        _ = GetDpiForMonitor(display, MDT_EFFECTIVE_DPI, &raw mut across, &raw mut down);
    }
    (about.rcWork.bottom - about.rcWork.top) as f32 * 96.0 / down as f32
}

/// The program in front, or 0 for the moment between two windows.
fn front() -> u32 {
    // SAFETY: the call takes nothing.
    owner(unsafe { GetForegroundWindow() })
}

// The clipboard

/// Copies with one of these are not for histories.
const PRIVATE: [&str; 3] = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore", "CanIncludeInClipboardHistory"];

/// Asks Windows and other programs not to keep this.
pub fn private(content: ClipboardContent) -> ClipboardContent {
    // Rune takes no names with spaces, and only old programs look for the second one.
    [PRIVATE[0], PRIVATE[2]].into_iter().fold(content, |content, format| content.with_type(format, 0u32.to_le_bytes()))
}

/// Another number means that something was copied since then.
pub fn clipboard_number() -> u32 {
    // SAFETY: the call takes nothing.
    unsafe { GetClipboardSequenceNumber() }
}

pub fn empty_clipboard() {
    // SAFETY: the clipboard is only emptied and closed if it opened.
    unsafe {
        if OpenClipboard(None).is_ok() {
            _ = EmptyClipboard();
            _ = CloseClipboard();
        }
    }
}

/// Whether the program that copied this asks others not to keep it, as password managers do.
///
/// The last format can also allow it, but only programs that care set it at all.
pub fn is_private() -> bool {
    // SAFETY: the names outlive the calls, and an id that is not there is just not available.
    PRIVATE.into_iter().any(|format| unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(&HSTRING::from(format))) }.is_ok())
}

/// The name of the program that copied last.
pub fn copied_from() -> String {
    // SAFETY: the calls take nothing.
    let window = unsafe { GetClipboardOwner() }.unwrap_or_else(|_| unsafe { GetForegroundWindow() });
    program(window).map(|file| name(&file)).unwrap_or_default()
}

// Typing

fn key(code: VIRTUAL_KEY, unit: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: code, wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: OURS } } }
}

fn send(keys: &[INPUT]) {
    // SAFETY: the slice has whole inputs of the size that is passed.
    unsafe { SendInput(keys, size_of::<INPUT>() as i32) };
}

/// Lets go of keys that the user still holds from a hotkey, or `Ctrl+V` would be `Ctrl+Shift+V`.
fn release_held() {
    let is_held = |code: &VIRTUAL_KEY| {
        // SAFETY: the call takes a number.
        unsafe { GetAsyncKeyState(i32::from(code.0)) < 0 }
    };
    let ups: Vec<INPUT> = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().filter(is_held).map(|code| key(code, 0, KEYEVENTF_KEYUP)).collect();
    send(&ups);
}

/// Presses `Ctrl+V` as soon as another program is in front.
pub fn paste() {
    let start = Instant::now();
    while [0, std::process::id()].contains(&front()) {
        if start.elapsed() > Duration::from_secs(1) {
            return;
        }
        sleep(Duration::from_millis(5));
    }
    // The window gets the focus a moment before the field in it.
    sleep(Duration::from_millis(30));
    release_held();
    let none = KEYBD_EVENT_FLAGS(0);
    send(&[key(VK_CONTROL, 0, none), key(VK_V, 0, none), key(VK_V, 0, KEYEVENTF_KEYUP), key(VK_CONTROL, 0, KEYEVENTF_KEYUP)]);
}

pub fn erase(letters: usize) {
    release_held();
    let one = [key(VK_BACK, 0, KEYBD_EVENT_FLAGS(0)), key(VK_BACK, 0, KEYEVENTF_KEYUP)];
    send(&one.repeat(letters));
}

pub fn write(text: &str) {
    let keys: Vec<INPUT> = text.encode_utf16().flat_map(|unit| [key(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE), key(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]).collect();
    send(&keys);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_display_has_a_height() {
        assert!((300.0..10_000.0).contains(&height_under_pointer()));
    }

    #[test]
    fn windows_have_four_fields() {
        assert!(list().lines().all(|line| line.split('\t').count() == 4 && line.split('\t').all(|field| !field.is_empty())));
    }
}
