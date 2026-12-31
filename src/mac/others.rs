//! Other programs: their windows, what they put on the clipboard, and typing into them.

use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::display::CGWarpMouseCursorPosition;
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation, EventField};
use core_graphics::geometry::CGPoint;
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::window::{copy_window_info, kCGWindowBounds, kCGWindowLayer, kCGWindowListExcludeDesktopElements, kCGWindowListOptionOnScreenOnly, kCGWindowNumber, kCGWindowOwnerName, kCGWindowOwnerPID};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplicationActivationOptions, NSApplicationActivationPolicy, NSEvent, NSPasteboard, NSRunningApplication, NSScreen, NSWorkspace};
use rune::ClipboardContent;

use crate::{desktop, processes, state};

/// Marks keys that bbar sends itself.
pub const OURS: i64 = 0x6262_6172;

/// The numbers of two keys.
pub const BACKSPACE: u16 = 0x33;
const V: u16 = 0x09;

// Windows

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightPostEventAccess() -> bool;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
    fn AXUIElementCreateApplication(process: i32) -> CFTypeRef;
    fn AXUIElementCreateSystemWide() -> CFTypeRef;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(element: CFTypeRef, name: CFStringRef, value: *mut CFTypeRef) -> i32;
    fn AXUIElementSetAttributeValue(element: CFTypeRef, name: CFStringRef, value: CFTypeRef) -> i32;
    fn AXUIElementPerformAction(element: CFTypeRef, name: CFStringRef) -> i32;
}

/// Asks an element for the number of its window. Nothing in Apple's documentation does, so this looks for the function when
/// it is needed, or bbar would not even start on a macOS without it.
fn number_of(window: &Element) -> Option<i32> {
    // SAFETY: every macOS that has this function has it with these arguments, and `number` outlives the call.
    unsafe {
        let found = libc::dlsym(libc::RTLD_DEFAULT, c"_AXUIElementGetWindow".as_ptr());
        let ask = std::mem::transmute::<*mut libc::c_void, Option<unsafe extern "C" fn(CFTypeRef, *mut u32) -> i32>>(found)?;
        let mut number = 0;
        (ask(window.0.as_CFTypeRef(), &raw mut number) == 0).then_some(number as i32)
    }
}

/// Something on the screen of another program. Without the Accessibility permission every call only fails.
struct Element(CFType);

impl Element {
    fn program(process: i32) -> Element {
        // SAFETY: both calls make an element that is ours. The time set on the second one counts for all elements.
        unsafe {
            let all = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide());
            // A program that hangs must not stop bbar for the 6 seconds that macOS would wait.
            AXUIElementSetMessagingTimeout(all.as_CFTypeRef(), 0.2);
            Element(CFType::wrap_under_create_rule(AXUIElementCreateApplication(process)))
        }
    }

    fn get(&self, name: &str) -> Option<CFType> {
        let mut value = std::ptr::null();
        // SAFETY: `value` outlives the call, and what is copied belongs to the caller.
        unsafe {
            let error = AXUIElementCopyAttributeValue(self.0.as_CFTypeRef(), CFString::new(name).as_concrete_TypeRef(), &raw mut value);
            (error == 0 && !value.is_null()).then(|| CFType::wrap_under_create_rule(value))
        }
    }

    fn turn_on(&self, name: &str) {
        // SAFETY: everything outlives the call.
        unsafe { AXUIElementSetAttributeValue(self.0.as_CFTypeRef(), CFString::new(name).as_concrete_TypeRef(), CFBoolean::true_value().as_CFTypeRef()) };
    }

    fn perform(&self, name: &str) {
        // SAFETY: as above.
        unsafe { AXUIElementPerformAction(self.0.as_CFTypeRef(), CFString::new(name).as_concrete_TypeRef()) };
    }

    /// The windows of a program with their numbers.
    fn windows(&self) -> Vec<(i32, Element)> {
        let Some(windows) = self.get("AXWindows").and_then(|windows| windows.downcast::<CFArray>()) else { return Vec::new() };
        windows
            .iter()
            .filter_map(|window| {
                // SAFETY: the array holds elements, and keeps them until they are held here.
                let window = Element(unsafe { CFType::wrap_under_get_rule(*window) });
                Some((number_of(&window)?, window))
            })
            .collect()
    }
}

