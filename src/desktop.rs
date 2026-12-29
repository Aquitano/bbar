//! What only Windows can do: list apps, draw their icons, and open things.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;

use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Globalization::{CP_OEMCP, GetLocaleInfoEx, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar, LOCALE_SDECIMAL, LOCALE_SINTLSYMBOL};
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW, HBITMAP};
use windows::Win32::Storage::EnhancedStorage::{PKEY_FileDescription, PKEY_Link_TargetParsingPath};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, IShellItem2, IShellItemImageFactory, SHCreateItemFromParsingName, SHEmptyRecycleBinW, SIGDN, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, Result, w};

/// The folder behind the Start menu's list. It holds desktop programs and Store apps alike.
const APPS: &str = r"shell:AppsFolder";

/// For programs that would open a console.
pub const NO_WINDOW: u32 = 0x0800_0000;

/// Makes a window of ours open and close at once, where Windows would fade it.
pub fn stop_fading(window: isize) {
    let yes = BOOL::from(true);
    // SAFETY: the call reads one `BOOL`, which outlives it.
    unsafe { _ = DwmSetWindowAttribute(HWND(window as *mut _), DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const yes).cast(), size_of::<BOOL>() as u32) };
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
    let items: IEnumShellItems = unsafe { folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)? };
    let mut list = String::new();
    loop {
        let mut next = [None];
        // SAFETY: `next` has room for the one item asked for.
        unsafe { items.Next(&mut next, None)? };
        let [Some(app)] = next else { return Ok(list) };
        // SAFETY: as above.
        let name = |form: SIGDN| unsafe { app.GetDisplayName(form) }.map(owned);
        let (Ok(id), Ok(title)) = (name(SIGDN_PARENTRELATIVEPARSING), name(SIGDN_NORMALDISPLAY)) else { continue };
        let target = target(&app).unwrap_or_default();
        if ![&id, &title, &target].iter().any(|field| field.contains(['\t', '\n'])) {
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
    unsafe { app.GetString(&PKEY_Link_TargetParsingPath) }.ok().map(owned)
}

/// The program file behind an app from [`apps`], named as the shell does.
pub fn target_of(name: &str) -> Option<PathBuf> {
    with_com(|| target(&item(name).ok()?)).map(PathBuf::from).filter(|path| path.exists())
}

/// What a program calls itself.
pub fn description(file: &str) -> Option<String> {
    with_com(|| {
        let item: IShellItem2 = item(file).ok()?;
        // SAFETY: as in `target`.
        unsafe { item.GetString(&PKEY_FileDescription) }.ok().map(owned)
    })
}

/// Read larger than it is shown, but not so large that its details are lost or that it takes long.
const DRAWN: u32 = 64;

/// The icon of anything the shell can name, as a square of `side` pixels: RGBA with straight alpha.
pub fn icon(name: &str, side: u32) -> Option<Vec<u8>> {
    with_com(|| {
        let factory: IShellItemImageFactory = item(name).ok()?;
        let drawn = DRAWN.max(side) as i32;
        let size = SIZE { cx: drawn, cy: drawn };
        // SAFETY: the object lives on this thread, and the bitmap is ours to delete.
        let bitmap = unsafe { factory.GetImage(size, SIIGBF_ICONONLY | SIIGBF_RESIZETOFIT) }.ok()?;
        let pixels = read_bitmap(bitmap);
        // SAFETY: `GetImage` made it for us, and nobody uses it anymore.
        unsafe { _ = DeleteObject(bitmap.into()) };
        let (width, height, pixels) = pixels?;
        fit(width as usize, height as usize, &pixels, side as usize)
    })
}

/// No icon covers more of its square than this, so that a full square looks as large as a circle.
const COVER: f32 = 0.8;
/// An edge below this vanishes on a dark window, and this much light makes it stand out.
const DARK_EDGE: f32 = 44.0;
const RIM: u8 = 80;

/// Cuts off the empty edge of a picture and scales the rest into the middle of a square of `side` pixels.
fn fit(width: usize, height: usize, pixels: &[u8], side: usize) -> Option<Vec<u8>> {
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    let mut covered = 0.0;
    for (at, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (at % width, at / width);
        covered += f32::from(p[3]) / 255.0;
        if p[3] > 24 {
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
        }
    }
    if right <= left {
        return None;
    }
    let longest = (right - left).max(bottom - top) as f32;
    let inner = side as f32 * (COVER * longest * longest / covered).sqrt().min(1.0);
    // Whole pixels keep the edges sharp.
    let size = |length: usize| ((length as f32 * inner / longest).round() as usize).clamp(1, side);
    let (columns, rows) = (size(right - left), size(bottom - top));
    let (across, down) = (shares(left, right, columns), shares(top, bottom, rows));
    // Light adds up, but the numbers in a picture are not light.
    let light: [f32; 256] = std::array::from_fn(|c| (c as f32 / 255.0).powf(2.2));
    let mut out = vec![0; side * side * 4];
    for (y, down) in down.iter().enumerate() {
        for (x, across) in across.iter().enumerate() {
            let mut sum = [0.0; 4];
            for &(from_y, part_y) in down {
                for &(from_x, part_x) in across {
                    let at = (from_y * width + from_x) * 4;
                    let alpha = f32::from(pixels[at + 3]) / 255.0 * part_x * part_y;
                    for c in 0..3 {
                        sum[c] += light[pixels[at + c] as usize] * alpha;
                    }
                    sum[3] += alpha;
                }
            }
            if sum[3] > 0.0 {
                let at = ((y + (side - rows) / 2) * side + x + (side - columns) / 2) * 4;
                for c in 0..3 {
                    out[at + c] = ((sum[c] / sum[3]).powf(1.0 / 2.2) * 255.0).round() as u8;
                }
                out[at + 3] = (sum[3] * 255.0).round() as u8;
            }
        }
    }
    rim(&mut out, side);
    Some(out)
}

/// Gives a black icon a lighter edge, because it would vanish on a dark window.
fn rim(pixels: &mut [u8], side: usize) {
    let alpha: Vec<u8> = pixels.iter().skip(3).step_by(4).copied().collect();
    let edge: Vec<usize> = (0..side * side)
        .filter(|&at| {
            let (x, y) = (at % side, at / side);
            let is_inside = x > 0 && y > 0 && x + 1 < side && y + 1 < side && [at - 1, at + 1, at - side, at + side].iter().all(|&next| alpha[next] > 127);
            alpha[at] > 127 && !is_inside
        })
        .collect();
    let sum: u32 = edge.iter().map(|at| pixels[at * 4..at * 4 + 3].iter().map(|&c| u32::from(c)).sum::<u32>()).sum();
    if (sum as f32) < DARK_EDGE * 3.0 * edge.len() as f32 {
        for at in edge {
            for c in &mut pixels[at * 4..at * 4 + 3] {
                *c = c.saturating_add(RIM);
            }
        }
    }
}

/// For each of `count` new pixels: the old ones under it, and how much of it each one makes up.
fn shares(from: usize, to: usize, count: usize) -> Vec<Vec<(usize, f32)>> {
    let step = (to - from) as f32 / count as f32;
    (0..count)
        .map(|index| {
            let (start, end) = (from as f32 + index as f32 * step, from as f32 + (index + 1) as f32 * step);
            (start as usize..(end.ceil() as usize).min(to)).map(|at| (at, (end.min(at as f32 + 1.0) - start.max(at as f32)).max(0.0) / step)).collect()
        })
        .collect()
}

fn read_bitmap(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut info = BITMAP::default();
    // SAFETY: `info` has the size that is passed.
    if unsafe { GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut info).cast())) } == 0 {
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
        let rows = GetDIBits(dc, bitmap, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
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
    // SAFETY: passes on a right that this process has or has not.
    unsafe { _ = AllowSetForegroundWindow(ASFW_ANY) };
}

/// Asks for administrator rights and opens a program with them. blood-tree's `actions::open` does the rest.
pub fn open_as_admin(target: &str) -> std::result::Result<(), String> {
    const CANCELLED: i32 = 1223;
    let target = wide(target);
    // SAFETY: the strings end with a NUL and outlive the call. The reason has to be read before COM ends.
    let (code, error) = with_com(|| unsafe {
        let code = ShellExecuteW(None, w!("runas"), PCWSTR(target.as_ptr()), None, None, SW_SHOWNORMAL).0 as usize;
        (code, std::io::Error::last_os_error())
    });
    // The user may say no.
    if code > 32 || error.raw_os_error() == Some(CANCELLED) { Ok(()) } else { Err(error.to_string()) }
}

/// Does what an `os:` command stands for.
pub fn system(command: &str) -> std::result::Result<(), String> {
    let shutdown = |how: &[&str]| std::process::Command::new("shutdown").args(how).creation_flags(NO_WINDOW).spawn().map(drop).map_err(|e| e.to_string());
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
    String::from_utf16_lossy(&code[..(len.max(1) - 1) as usize]).trim().to_owned()
}

/// What a program wrote. Old ones still use the letters of the console and not UTF-8.
pub fn written(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.trim_start_matches('\u{feff}').to_owned();
    }
    // SAFETY: the calls get the sizes of the slices.
    unsafe {
        let mut wide = vec![0; MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None).max(0) as usize];
        MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut wide));
        String::from_utf16_lossy(&wide)
    }
}

/// What is at an address, or nothing. The request says nothing about the user.
pub fn get(address: &str) -> String {
    let curl = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join(r"System32\curl.exe");
    let answer = std::process::Command::new(curl).args(["--silent", "--fail", "--max-time", "10", address]).creation_flags(NO_WINDOW).output();
    answer.ok().filter(|answer| answer.status.success()).map(|answer| String::from_utf8_lossy(&answer.stdout).into_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_menu_has_apps_with_icons() {
        let list = apps();
        assert!(list.lines().count() > 10 && list.lines().all(|line| line.split('\t').count() == 3));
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
