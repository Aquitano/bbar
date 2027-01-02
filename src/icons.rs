//! Icons: glyphs drawn here for commands, and Windows' own for apps and files.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};

use rune::{Color, Icon, Image, ImageCache, Waker};

use crate::core::Row;
use crate::desktop;
use crate::theme::ICON;

macro_rules! glyphs {
    ($($name:literal $hue:expr, $body:literal)*) => {
        /// The glyph of a command and the colour behind it.
        pub fn glyph(name: &str) -> Option<(&'static Icon, Color)> {
            match name {
                $($name => {
                    static ICON: Icon = Icon { name: concat!("bbar-", $name), view: 24.0, body: concat!(r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#, $body, "</g>") };
                    Some((&ICON, Color::srgb($hue)))
                })*
                _ => None,
            }
        }
    };
}

const SLATE: u32 = 0x5B6472;
const BLUE: u32 = 0x2F7BF0;
const RED: u32 = 0xD8453B;
const AMBER: u32 = 0xE08A1E;
const GREEN: u32 = 0x2E9E62;
const VIOLET: u32 = 0x7B5BE0;

glyphs! {
    "lock" SLATE, r#"<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"#
    "moon" VIOLET, r#"<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5Z"/>"#
    "restart" GREEN, r#"<path d="M19.5 12a7.5 7.5 0 1 1-2.4-5.5L19.5 9"/><path d="M19.5 4.5V9H15"/>"#
    "power" RED, r#"<path d="M12 4v8"/><path d="M7.2 7a7.2 7.2 0 1 0 9.6 0"/>"#
    "logout" AMBER, r#"<path d="M10 5H7a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h3"/><path d="M15 8l4 4-4 4M19 12H10"/>"#
    "trash" SLATE, r#"<path d="M5 7h14M10 7V5h4v2M7 7l.8 11a1.5 1.5 0 0 0 1.5 1.4h5.4a1.5 1.5 0 0 0 1.5-1.4L17 7"/>"#
    "letters" AMBER, r#"<rect x="4" y="4" width="16" height="16" rx="3.5"/><path d="M8.800 16.200L12 8l3.200 8.200M9.900 13.500h4.200"/>"#
    "flag" GREEN, r#"<path d="M7 20V5h10.500l-2.500 3.800 2.500 3.800H7"/>"#
    "pulse" GREEN, r#"<path d="M4 12h3.5l2.5-6 4 12 2.5-6H20"/>"#
    "gear" SLATE, r#"<circle cx="12" cy="12" r="3"/><path d="M12 4v2.2M12 17.8V20M4 12h2.2M17.8 12H20M6.3 6.3l1.6 1.6M16.1 16.1l1.6 1.6M6.3 17.7l1.6-1.6M16.1 7.9l1.6-1.6"/>"#
    "display" BLUE, r#"<rect x="4" y="5" width="16" height="11" rx="2"/><path d="M9 20h6M12 16v4"/>"#
    "sound" BLUE, r#"<path d="M5 10v4h3l4 3.5v-11L8 10Z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>"#
    "bluetooth" BLUE, r#"<path d="M7.5 8l9 8-4.5 4V4l4.5 4-9 8"/>"#
    "network" BLUE, r#"<path d="M4.5 10a11 11 0 0 1 15 0M7.5 13.4a6.6 6.6 0 0 1 9 0"/><path d="M12 17.5v.01"/>"#
    "apps" BLUE, r#"<rect x="5" y="5" width="5.5" height="5.5" rx="1.2"/><rect x="13.5" y="5" width="5.5" height="5.5" rx="1.2"/><rect x="5" y="13.5" width="5.5" height="5.5" rx="1.2"/><rect x="13.5" y="13.5" width="5.5" height="5.5" rx="1.2"/>"#
    "update" GREEN, r#"<path d="M12 4.5V15M7.5 10.5L12 15l4.5-4.5M5.5 19h13"/>"#
    "tree" RED, r#"<path d="M12 20v-7M12 16l-3-2.5M12 14.5l3-2.5"/><path d="M8.5 15.5A4.2 4.2 0 0 1 7.3 7.5a4.8 4.8 0 0 1 9.4 0 4.2 4.2 0 0 1-1.2 8"/>"#
    "keyboard" VIOLET, r#"<rect x="3.5" y="7" width="17" height="10.5" rx="2"/><path d="M7 10.6v.01M10.3 10.6v.01M13.7 10.6v.01M17 10.6v.01M8.5 14.2h7"/>"#
    "search" RED, r#"<circle cx="11" cy="11" r="6"/><path d="M15.5 15.5L20 20"/>"#
    "globe" BLUE, r#"<circle cx="12" cy="12" r="8"/><path d="M4 12h16M12 4c2.4 2.3 3.4 5 3.4 8s-1 5.7-3.4 8c-2.4-2.3-3.4-5-3.4-8s1-5.7 3.4-8Z"/>"#
    "folder" AMBER, r#"<path d="M4 7.500A1.5 1.5 0 0 1 5.5 6h4l2 2.500h7A1.5 1.5 0 0 1 20 10v7a1.5 1.5 0 0 1-1.5 1.500h-13A1.5 1.5 0 0 1 4 17Z"/>"#
    "open" SLATE, r#"<path d="M13.5 5H19v5.500M19 5l-8 8M17 14v3.500A1.5 1.5 0 0 1 15.5 19h-9A1.5 1.5 0 0 1 5 17.500v-9A1.5 1.5 0 0 1 6.5 7H10"/>"#
    "copy" SLATE, r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M15 9V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h3"/>"#
    "shield" SLATE, r#"<path d="M12 4l7 2.500v5c0 4.2-2.9 7-7 8.5-4.1-1.5-7-4.3-7-8.500v-5Z"/>"#
    "video" RED, r#"<rect x="3.500" y="6" width="17" height="12" rx="3"/><path d="M10.500 9.500v5l4-2.500Z"/>"#
    "bookmark" RED, r#"<path d="M7 5.500A1.500 1.500 0 0 1 8.500 4h7A1.500 1.500 0 0 1 17 5.500V20l-5-3.800L7 20Z"/>"#
    "clipboard" AMBER, r#"<rect x="6" y="5.500" width="12" height="14.500" rx="2"/><path d="M9.500 5.500V4h5v1.500M9.500 11h5M9.500 14.500h3"/>"#
    "clip-text" SLATE, r#"<path d="M6 7h12M6 11h12M6 15h7"/>"#
    "clip-link" BLUE, r#"<path d="M10 14a3.500 3.500 0 0 0 5 0l3-3a3.500 3.500 0 0 0-5-5l-1 1M14 10a3.500 3.500 0 0 0-5 0l-3 3a3.500 3.500 0 0 0 5 5l1-1"/>"#
    "clip-color" VIOLET, r#"<path d="M12 4.500c2.800 3.300 5 5.900 5 8.800a5 5 0 0 1-10 0c0-2.900 2.200-5.500 5-8.800Z"/>"#
    "clip-image" GREEN, r#"<rect x="4" y="5" width="16" height="14" rx="2"/><circle cx="9" cy="10" r="1.500"/><path d="M5 17l4.500-4 3 2.500L16 12l4 4"/>"#
    "clip-files" AMBER, r#"<path d="M7 4h6.500L18 8.500V18a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Z"/><path d="M13 4.500V9h4.500"/>"#
    "snippet" VIOLET, r#"<path d="M9 6c-2.500.5-4 2.500-4 5.500V17h5v-5H7.500M18 6c-2.500.5-4 2.500-4 5.500V17h5v-5h-2.500"/>"#
    "windows" BLUE, r#"<rect x="4" y="8" width="12" height="11" rx="2"/><path d="M8 8V7a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-2"/>"#
    "close" SLATE, r#"<path d="M7 7l10 10M17 7L7 17"/>"#
    "clock" AMBER, r#"<circle cx="12" cy="12" r="8"/><path d="M12 7.500V12l3 2"/>"#
    "code" SLATE, r#"<path d="M8.5 7.500L4 12l4.5 4.500M15.5 7.500L20 12l-4.500 4.500M13.300 5.500l-2.600 13"/>"#
    "emoji" AMBER, r#"<circle cx="12" cy="12" r="8"/><path d="M8.500 14a4 4 0 0 0 7 0M9.300 9.500v.5M14.700 9.500v.5"/>"#
    "text" SLATE, r#"<path d="M5 7h14M5 12h14M5 17h8"/>"#
    "terminal" SLATE, r#"<rect x="3.5" y="5" width="17" height="14" rx="2"/><path d="M7.5 9.500l3 2.5-3 2.500M13 15h3.5"/>"#
}

/// The glyph of a file that is only text. Windows shows the icon of some editor for all of them.
pub fn text_file(row: &Row) -> Option<(&'static Icon, Color)> {
    if row.kind != "file" {
        return None;
    }
    let (name, hue) = match extension(row).as_str() {
        "js" | "mjs" | "cjs" | "jsx" | "java" | "kt" => ("code", AMBER),
        "ts" | "tsx" | "c" | "h" | "cpp" | "hpp" | "go" | "py" => ("code", BLUE),
        "css" | "scss" | "less" | "cs" | "php" => ("code", VIOLET),
        "html" | "htm" | "xml" | "vue" | "svelte" | "rs" | "rb" | "blood" => ("code", RED),
        "json" | "jsonc" | "toml" | "yaml" | "yml" | "ini" | "sql" | "lua" => ("code", SLATE),
        "sh" | "ps1" | "bat" | "cmd" => ("terminal", GREEN),
        "md" | "txt" | "log" | "csv" => ("text", SLATE),
        _ => return None,
    };
    glyph(name).map(|(icon, _)| (icon, Color::srgb(hue)))
}

fn extension(row: &Row) -> String {
    Path::new(&row.id).extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// bbar's own mark: a drop.
pub static MARK: Icon = Icon { name: "bbar-mark", view: 24.0, body: r#"<path d="M12 2.500c3.6 4.3 6.5 7.7 6.5 11.700a6.5 6.5 0 0 1-13 0C5.5 10.2 8.4 6.8 12 2.500Z" fill="currentColor"/>"# };

/// Stands in front of the search field.
pub static SEARCH: Icon =
    Icon { name: "bbar-find", view: 24.0, body: r#"<g fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><circle cx="10.8" cy="10.8" r="6.8"/><path d="M15.900 15.900L20.5 20.500"/></g>"# };

pub static FORWARD: Icon =
    Icon { name: "bbar-forward", view: 24.0, body: r#"<path d="m9.5 5 7 7-7 7" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>"# };
pub static BACK: Icon =
    Icon { name: "bbar-back", view: 24.0, body: r#"<path d="m14.5 5-7 7 7 7" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>"# };

pub static RETURN: Icon =
    Icon { name: "bbar-return", view: 24.0, body: r#"<path d="M19 6v5a3 3 0 0 1-3 3H6M10 9.500L5.5 14l4.5 4.5" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"# };

pub static ARROW: Icon =
    Icon { name: "bbar-arrow", view: 24.0, body: r#"<path d="M5 12h14M13 6l6 6-6 6" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"# };

/// What an icon is kept under: a name, and its side in pixels of the display, because only that is sharp.
type Key = (String, u32);
/// The key, and what to ask the shell for.
type Wanted = (Key, String);
type Drawn = (Key, Option<Vec<u8>>);

/// Windows' icons, read on another thread the first time a row needs them.
pub struct Shell {
    cache: ImageCache,
    /// `None` for what was asked for, until it is there or if there is none.
    icons: RefCell<HashMap<Key, Option<Image>>>,
    wanted: Sender<Wanted>,
    drawn: Receiver<Drawn>,
}

impl Shell {
    pub fn new(waker: Waker) -> Shell {
        let (wanted, requests) = mpsc::channel::<Wanted>();
        let (done, drawn) = mpsc::channel();
        let wake = waker.clone();
        std::thread::spawn(move || {
            for (key, name) in requests {
                let icon = desktop::icon(&name, key.1);
                if done.send((key, icon)).is_err() {
                    return;
                }
                wake();
            }
        });
        Shell { cache: ImageCache::new(waker), icons: RefCell::default(), wanted, drawn }
    }

    pub fn image(&self, width: u32, height: u32, pixels: Vec<u8>) -> Image {
        self.cache.rgba(width, height, pixels)
    }

    /// The icon of a row, if it is there already. If not, it is on its way.
    pub fn of(&self, row: &Row, scale: f32) -> Option<Image> {
        let (key, name) = source(row)?;
        let key = (key, (ICON * scale).round() as u32);
        let mut icons = self.icons.borrow_mut();
        if let Some(image) = icons.get(&key) {
            return image.clone();
        }
        icons.insert(key.clone(), None);
        // The thread only ends with this program.
        let _ = self.wanted.send((key, name));
        None
    }

    /// Lets go of icons that belong to a single file, because there is no end to them.
    pub fn forget_files(&mut self) {
        self.icons.get_mut().retain(|(key, _), _| !is_path(key));
    }

    /// Takes in what the other thread has read. Returns whether there was anything.
    pub fn poll(&mut self) -> bool {
        let icons = self.icons.get_mut();
        let mut is_new = false;
        for (key, icon) in self.drawn.try_iter() {
            if let Some(pixels) = icon {
                let image = self.cache.rgba(key.1, key.1, pixels);
                icons.insert(key, Some(image));
                is_new = true;
            } else if key.0.starts_with('.') {
                // This one file may be gone, but the next of its type has the same icon.
                icons.remove(&key);
            }
        }
        is_new
    }
}

fn is_path(key: &str) -> bool {
    matches!(key.as_bytes(), [b'/', ..] | [_, b':', ..])
}

/// Files of one type share an icon, but programs have their own.
fn source(row: &Row) -> Option<(String, String)> {
    let same = |name: String| (name.clone(), name);
    if let Some(id) = row.left.strip_prefix("app:") {
        #[cfg(windows)]
        return Some(same(format!(r"shell:AppsFolder\{id}")));
        #[cfg(target_os = "macos")]
        return Some(same(id.to_owned()));
    }
    match row.kind.as_str() {
        "app" | "store" => Some(same(format!(r"shell:AppsFolder\{}", row.id))),
        "window" | "program" | "port" => Some(&row.left).filter(|file| !file.is_empty()).cloned().map(same),
        // One that has no icon of its own.
        "folder" => Some(("folder".to_owned(), std::env::var("SystemRoot").unwrap_or_else(|_| "/usr".to_owned()))),
        "file" => {
            let extension = extension(row);
            let is_own = matches!(extension.as_str(), "exe" | "lnk" | "ico" | "url" | "msi" | "appref-ms");
            Some(if is_own { same(row.id.clone()) } else { (format!(".{extension}"), row.id.clone()) })
        }
        _ => row.id.strip_prefix("open:").filter(|target| target.starts_with("shell:")).map(|target| same(target.to_owned())),
    }
}

/// The colour that `#ff8800`, `#f80` or `rgb(255, 136, 0)` stands for.
pub fn colour(text: &str) -> Option<Color> {
    if let Some(digits) = text.strip_prefix('#') {
        let value = u32::from_str_radix(digits, 16).ok()?;
        let long = match digits.len() {
            // Each digit stands for two.
            3 => (value >> 8 & 15) * 0x11_0000 + (value >> 4 & 15) * 0x1100 + (value & 15) * 0x11,
            6 => value,
            _ => return None,
        };
        return Some(Color::srgb(long));
    }
    let parts = text.to_lowercase();
    let mut parts = parts.strip_prefix("rgb(")?.strip_suffix(')')?.split([',', ' ']).filter(|part| !part.is_empty()).map(|part| part.parse::<u8>().ok());
    let mut next = || parts.next().flatten().map(u32::from);
    Some(Color::srgb(next()? << 16 | next()? << 8 | next()?))
}

/// The letter that stands in for an icon that is missing.
pub fn initial(row: &Row) -> String {
    let name = Path::new(&row.title);
    match row.kind.as_str() {
        "file" => name.extension().map_or_else(String::new, |e| e.to_string_lossy().chars().take(1).collect::<String>().to_uppercase()),
        // It is its own picture.
        "emoji" => row.id.clone(),
        _ => row.title.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default(),
    }
}

/// No icon covers more of its square than this, so that a full square looks as large as a circle.
const COVER: f32 = 0.8;
/// An edge below this vanishes on a dark window, and this much light makes it stand out.
const DARK_EDGE: f32 = 44.0;
const RIM: u8 = 80;

/// Cuts off the empty edge of a picture and scales the rest into the middle of a square of `side` pixels.
pub fn fit(width: usize, height: usize, pixels: &[u8], side: usize) -> Option<Vec<u8>> {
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