/// The number, the process and the program of every window on the screen, from front to back.
fn on_screen() -> Vec<(i32, i32, String)> {
    let Some(windows) = copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, 0) else { return Vec::new() };
    windows
        .iter()
        .filter_map(|window| {
            // SAFETY: the list is made of dictionaries, and the names in them are constants.
            let (window, [layer, number, owner, name]) = unsafe {
                let names = [kCGWindowLayer, kCGWindowNumber, kCGWindowOwnerPID, kCGWindowOwnerName];
                (CFDictionary::<CFString, CFType>::wrap_under_get_rule((*window).cast()), names.map(|name| CFString::wrap_under_get_rule(name)))
            };
            let value = |name| window.find(name).and_then(|value| value.downcast::<CFNumber>())?.to_i32();
            // Menus, the Dock and the like are on other layers.
            let owner = value(&owner).filter(|&owner| value(&layer) == Some(0) && owner != std::process::id() as i32)?;
            Some((value(&number)?, owner, window.find(&name)?.downcast::<CFString>()?.to_string()))
        })
        .collect()
}

/// Every window on the screen, from front to back: its number, its title, its program and the file of that.
pub fn list() -> String {
    let mut list = String::new();
    let mut programs = std::collections::HashMap::new();
    let can_read_titles = is_trusted(false);
    for (number, owner, name) in on_screen() {
        let Some((file, windows)) = programs.entry(owner).or_insert_with(|| {
            let file = processes::file_of(owner)?;
            let windows = if can_read_titles { Element::program(owner).windows() } else { Vec::new() };
            Some((file, windows))
        }) else { continue };
        let title = windows.iter().find(|(its, _)| *its == number).and_then(|(_, window)| window.get("AXTitle")?.downcast::<CFString>());
        let title = title.map(|title| title.to_string()).filter(|title| !title.trim().is_empty()).unwrap_or_else(|| name.clone());
        let [title, name] = [title, name].map(|text| text.replace(['\t', '\n', '\r'], " "));
        list.push_str(&format!("{number}\t{title}\t{name}\t{file}\n"));
    }
    list
}

/// Every window as in `list`, and then the open apps that have none here, because they are hidden, minimized or on another
/// Space. Those have the number of their process, below zero.
pub fn apps() -> String {
    let mut list = list();
    let here: std::collections::HashSet<i32> = on_screen().into_iter().map(|(_, owner, _)| owner).collect();
    for app in NSWorkspace::sharedWorkspace().runningApplications().iter() {
        let process = app.processIdentifier();
        if app.activationPolicy() != NSApplicationActivationPolicy::Regular || process <= 0 || process == std::process::id() as i32 || here.contains(&process) {
            continue;
        }
        let (Some(name), Some(file)) = (app.localizedName(), processes::file_of(process)) else { continue };
        let name = name.to_string().replace(['\t', '\n', '\r'], " ");
        list.push_str(&format!("-{process}\t{name}\t{name}\t{file}\n"));
    }
    list
}

/// Finds a window again and does something with it and its program, on a thread that may wait for that program.
fn with_window(number: &str, work: fn(i32, Element, Option<Element>)) {
    let Ok(number) = number.parse::<i32>() else { return };
    std::thread::spawn(move || {
        let Some((_, owner, _)) = on_screen().into_iter().find(|(its, _, _)| *its == number) else { return };
        let program = Element::program(owner);
        let window = program.windows().into_iter().find(|(its, _)| *its == number).map(|(_, window)| window);
        work(owner, program, window);
    });
}

/// Without Accessibility this brings the program to the front, with the window that it used last.
pub fn switch(number: &str) {
    if let Some(process) = number.strip_prefix('-').and_then(|process| process.parse().ok()) {
        // As a click in the Dock does, which also goes to its Space and brings back a minimized window.
        std::thread::spawn(move || {
            let app = NSRunningApplication::runningApplicationWithProcessIdentifier(process)?;
            desktop::open(Path::new(&app.bundleURL()?.path()?.to_string())).ok()
        });
        return;
    }
    with_window(number, |owner, program, window| {
        if let Some(window) = window {
            window.turn_on("AXMain");
            window.perform("AXRaise");
        }
        // macOS may not listen to a program that is not in front itself, but it does to Accessibility.
        program.turn_on("AXFrontmost");
        if let Some(program) = NSRunningApplication::runningApplicationWithProcessIdentifier(owner) {
            program.activateWithOptions(NSApplicationActivationOptions::empty());
        }
    });
}

