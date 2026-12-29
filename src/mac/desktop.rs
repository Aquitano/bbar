//! What only macOS can do: list apps, draw their icons, and open things.

use std::collections::BTreeMap;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};

use objc2::rc::autoreleasepool;
use objc2::AnyThread;
use objc2_app_kit::{
    NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace, NSGraphicsContext,
    NSImageInterpolation, NSWorkspace,
};
use objc2_foundation::{NSData, NSFileManager, NSLocale, NSPoint, NSRect, NSSize, NSString, NSURL};

/// The core opens an app by this name and its id, as Windows' shell does. Here the id is the path.
const APPS: &str = r"shell:AppsFolder\";

/// AppKit only exposes the opening Apple event while it delivers the launch notification.
pub fn watch_launch() -> Arc<OnceLock<bool>> {
    use objc2_app_kit::NSApplicationDidFinishLaunchingNotification;
    use objc2_core_services::{keyAELaunchedAsLogInItem, keyAEPropData};
    use objc2_foundation::{NSAppleEventManager, NSNotificationCenter};

    let login = Arc::new(OnceLock::new());
    let result = login.clone();
    let observe = block2::RcBlock::new(move |_| {
        let at_login = NSAppleEventManager::sharedAppleEventManager()
            .currentAppleEvent()
            .and_then(|event| event.paramDescriptorForKeyword(keyAEPropData))
            .is_some_and(|value| value.enumCodeValue() == keyAELaunchedAsLogInItem);
        let _ = result.set(at_login);
    });
    // SAFETY: the default center retains the block for the lifetime of the app. The only
    // captured value is thread-safe. A nil queue reads the event synchronously on delivery.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSApplicationDidFinishLaunchingNotification),
            None,
            None,
            &observe,
        );
    }
    login
}

/// Every app in the usual folders: a line of path, name and the same path.
pub fn apps() -> String {
    let mut found = BTreeMap::new();
    for folder in [
        "/Applications",
        "/System/Applications",
        "/System/Library/CoreServices/Applications",
    ] {
        collect_apps(Path::new(folder), 2, &mut found);
    }
    collect_apps(&home().join("Applications"), 2, &mut found);
    // The other apps beside Finder are only for macOS.
    add_app(
        Path::new("/System/Library/CoreServices/Finder.app"),
        &mut found,
    );
    found
        .iter()
        .filter(|(path, name)| !path.contains(['\t', '\n']) && !name.contains(['\t', '\n']))
        .map(|(path, name)| format!("{path}\t{name}\t{path}\n"))
        .collect()
}

/// Looks into folders of folders as well, because some programs come in one of their own.
fn collect_apps(folder: &Path, depth: u8, into: &mut BTreeMap<String, String>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|extension| extension == "app") {
            add_app(&path, into);
        } else if depth > 0 && path.is_dir() {
            collect_apps(&path, depth - 1, into);
        }
    }
}

/// Adds an app with the name that Finder shows, which can differ from its file, as for Find My.
fn add_app(path: &Path, into: &mut BTreeMap<String, String>) {
    let path = path.to_string_lossy().into_owned();
    let name = NSFileManager::defaultManager()
        .displayNameAtPath(&NSString::from_str(&path))
        .to_string();
    into.insert(path, name.trim_end_matches(".app").to_owned());
}

/// The `.app` that a file is in.
pub fn app_around(file: &str) -> Option<&Path> {
    Path::new(file).ancestors().find(|folder| {
        folder
            .extension()
            .is_some_and(|extension| extension == "app")
    })
}

/// The app behind a name of the core.
pub fn target_of(name: &str) -> Option<PathBuf> {
    let candidate = PathBuf::from(named(name));
    if candidate.exists() {
        return Some(candidate);
    }
    let wanted = name.strip_prefix(APPS).unwrap_or(name);
    for line in apps().lines() {
        let mut fields = line.split('\t');
        let path = fields.next()?;
        let display = fields.next().unwrap_or_default();
        if display.eq_ignore_ascii_case(wanted) || path.eq_ignore_ascii_case(wanted) {
            return Some(PathBuf::from(path));
        }
    }
    // Spotlight resolves bundle identifiers even when an application is not running.
    let query = format!(
        "kMDItemCFBundleIdentifier == '{}'",
        wanted.replace('\'', "\\'")
    );
    let output = Command::new("/usr/bin/mdfind")
        .args(["-onlyin", "/", &query])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .find(|line| line.ends_with(".app"))
                .map(PathBuf::from)
        })
        .flatten()
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_default()
}

/// A tab-separated snapshot of bbar's native app shortcuts and workspaces.
pub fn workspaces_snapshot() -> String {
    crate::workspace::snapshot()
}

