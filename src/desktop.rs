//! What only Windows can do: list apps, draw their icons, and open things.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use windows::core::{w, Interface, Result, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Globalization::{
    GetLocaleInfoEx, MultiByteToWideChar, CP_OEMCP, LOCALE_SDECIMAL, LOCALE_SINTLSYMBOL,
    MULTI_BYTE_TO_WIDE_CHAR_FLAGS,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::EnhancedStorage::{PKEY_FileDescription, PKEY_Link_TargetParsingPath};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, IShellItem2, IShellItemImageFactory,
    SHCreateItemFromParsingName, SHEmptyRecycleBinW, ShellExecuteW, SIGDN, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY, SW_SHOWNORMAL};

/// The folder behind the Start menu's list. It holds desktop programs and Store apps alike.
const APPS: &str = r"shell:AppsFolder";

/// For programs that would open a console.
const NO_WINDOW: u32 = 0x0800_0000;

/// Makes a window of ours open and close at once, where Windows would fade it.
pub fn stop_fading(window: isize) {
    let yes = BOOL::from(true);
    // SAFETY: the call reads one `BOOL`, which outlives it.
    unsafe {
        _ = DwmSetWindowAttribute(
            HWND(window as *mut _),
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const yes).cast(),
            size_of::<BOOL>() as u32,
        )
    };
}

/// Runs `work` with COM, which every thread has to start for itself.
fn with_com<T>(work: impl FnOnce() -> T) -> T {
    // SAFETY: the calls come in pairs, and only when the first one worked.
    let started = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let result = work();
    if started {
        // SAFETY: as above, and `work` has let go of its objects.
        unsafe { CoUninitialize() };
    }
    result
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Takes over a string that the shell allocated.
fn owned(text: PWSTR) -> String {
    // SAFETY: the shell hands out a string that ends with a NUL and is ours to free.
    unsafe {
        let copy = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

/// Every app in the Start menu: a line of id, name and the program behind it.
pub fn apps() -> String {
    with_com(|| read_apps().unwrap_or_default())
}

fn read_apps() -> Result<String> {
    let folder: IShellItem = item(APPS)?;
    // SAFETY: the shell's own objects, on the thread that made them.
    let items: IEnumShellItems =
        unsafe { folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)? };
    let mut list = String::new();
    loop {
        let mut next = [None];
        // SAFETY: `next` has room for the one item asked for.
        unsafe { items.Next(&mut next, None)? };
        let [Some(app)] = next else { return Ok(list) };
        // SAFETY: as above.
        let name = |form: SIGDN| unsafe { app.GetDisplayName(form) }.map(owned);
        let (Ok(id), Ok(title)) = (name(SIGDN_PARENTRELATIVEPARSING), name(SIGDN_NORMALDISPLAY))
        else {
            continue;
        };
        let target = target(&app).unwrap_or_default();
        if ![&id, &title, &target]
            .iter()
            .any(|field| field.contains(['\t', '\n']))
        {
            list.push_str(&format!("{id}\t{title}\t{target}\n"));
        }
    }
}

fn item<T: Interface>(name: &str) -> Result<T> {
    // SAFETY: the name ends with a NUL and outlives the call.
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(name), None::<&IBindCtx>) }
}

/// The program a Start menu entry runs. Store apps have none.
fn target(app: &IShellItem) -> Option<String> {
    let app: IShellItem2 = app.cast().ok()?;
    // SAFETY: the key is a constant, and the object lives on this thread.
    unsafe { app.GetString(&PKEY_Link_TargetParsingPath) }
        .ok()
        .map(owned)
}

/// The program file behind an app from [`apps`], named as the shell does.
pub fn target_of(name: &str) -> Option<PathBuf> {
    with_com(|| target(&item(name).ok()?))
        .map(PathBuf::from)
        .filter(|path| path.exists())
}

/// What a program calls itself.
pub fn description(file: &str) -> Option<String> {
    with_com(|| {
        let item: IShellItem2 = item(file).ok()?;
        // SAFETY: as in `target`.
        unsafe { item.GetString(&PKEY_FileDescription) }
            .ok()
            .map(owned)
    })
}

/// Read larger than it is shown, but not so large that its details are lost or that it takes long.
const DRAWN: u32 = 64;

/// The icon of anything the shell can name, as a square of `side` pixels: RGBA with straight alpha.
pub fn icon(name: &str, side: u32) -> Option<Vec<u8>> {
    with_com(|| {
        let factory: IShellItemImageFactory = item(name).ok()?;
        let drawn = DRAWN.max(side) as i32;
        let size = SIZE {
            cx: drawn,
            cy: drawn,
        };
        // SAFETY: the object lives on this thread, and the bitmap is ours to delete.
        let bitmap =
            unsafe { factory.GetImage(size, SIIGBF_ICONONLY | SIIGBF_RESIZETOFIT) }.ok()?;
        let pixels = read_bitmap(bitmap);
        // SAFETY: `GetImage` made it for us, and nobody uses it anymore.
        unsafe { _ = DeleteObject(bitmap.into()) };
        let (width, height, pixels) = pixels?;
        crate::icons::fit(width as usize, height as usize, &pixels, side as usize)
    })
}

