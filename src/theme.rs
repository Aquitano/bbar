//! Sizes, type and colours. The layout follows Raycast's window, measured at 100 %.

use rune::{Color, TextStyle};

pub const WIDTH: f32 = 750.0;
pub const HEIGHT: f32 = 475.0;
pub const SEARCH_HEIGHT: f32 = 64.0;
pub const FOOTER_HEIGHT: f32 = 40.0;
pub const ROW_HEIGHT: f32 = 40.0;
/// How many rows fit above the footer.
pub const ROWS: usize = 9;
/// Headings and answers count as whole ones, so that none is ever cut.
pub const SECTION_HEIGHT: f32 = ROW_HEIGHT;
pub const ANSWER_HEIGHT: f32 = 4.0 * ROW_HEIGHT;
/// Between the window and a row, and between a row and what is in it.
pub const PAD: f32 = 8.0;
/// The list when something stands beside it.
pub const NARROW: f32 = 300.0;
pub const NARROW_NAME: f32 = NARROW - 4.0 * PAD - ICON - GAP;
/// A longer name ends in dots.
pub const NAME_WIDTH: f32 = 420.0;
/// Between an icon and its text.
pub const GAP: f32 = 12.0;
pub const ICON: f32 = 24.0;
/// The height of a key, and the width of one with a single letter.
pub const KEY: f32 = 20.0;
/// What the rows leave free above the footer.
pub const REST: f32 = HEIGHT - SEARCH_HEIGHT - FOOTER_HEIGHT - 2.0 - ROWS as f32 * ROW_HEIGHT;
/// Over how much of its end the list fades out. The next row has nothing to show there yet.
pub const FADE: f32 = PAD;

pub const QUERY: TextStyle = TextStyle::new(18.0, 400.0).lh(26.0);
pub const TITLE: TextStyle = TextStyle::new(14.0, 500.0).lh(20.0);
pub const DETAIL: TextStyle = TextStyle::new(14.0, 400.0).lh(20.0);
/// Where a file is, or what a command belongs to.
pub const ASIDE: TextStyle = TextStyle::new(13.0, 400.0).lh(20.0);
/// A text beside the list.
pub const BODY: TextStyle = TextStyle::new(13.0, 400.0).lh(19.0);
/// What a row is.
pub const KIND: TextStyle = TextStyle::new(12.0, 400.0).lh(20.0);
pub const SMALL: TextStyle = TextStyle::new(12.0, 500.0).lh(16.0);
pub const KEYCAP: TextStyle = TextStyle::new(11.0, 500.0).lh(14.0);
pub const ANSWER: TextStyle = TextStyle::new(32.0, 600.0).lh(40.0).tracking(-0.7);
/// Above a page of the settings, and above each of the first steps.
pub const HEADING: TextStyle = TextStyle::new(20.0, 600.0).lh(28.0).tracking(-0.2);
pub const WELCOME: TextStyle = TextStyle::new(26.0, 600.0).lh(34.0).tracking(-0.4);
/// For an answer with more letters than fit beside its question.
pub const LONG_ANSWER: TextStyle = TextStyle::new(20.0, 600.0).lh(28.0);
pub const ANSWER_LETTERS: usize = 19;

pub struct Theme {
    pub background: Color,
    pub panel: Color,
    pub footer: Color,
    pub text: Color,
    pub accent: Color,
    pub pressed: Color,
    /// Still 4.5:1 on every background here.
    pub weak: Color,
    /// The same on a selected row, which is lighter.
    pub weak_selected: Color,
    /// For what repeats in every row. 4.5:1 on the background alone.
    pub faint: Color,
    /// Over the list while the panel is open.
    pub shade: Color,
    pub line: Color,
    /// Around the action panel.
    pub edge: Color,
    pub selected: Color,
    pub hover: Color,
    pub cap: Color,
    /// A switch that is on, and one that is off.
    pub on: Color,
    pub off: Color,
    pub error: Color,
}

pub fn theme(is_dark: bool) -> Theme {
    if is_dark {
        Theme {
            background: Color::srgb(0x1C1C1C),
            panel: Color::srgb(0x2A2A2A),
            footer: Color::srgb(0x212121),
            text: Color::srgb(0xF5F5F5),
            accent: Color::srgb(0x81B9FF),
            pressed: Color::WHITE.alpha(0.22),
            weak: Color::srgb(0xA3A3A3),
            weak_selected: Color::srgb(0xC0C0C0),
            faint: Color::srgb(0xAAAAAF),
            shade: Color::BLACK.alpha(0.4),
            line: Color::WHITE.alpha(0.10),
            edge: Color::WHITE.alpha(0.18),
            selected: Color::WHITE.alpha(0.16),
            hover: Color::WHITE.alpha(0.05),
            cap: Color::WHITE.alpha(0.08),
            on: Color::srgb(0x2E9E62),
            off: Color::WHITE.alpha(0.20),
            error: Color::srgb(0xFF7B72),
        }
    } else {
        Theme {
            background: Color::srgb(0xFAFAFA),
            panel: Color::srgb(0xFFFFFF),
            footer: Color::srgb(0xF4F4F4),
            text: Color::srgb(0x1A1A1A),
            accent: Color::srgb(0x1964C5),
            pressed: Color::BLACK.alpha(0.14),
            weak: Color::srgb(0x636363),
            weak_selected: Color::srgb(0x575757),
            faint: Color::srgb(0x656569),
            shade: Color::BLACK.alpha(0.10),
            line: Color::BLACK.alpha(0.10),
            edge: Color::BLACK.alpha(0.16),
            selected: Color::BLACK.alpha(0.08),
            hover: Color::BLACK.alpha(0.035),
            cap: Color::BLACK.alpha(0.06),
            on: Color::srgb(0x1F7A4A),
            off: Color::BLACK.alpha(0.30),
            error: Color::srgb(0xB3261E),
        }
    }
}