/// Activates a native app shortcut or restores a saved workspace.
pub fn workspace(kind: &str, letter: &str) -> Result<(), String> {
    crate::workspace::activate(kind, letter)
}

/// The core names folders and settings as Windows does. This is what they are here.
fn named(target: &str) -> String {
    let settings = |pane: &str| format!("x-apple.systempreferences:com.apple.{pane}");
    let folder = |name: &str| home().join(name).to_string_lossy().into_owned();
    match target {
        "shell:Downloads" => folder("Downloads"),
        "shell:Personal" => folder("Documents"),
        "shell:Desktop" => folder("Desktop"),
        "shell:RecycleBinFolder" => folder(".Trash"),
        "taskmgr.exe" => "/System/Applications/Utilities/Activity Monitor.app".to_owned(),
        "ms-settings:" => "/System/Applications/System Settings.app".to_owned(),
        "ms-settings:display" => settings("Displays-Settings.extension"),
        "ms-settings:sound" => settings("Sound-Settings.extension"),
        "ms-settings:bluetooth" => settings("BluetoothSettings"),
        "ms-settings:network" => settings("Network-Settings.extension"),
        "ms-settings:appsfeatures" => "/Applications".to_owned(),
        "ms-settings:windowsupdate" => settings("Software-Update-Settings.extension"),
        other => other.strip_prefix(APPS).unwrap_or(other).to_owned(),
    }
}

/// Read larger than it is shown, but not so large that its details are lost or that it takes long.
const DRAWN: u32 = 64;

/// The icon of a file or app, as a square of `side` pixels: RGBA with straight alpha.
pub fn icon(name: &str, side: u32) -> Option<Vec<u8>> {
    let path = named(name);
    // A program in an app has a plain icon of its own.
    let path = app_around(&path).unwrap_or(Path::new(&path));
    if !path.exists() {
        return None;
    }
    autoreleasepool(|_| {
        let image = NSWorkspace::sharedWorkspace()
            .iconForFile(&NSString::from_str(&path.to_string_lossy()));
        let from = DRAWN.max(side);
        // The file's own picture has 1024 pixels, and a screen of those would take a gigabyte.
        let pixels = drawn(from, from, |all| {
            image.drawInRect_fromRect_operation_fraction(
                all,
                NSRect::ZERO,
                NSCompositingOperation::Copy,
                1.0,
            )
        })?;
        crate::icons::fit(from as usize, from as usize, &pixels, side as usize)
    })
}

/// Draws into a new picture: RGBA with straight alpha.
fn drawn(width: u32, height: u32, draw: impl FnOnce(NSRect)) -> Option<Vec<u8>> {
    let size = width as usize * height as usize * 4;
    // SAFETY: a null plane pointer asks AppKit to allocate the pixels.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width as isize,
            height as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            width as isize * 4,
            32,
        )
    }?;
    let data = rep.bitmapData();
    if data.is_null() {
        return None;
    }
    // SAFETY: `rep` has `size` bytes, as asked for above.
    unsafe { data.write_bytes(0, size) };
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    context.setImageInterpolation(NSImageInterpolation::High);
    draw(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(f64::from(width), f64::from(height)),
    ));
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    // SAFETY: as above, and nobody draws anymore.
    let mut pixels = unsafe { std::slice::from_raw_parts(rep.bitmapData(), size) }.to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if (1..255).contains(&alpha) {
            for colour in &mut pixel[..3] {
                *colour = (u16::from(*colour) * 255 / alpha).min(255) as u8;
            }
        }
    }
    Some(pixels)
}

/// The picture in a PNG, with sides of at most `most` pixels: width, height and RGBA with straight alpha.
pub fn picture(png: &[u8], most: u32) -> Option<(u32, u32, Vec<u8>)> {
    objc2::rc::autoreleasepool(|_| {
        let rep = NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(png))?;
        let (width, height) = (
            u32::try_from(rep.pixelsWide()).ok()?,
            u32::try_from(rep.pixelsHigh()).ok()?,
        );
        let by = width.max(height).div_ceil(most).max(1);
        let (width, height) = ((width / by).max(1), (height / by).max(1));
        Some((
            width,
            height,
            drawn(width, height, |all| _ = rep.drawInRect(all))?,
        ))
    })
}

/// macOS decides by itself which program comes to the front.
pub fn let_others_in_front() {}

/// Nothing asks for this, because a Mac has no such thing for apps.
pub fn open_as_admin(target: &str) -> Result<(), String> {
    open(Path::new(target))
}