fn read_bitmap(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut info = BITMAP::default();
    // SAFETY: `info` has the size that is passed.
    if unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut info).cast()),
        )
    } == 0
    {
        return None;
    }
    let (width, height) = (info.bmWidth, info.bmHeight);
    if !(1..=1024).contains(&width) || !(1..=1024).contains(&height) {
        return None;
    }
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative: the top row comes first.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0; width as usize * height as usize * 4];
    // SAFETY: `pixels` holds all rows of the 32-bit format that `header` asks for.
    let rows = unsafe {
        let dc = CreateCompatibleDC(None);
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut header,
            DIB_RGB_COLORS,
        );
        _ = DeleteDC(dc);
        rows
    };
    if rows == 0 {
        return None;
    }
    let is_opaque = pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        if is_opaque {
            p[3] = 255;
        } else if p[3] != 0 {
            // The shell multiplies the colours with their alpha.
            let alpha = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = (u32::from(*c) * 255 / alpha).min(255) as u8;
            }
        }
    }
    Some((width as u32, height as u32, pixels))
}

/// Lets the program that opens next come to the front, although it is no longer in front that asked for it.
pub fn let_others_in_front() {
    // A letter of the app letters opens an app while bbar was never in front.
    crate::others::earn_front();
    // SAFETY: passes on a right that this process has or has not.
    unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) };
}

/// Asks for administrator rights and opens a program with them. blood-tree's `actions::open` does the rest.
pub fn open_as_admin(target: &str) -> std::result::Result<(), String> {
    const CANCELLED: i32 = 1223;
    let target = wide(target);
    // SAFETY: the strings end with a NUL and outlive the call. The reason has to be read before COM ends.
    let (code, error) = with_com(|| unsafe {
        let code = ShellExecuteW(
            None,
            w!("runas"),
            PCWSTR(target.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
        .0 as usize;
        (code, std::io::Error::last_os_error())
    });
    // The user may say no.
    if code > 32 || error.raw_os_error() == Some(CANCELLED) {
        Ok(())
    } else {
        Err(error.to_string())
    }
}

/// Does what an `os:` command stands for.
pub fn system(command: &str) -> std::result::Result<(), String> {
    let shutdown = |how: &[&str]| {
        Command::new("shutdown")
            .args(how)
            .creation_flags(NO_WINDOW)
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string())
    };
    match command {
        // SAFETY: neither call takes memory of ours.
        "lock" => unsafe { LockWorkStation() }.map_err(|e| e.message()),
        // SAFETY: as above.
        "sleep" => match unsafe { SetSuspendState(false, false, false) } {
            true => Ok(()),
            false => Err(std::io::Error::last_os_error().to_string()),
        },
        "restart" => shutdown(&["/r", "/t", "0"]),
        "shutdown" => shutdown(&["/s", "/t", "0"]),
        "logout" => shutdown(&["/l"]),
        // SAFETY: without a path it means every drive. Windows asks the user first, and an empty bin is an error to it.
        "empty-bin" => {
            with_com(|| unsafe { _ = SHEmptyRecycleBinW(None::<HWND>, PCWSTR::null(), 0) });
            Ok(())
        }
        _ => Err(format!("{command} is no command")),
    }
}

/// Whether this user writes 1.234,5.
pub fn has_decimal_comma() -> bool {
    let mut sign = [0; 8];
    // SAFETY: `sign` is longer than what Windows allows here, and no name means the user's own settings.
    let len = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SDECIMAL, Some(&mut sign)) };
    len == 2 && sign[0] == u16::from(b',')
}

/// The code of the user's own currency.
pub fn currency() -> String {
    let mut code = [0; 10];
    // SAFETY: as above.
    let len = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SINTLSYMBOL, Some(&mut code)) };
    String::from_utf16_lossy(&code[..(len.max(1) - 1) as usize])
        .trim()
        .to_owned()
}

/// Gets a script ready to run without a console. Python would then write in an old code page, and fail on letters that it
/// does not have.
pub fn prepare(command: &mut Command) {
    command
        .env("PYTHONIOENCODING", "utf-8")
        .creation_flags(NO_WINDOW);
}

/// Ends a script with everything that it started.
pub fn end(script: u32) {
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &script.to_string()])
        .creation_flags(NO_WINDOW)
        .output();
}

/// What a program wrote. Old ones still use the letters of the console and not UTF-8.
pub fn written(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.trim_start_matches('\u{feff}').to_owned();
    }
    // SAFETY: the calls get the sizes of the slices.
    unsafe {
        let mut wide = vec![
            0;
            MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None).max(0)
                as usize
        ];
        MultiByteToWideChar(
            CP_OEMCP,
            MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
            bytes,
            Some(&mut wide),
        );
        String::from_utf16_lossy(&wide)
    }
}

/// What is at an address, or nothing. The request says nothing about the user.
pub fn get(address: &str) -> String {
    let curl = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
        .join(r"System32\curl.exe");
    let answer = Command::new(curl)
        .args(["--silent", "--fail", "--max-time", "10", address])
        .creation_flags(NO_WINDOW)
        .output();
    answer
        .ok()
        .filter(|answer| answer.status.success())
        .map(|answer| String::from_utf8_lossy(&answer.stdout).into_owned())
        .unwrap_or_default()
}

/// Native workspace shortcuts are currently a macOS capability.
pub fn workspaces_snapshot() -> String {
    String::new()
}

pub fn workspace(_: &str, _: &str) -> std::result::Result<(), String> {
    Err("Workspaces are only available on macOS".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_menu_has_apps_with_icons() {
        let list = apps();
        assert!(
            list.lines().count() > 10 && list.lines().all(|line| line.split('\t').count() == 3)
        );
        let id = list.lines().next().unwrap().split('\t').next().unwrap();
        let pixels = icon(&format!(r"{APPS}\{id}"), 30).unwrap();
        assert_eq!(pixels.len(), 30 * 30 * 4);
        assert!(pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    }

    #[test]
    fn a_missing_file_has_no_icon() {
        assert!(icon(r"C:\no such folder\nothing.txt", 48).is_none());
    }
}
