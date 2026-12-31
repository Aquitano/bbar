//! Other programs: their windows, what they put on the clipboard, and typing into them.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::Security::{GetSidSubAuthority, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardOwner, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW};
use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_APPS, VK_BACK, VK_CONTROL, VK_INSERT, VK_LWIN, VK_MENU, VK_RMENU, VK_RWIN,
    VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOTOWNER, GetAncestor, EnumChildWindows, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
    SW_RESTORE, SetForegroundWindow, ShowWindowAsync, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, HSTRING, PWSTR};

use rune::ClipboardContent;
use rune::clipboard::clipboard_read_format;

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

/// On a Mac there are also apps without a window here.
pub fn apps() -> String {
    list()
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
        // Some programs give their window an owner that nobody ever sees.
        let has_owner = GetWindow(window, GW_OWNER).is_ok_and(|owner| IsWindowVisible(owner).as_bool());
        let is_main = style & WS_EX_APPWINDOW.0 != 0 || style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0 && !has_owner;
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
        earn_front();
        _ = SetForegroundWindow(window);
    }
}

/// Windows only lets the program of the last input choose what comes to the front, and a key that a hook took is none.
/// This is a mouse that does not move.
pub fn earn_front() {
    // SAFETY: the input outlives the call.
    unsafe { _ = SendInput(&[INPUT { r#type: INPUT_MOUSE, ..INPUT::default() }], size_of::<INPUT>() as i32) };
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

pub fn is_ours_in_front() -> bool {
    // SAFETY: the call takes nothing.
    owner(unsafe { GetForegroundWindow() }) == std::process::id()
}

/// The taskbar, what opens from it, and the Start menu. They are only in front on the way to something else.
const PASSING: [&str; 5] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "NotifyIconOverflowWindow", "TopLevelWindowForOverflowXamlIsland", "Windows.UI.Core.CoreWindow"];

/// The number of the window in front, unless it is ours. There is none for the moment between two windows.
pub fn in_front() -> Option<isize> {
    // SAFETY: the call takes nothing.
    let window = unsafe { GetForegroundWindow() };
    (!window.is_invalid() && owner(window) != std::process::id()).then_some(window.0 as isize)
}

/// The number in `list` of the window in front, also while a dialog of it is open.
pub fn front() -> Option<String> {
    // SAFETY: a window that is gone only makes the call fail.
    let main = |window: isize| unsafe { GetAncestor(HWND(window as *mut _), GA_ROOTOWNER) };
    in_front().map(|window| (main(window).0 as isize).to_string())
}

pub fn is_there(window: isize) -> bool {
    // SAFETY: a window that is gone only makes the call fail.
    unsafe { IsWindowVisible(HWND(window as *mut _)) }.as_bool()
}

/// Whether a window is one that people work in.
pub fn stays(window: isize) -> bool {
    let mut class = [0; 64];
    // SAFETY: the call writes no more than `class` holds, and a window that is gone only makes it fail.
    let len = unsafe { GetClassNameW(HWND(window as *mut _), &mut class) };
    !PASSING.contains(&String::from_utf16_lossy(&class[..len as usize]).as_str())
}

/// How much a process may do: 0x2000 for most, and 0x3000 for an administrator.
fn rights(process: u32) -> Option<u32> {
    // SAFETY: the handles are closed again, and `label` has room for the structure and the id that it points to.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(handle, TOKEN_QUERY, &raw mut token);
        _ = CloseHandle(handle);
        opened.ok()?;
        let mut label = [0u64; 16];
        let read = GetTokenInformation(token, TokenIntegrityLevel, Some(label.as_mut_ptr().cast()), size_of_val(&label) as u32, &mut 0);
        _ = CloseHandle(token);
        read.ok()?;
        Some(*GetSidSubAuthority((*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid, 0))
    }
}

/// A suppressed key has no asynchronous state. Cancel it if the foreground
/// moves to a desktop or app where our keyboard hook will miss its release.
pub fn can_follow_keys() -> bool {
    // SAFETY: the foreground window may be null while the desktop is locked.
    let window = unsafe { GetForegroundWindow() };
    !window.is_invalid() && rights(owner(window)) <= rights(std::process::id())
}

/// Why Windows would drop the keys for a window without a word: its program has more rights than bbar.
pub fn refusal(window: isize) -> Option<String> {
    let window = HWND(window as *mut _);
    (rights(owner(window)) > rights(std::process::id())).then(|| {
        let name = program(window).map_or_else(|| "This program".to_owned(), |file| name(&file));
        format!("{name} has administrator rights. Press Ctrl+V there yourself")
    })
}

/// How much height the display with the mouse has for windows, in the same units as the layout, and its scale.
pub fn display_under_pointer() -> (f32, f32) {
    let mut at = POINT::default();
    let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut across, mut down) = (96, 96);
    // SAFETY: everything that these calls fill outlives them. A call that fails leaves its values as they are.
    unsafe {
        _ = GetCursorPos(&raw mut at);
        let display = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(display, &raw mut about).as_bool() {
            return (f32::MAX, 1.0);
        }
        _ = GetDpiForMonitor(display, MDT_EFFECTIVE_DPI, &raw mut across, &raw mut down);
    }
    let scale = down as f32 / 96.0;
    ((about.rcWork.bottom - about.rcWork.top) as f32 / scale, scale)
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

/// Empties the clipboard if it still has this number.
pub fn empty_clipboard(number: u32) {
    for _ in 0..10 {
        // SAFETY: the clipboard is only emptied and closed if it opened.
        unsafe {
            if OpenClipboard(None).is_ok() {
                // Whoever had it open may have copied something.
                if clipboard_number() == number {
                    _ = EmptyClipboard();
                }
                _ = CloseClipboard();
                return;
            }
        }
        sleep(Duration::from_millis(10));
    }
}

/// Whether the program that copied this asks others not to keep it, as password managers do.
pub fn is_private() -> bool {
    // SAFETY: the names outlive the calls, and an id that is not there is just not available.
    let is_there = |format: &&str| unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(&HSTRING::from(*format))) }.is_ok();
    // The last one can also allow it, with a 1.
    let is_allowed = || clipboard_read_format(PRIVATE[2]).is_some_and(|value| value.starts_with(&1u32.to_le_bytes()));
    PRIVATE[..2].iter().any(is_there) || is_there(&PRIVATE[2]) && !is_allowed()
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

/// A key that no keyboard has and Windows gives no meaning.
pub const UNUSED: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Presses keys, and lets go of those with `false`.
pub fn send_keys(keys: &[(VIRTUAL_KEY, bool)]) {
    let flags = |code, is_down: bool| if is_down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP } | if matches!(code, VK_RMENU | VK_LWIN | VK_RWIN | VK_APPS | VK_INSERT) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) };
    send(&keys.iter().map(|&(code, is_down)| key(code, 0, flags(code, is_down))).collect::<Vec<_>>());
}