/// Moves the pointer to the center of a focused window when the user opted in.
/// WindowServer gives us the bounds without an Accessibility round trip.
pub fn warp_to_window(number: &str) {
    let Ok(number) = number.parse::<i32>() else { return };
    let Some(windows) = copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, 0) else { return };
    let Some(window) = windows.iter().find(|window| {
        let window = unsafe { CFDictionary::<CFString, CFType>::wrap_under_get_rule((*window).cast()) };
        let key = unsafe { CFString::wrap_under_get_rule(kCGWindowNumber) };
        window.find(&key).and_then(|value| value.downcast::<CFNumber>()).and_then(|value| value.to_i32()) == Some(number)
    }) else { return };
    let window = unsafe { CFDictionary::<CFString, CFType>::wrap_under_get_rule((*window).cast()) };
    let bounds_key = unsafe { CFString::wrap_under_get_rule(kCGWindowBounds) };
    let Some(bounds_value) = window.find(&bounds_key) else { return };
    let bounds = unsafe { CFDictionary::<CFString, CFType>::wrap_under_get_rule(bounds_value.as_CFTypeRef().cast()) };
    let number = |name: &str| {
        let key = CFString::new(name);
        bounds.find(&key).and_then(|value| value.downcast::<CFNumber>()).and_then(|value| value.to_f64())
    };
    let (Some(x), Some(y), Some(width), Some(height)) = (number("X"), number("Y"), number("Width"), number("Height")) else { return };
    let _ = unsafe { CGWarpMouseCursorPosition(CGPoint::new(x + width / 2.0, y + height / 2.0)) };
}

/// Asks the window to close, as its own button does. It may ask the user back.
pub fn close(number: &str) -> Result<(), &'static str> {
    if !is_trusted(true) {
        return Err(ALLOW_ACCESS);
    }
    with_window(number, |_, _, window| {
        if let Some(button) = window.and_then(|window| window.get("AXCloseButton")) {
            Element(button).perform("AXPress");
        }
    });
    Ok(())
}

/// The window of bbar takes the keys, but the program behind it stays the one in front.
pub fn is_ours_in_front() -> bool {
    state::is_shown()
}

/// A script can finish after the user has moved to another document in the same app.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Target {
    process: i32,
    window: i32,
}

pub fn in_front() -> Option<Target> {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication()?.processIdentifier();
    if front == std::process::id() as i32 {
        return None;
    }
    // WindowServer already orders the windows. Asking the other app here can block opening bbar.
    let (window, _, _) = on_screen().into_iter().find(|&(_, owner, _)| owner == front)?;
    Some(Target { process: front, window })
}

pub fn is_there(target: Target) -> bool {
    NSRunningApplication::runningApplicationWithProcessIdentifier(target.process).is_some()
}

/// The number in `list` of the window in front.
pub fn front() -> Option<String> {
    in_front().map(|front| front.window.to_string())
}

/// Whether a program is one that people work in. Windows has its taskbar in front at times.
pub fn stays(_: Target) -> bool {
    true
}

/// How much height the display with the mouse has, in the same units as the layout, and its scale.
pub fn display_under_pointer() -> (f32, f32) {
    let Some(main) = MainThreadMarker::new() else { return (f32::MAX, 1.0) };
    let at = NSEvent::mouseLocation();
    let is_under = |of: f64, start: f64, length: f64| (start..=start + length).contains(&of);
    let displays = NSScreen::screens(main).iter().map(|screen| (screen.frame(), screen.backingScaleFactor())).collect::<Vec<_>>();
    let under = displays.iter().find(|(frame, _)| is_under(at.x, frame.origin.x, frame.size.width) && is_under(at.y, frame.origin.y, frame.size.height));
    under.map_or((f32::MAX, 1.0), |(frame, scale)| (frame.size.height as f32, *scale as f32))
}

// The clipboard

/// Copies with one of these are not for histories.
const PRIVATE: [&str; 3] = ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType", "org.nspasteboard.AutoGeneratedType"];
/// Programs that use names of their own for that, or none.
const PASSWORDS: [&str; 13] = [
    "com.1password",
    "com.agilebits",
    "com.apple.Passwords",
    "com.apple.keychainaccess",
    "com.bitwarden",
    "com.dashlane",
    "com.keepersecurity",
    "com.lastpass",
    "com.nordpass",
    "de.petermaurer.TransientPasteboardType",
    "in.sinew.Enpass",
    "me.proton.pass",
    "org.keepassxc",
];