/// Does what an `os:` command stands for.
pub fn system(command: &str) -> Result<(), String> {
    let events = |what: &str| tell("System Events", what);
    match command {
        "lock" => events(r#"keystroke "q" using {control down, command down}"#),
        "sleep" => {
            // Letting go of Enter would wake it up again.
            std::thread::sleep(std::time::Duration::from_millis(300));
            run("/usr/bin/pmset", &["sleepnow"])
        }
        "restart" => events("restart"),
        "shutdown" => events("shut down"),
        "logout" => events("log out"),
        "empty-bin" => tell("Finder", "empty trash"),
        _ => Err(format!("{command} is no command")),
    }
}

/// Whether this user writes 1.234,5.
pub fn has_decimal_comma() -> bool {
    NSLocale::currentLocale().decimalSeparator().to_string() == ","
}

/// The code of the user's own currency.
pub fn currency() -> String {
    NSLocale::currentLocale()
        .currencyCode()
        .map(|code| code.to_string())
        .unwrap_or_default()
}

/// Gets a script ready to run. The Dock and the login start programs with the folders of macOS only, where neither
/// Homebrew nor mise is. In a group of its own it can end with everything that it started.
pub fn prepare(command: &mut Command) {
    let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin:/usr/sbin:/sbin".to_owned());
    command.env("PATH", format!("{0}/.local/bin:{0}/.local/share/mise/shims:/opt/homebrew/bin:/usr/local/bin:{path}", home().display())).process_group(0);
}

/// Ends a script with everything that it started.
pub fn end(script: u32) {
    // SAFETY: the call takes two numbers. A negative one means the whole group.
    unsafe { libc::kill(-(script as i32), libc::SIGKILL) };
}

/// What a program wrote.
pub fn written(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// What is at an address, or nothing. The request says nothing about the user.
pub fn get(address: &str) -> String {
    let answer = Command::new("/usr/bin/curl")
        .args(["--silent", "--fail", "--max-time", "10", address])
        .output();
    answer
        .ok()
        .filter(|answer| answer.status.success())
        .map(|answer| String::from_utf8_lossy(&answer.stdout).into_owned())
        .unwrap_or_default()
}

/// Opens a file, a folder, an app or an address.
pub fn open(target: &Path) -> Result<(), String> {
    run("/usr/bin/open", &[&named(&target.to_string_lossy())])
}

pub fn reveal(path: &Path) -> Result<(), String> {
    run("/usr/bin/open", &["-R", &path.to_string_lossy()])
}

pub fn terminal_here(path: &Path) -> Result<(), String> {
    let folder = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    run(
        "/usr/bin/open",
        &["-a", "Terminal", &folder.to_string_lossy()],
    )
}

/// Shows what Finder calls Get Info.
pub fn properties(path: &Path) -> Result<(), String> {
    let path = path
        .to_string_lossy()
        .replace('\\', r"\\")
        .replace('"', "\\\"");
    tell(
        "Finder",
        &format!("open information window of (POSIX file \"{path}\" as alias)"),
    )?;
    tell("Finder", "activate")
}

/// Finder would do this only after the user allowed bbar to control it.
pub fn trash(paths: &[PathBuf]) -> Result<(), String> {
    for path in paths {
        let path = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&path, None)
            .map_err(|error| error.localizedDescription().to_string())?;
    }
    Ok(())
}

/// Asks another program for something, for which macOS asks the user the first time.
fn tell(program: &str, what: &str) -> Result<(), String> {
    run(
        "/usr/bin/osascript",
        &["-e", &format!("tell application \"{program}\" to {what}")],
    )
}

/// Runs a program of macOS. If it fails, what it says is the reason.
fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_have_the_name_that_finder_shows_and_an_icon() {
        let list = apps();
        assert!(
            list.lines().count() > 10 && list.lines().all(|line| line.split('\t').count() == 3)
        );
        assert!(
            list.contains("/Finder.app\tFinder\t")
                && list.contains("/System/Applications/FindMy.app\tFind My\t")
        );
        // Also for a program inside of an app.
        for name in [
            r"shell:AppsFolder\/System/Applications/TextEdit.app",
            "/System/Applications/TextEdit.app/Contents/MacOS/TextEdit",
        ] {
            let pixels = icon(name, 30).unwrap();
            assert_eq!(pixels.len(), 30 * 30 * 4);
            let pixels = pixels.as_chunks::<4>().0;
            assert!(
                pixels.iter().any(|pixel| pixel[3] != 0),
                "the icon is transparent"
            );
            assert!(
                pixels.windows(2).any(|pair| pair[0] != pair[1]),
                "the icon is a solid square"
            );
        }
    }

    #[test]
    fn a_missing_file_has_no_icon() {
        assert!(icon("/no such folder/nothing.txt", 48).is_none());
    }
}