/// Lets go of keys that the user still holds from a hotkey, or `Ctrl+V` would be `Ctrl+Shift+V`.
fn release_held() {
    let is_held = |code: &VIRTUAL_KEY| {
        // SAFETY: the call takes a number.
        unsafe { GetAsyncKeyState(i32::from(code.0)) < 0 }
    };
    let ups: Vec<INPUT> = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().filter(is_held).map(|code| key(code, 0, KEYEVENTF_KEYUP)).collect();
    if !ups.is_empty() {
        // Alt or Win on its own opens a menu, so another key has to come before it is let go.
        send(&[key(UNUSED, 0, KEYBD_EVENT_FLAGS(0)), key(UNUSED, 0, KEYEVENTF_KEYUP)]);
        send(&ups);
    }
}

/// Presses `Ctrl+V` once the window with this number is in front, or without a number the first one that is.
/// If the user has gone somewhere else, nothing happens.
pub fn paste(target: Option<isize>) {
    let start = Instant::now();
    let window = loop {
        if let Some(window) = in_front().filter(|&window| target.map_or_else(|| stays(window), |target| target == window)) {
            break window;
        }
        if start.elapsed() > Duration::from_secs(1) {
            return;
        }
        sleep(Duration::from_millis(5));
    };
    // The window gets the focus a moment before the field in it.
    sleep(Duration::from_millis(30));
    if in_front() != Some(window) {
        return;
    }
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
        let (height, scale) = display_under_pointer();
        assert!((300.0..10_000.0).contains(&height) && (1.0..=5.0).contains(&scale));
    }

    #[test]
    fn rights_can_be_compared() {
        assert!(rights(std::process::id()).is_some_and(|rights| (0x1000..=0x4000).contains(&rights)));
    }

    #[test]
    fn windows_have_four_fields() {
        assert!(list().lines().all(|line| line.split('\t').count() == 4 && line.split('\t').all(|field| !field.is_empty())));
    }
}