/// Asks other programs not to keep this.
pub fn private(content: ClipboardContent) -> ClipboardContent {
    PRIVATE.into_iter().fold(content, |content, format| content.with_type(format, Vec::new()))
}

/// Another number means that something was copied since then.
pub fn clipboard_number() -> u32 {
    NSPasteboard::generalPasteboard().changeCount() as u32
}

/// Empties the clipboard if it still has this number.
pub fn empty_clipboard(number: u32) {
    if clipboard_number() == number {
        NSPasteboard::generalPasteboard().clearContents();
    }
}

/// Whether the program that copied this asks others not to keep it, as password managers do.
pub fn is_private() -> bool {
    let is_for_passwords = |name: &str| PASSWORDS.iter().any(|start| name.starts_with(start));
    let kinds = NSPasteboard::generalPasteboard().types().map(|kinds| kinds.to_vec()).unwrap_or_default();
    let front = NSWorkspace::sharedWorkspace().frontmostApplication().and_then(|app| app.bundleIdentifier());
    kinds.iter().map(|kind| kind.to_string()).any(|kind| PRIVATE.contains(&kind.as_str()) || is_for_passwords(&kind)) || front.is_some_and(|front| is_for_passwords(&front.to_string()))
}

/// The name of the program that copied last.
pub fn copied_from() -> String {
    NSWorkspace::sharedWorkspace().frontmostApplication().and_then(|app| app.localizedName()).map(|name| name.to_string()).unwrap_or_default()
}

// Typing

/// Whether the user lets bbar press keys in other programs, which macOS calls Accessibility.
pub fn can_paste() -> bool {
    is_trusted(false)
}

/// Why macOS would drop the keys, for every program alike. It also asks the user, or bbar would not be in the list of its
/// settings.
pub fn refusal(_: Target) -> Option<String> {
    // The second one can stay at no until bbar starts again.
    // SAFETY: the call takes nothing.
    let may = is_trusted(true) && unsafe { CGPreflightPostEventAccess() };
    (!may).then(|| ALLOW_ACCESS.to_owned())
}

const ALLOW_ACCESS: &str = "Allow bbar in System Settings > Privacy & Security > Accessibility. If already enabled, remove and add bbar again, then restart it";

/// Whether bbar has that permission. It can ask the user for it.
pub fn is_trusted(asks: bool) -> bool {
    let options = CFDictionary::from_CFType_pairs(&[(CFString::new("AXTrustedCheckOptionPrompt"), CFBoolean::from(asks))]);
    // SAFETY: the options outlive the call.
    unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) != 0 }
}

/// Presses a key, or writes a text with it. What the user still holds from a hotkey does not count.
pub(super) fn press(key: u16, held: CGEventFlags, text: &str) {
    let Ok(source) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else { return };
    for is_down in [true, false] {
        let Ok(event) = CGEvent::new_keyboard_event(source.clone(), key, is_down) else { return };
        event.set_flags(held);
        if !text.is_empty() {
            event.set_string(text);
        }
        event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, OURS);
        event.post(CGEventTapLocation::HID);
    }
}

/// Presses `Cmd+V` once the window of bbar has let go of the keys. If the user has gone somewhere else, nothing happens.
pub fn paste(target: Option<Target>) {
    // If the original app quit, keep the copy on the clipboard for the user.
    let Some(target) = target else { return };
    for _ in 0..200 {
        if !is_ours_in_front() {
            sleep(Duration::from_millis(70));
            if !is_ours_in_front() && in_front() == Some(target) {
                press(V, CGEventFlags::CGEventFlagCommand, "");
            }
            return;
        }
        sleep(Duration::from_millis(5));
    }
}

pub fn erase(letters: usize) {
    for _ in 0..letters {
        press(BACKSPACE, CGEventFlags::CGEventFlagNull, "");
    }
}

pub fn write(text: &str) {
    for letter in text.chars() {
        press(0, CGEventFlags::CGEventFlagNull, letter.encode_utf8(&mut [0; 4]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_have_four_fields() {
        assert!(list().lines().all(|line| line.split('\t').count() == 4 && line.split('\t').all(|field| !field.is_empty())));
    }
}
