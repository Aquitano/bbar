//! The settings window: the pages, a search over all of them, and the first steps of a new user.
//!
//! What there is to set comes from `core/settings.blood`. Here is only how it looks and where the user is in it.

use std::time::Instant;

use rune::tok::motion;
use rune::{Align, Color, Cx, El, GrowthSpec, Key, KeyEvent, Mods, PhysicalKey, PhysicalKeyCode, WindowEvent, ScrollFade, ScrollSpec, SharedWindowSpec, TextEdit, Titlebar, Transition, Tx, col, el, icon, row, spacer, text, text_input};

use crate::letters;
use crate::core::{Row, Setting, Settings};
use crate::icons::{self, ARROW, MARK, RETURN, SEARCH};
use crate::state::{self, State};
use crate::theme::*;
use crate::view::{cap, key_name, keys, parts, picture, switch};

pub const WINDOW: &str = "settings";
const SIZE: (f32, f32) = (860.0, 600.0);
const SEARCH_FIELD: &str = "settings-search";
/// Above the pages, where the window can be moved and has its buttons.
const BAND: f32 = 40.0;
const SIDEBAR: f32 = 220.0;
/// How wide the settings and the first steps get.
const CONTENT: f32 = 560.0;
const STEPS: usize = 4;

/// The id, the icon and the name of every page.
const PAGES: [(&str, &str, &str); 5] =
    [("general", "gear", "General"), ("search", "search", "Search"), ("letters", "letters", "App Letters"), ("features", "apps", "Features"), ("shortcuts", "keyboard", "Shortcuts")];

pub struct Window {
    pub settings: Settings,
    page: String,
    query: TextEdit,
    /// Whether the user is in this window. The hotkey does what it always does while they are not.
    pub is_in_front: bool,
    /// What is held, which the first steps show on the keys there.
    held: Mods,
    /// When the large button turned the app letters on. The second click of two is not meant for the next step.
    turned_on: Option<Instant>,
    recording: Recording,
    #[cfg(windows)]
    altgr: bool,
    apps: TextEdit,
    selected: usize,
}

fn app_results(window: &Window) -> Vec<usize> {
    let query = window.apps.text.to_lowercase();
    window.settings.lines.iter().enumerate().filter_map(|(index, line)| {
        if line.kind != "app" { return None; }
        let title = line.title.to_lowercase();
        query.split_whitespace().all(|word| title.contains(word)).then_some(index)
    }).collect()
}

fn add_app(s: &mut State, title: &str, file: &str, tx: &mut Tx) {
    s.set("add-app", title, file, tx);
    if s.settings.as_ref().is_some_and(|window| window.settings.records == "add-app") {
        tx.focus("app-search", false);
        return;
    }
    let row = format!("set-letter-letter:{title}");
    tx.instant();
    tx.focus_in(&row, "record", true);
    tx.scroll_center(row);
}

fn picker_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(window) = &mut s.settings else { return false };
    if !matches!(event.key, Key::Escape | Key::Up | Key::Down | Key::Enter) { return false; }
    let results = app_results(window);
    match event.key {
        Key::Escape => {
            s.stop_recording(tx);
            tx.focus("add-app", true);
        }
        Key::Up | Key::Down if !results.is_empty() => {
            let at = if event.key == Key::Up { window.selected.saturating_sub(1) } else { (window.selected + 1).min(results.len() - 1) };
            tx.scroll_into_view(format!("pick-{at}"));
            window.selected = at;
        }
        Key::Enter if tx.focused() == Some("app-search") || !tx.focus_visible() => {
            if !tx.key_repeat() && let Some(&index) = results.get(window.selected) {
                let app = window.settings.lines[index].clone();
                add_app(s, &app.title, &app.file, tx);
            }
        }
        _ => return false,
    }
    true
}

fn picker(window: &Window, scale: f32, t: &Theme, dark: bool) -> El {
    let results = app_results(window);
    let search = row().w_full().h(36.0).center_y().gap(PAD).px(PAD * 1.5).radius(PAD).fill(t.cap)
        .child(icon(&SEARCH, 16.0).color(t.weak))
        .child(text_input(&window.apps, DETAIL).key("app-search").label("Search installed apps").single_line().grow(1.0)
            .color(t.text).caret_color(t.accent).placeholder("Search installed apps…", t.weak)
            .on_edit(|s: &mut State| s.settings.as_mut().map_or(&mut s.action_query, |window| &mut window.apps))
            .on_input_change(|s: &mut State, _| {
                if let Some(window) = &mut s.settings { window.selected = 0; }
            }));
    let empty = results.is_empty();
    // Only request icons for visible rows, so a search doesn't queue behind the whole Start menu.
    let rows = col().key("matches").w_full().growth(GrowthSpec::default()).virtual_rows(results.len(), 44.0, |_: &State, index| format!("pick-{index}").into(), move |s: &State, index| {
        let Some(window) = &s.settings else { return el() };
        let Some(app) = window.settings.lines.get(results[index]) else { return el() };
        let t = &theme(dark);
        let (title, file) = (app.title.clone(), app.file.clone());
        let pic = picture(s, &Row { kind: "window".into(), left: file.clone(), title: title.clone(), ..Row::default() }, scale, t);
        let selected = index == window.selected;
        row().key(format!("pick-{index}")).role("button").label(format!("Add {title}")).a11y_selected(selected)
            .w_full().h(44.0).px(PAD * 2.0).center_y().gap(GAP).radius(PAD)
            .fill(if selected { t.selected } else { Color::TRANSPARENT }).hover_fill(t.hover)
            .child(pic).child(text(title.clone()).font(TITLE).color(t.text).grow(1.0).truncate())
            .child(text(app.detail.clone()).font(SMALL).color(t.weak))
            .children(selected.then(|| icon(&RETURN, 16.0).color(t.weak)))
            .on_press(move |s: &mut State, tx: &mut Tx| add_app(s, &title, &file, tx))
    });
    let header = row().w_full().h(34.0).center_y().child(text("Add App").font(HEADING).color(t.text)).child(spacer())
        .child(button("cancel-add", "Cancel", t).on_press(|s: &mut State, tx: &mut Tx| s.stop_recording(tx)));
    let list = col().key(format!("installed-{}", window.apps.text)).w_full().min_h(0.0).grow(1.0).scroll(ScrollSpec::default())
        .children(empty.then(|| text("No matching apps").key("empty").font(DETAIL).color(t.weak)))
        .child(rows);
    row().w_full().h_full().child(sidebar(window, false, t)).child(el().w(1.0).h_full().fill(t.line))
        .child(col().grow(1.0).min_w(0.0).h_full().items_center().px(PAD * 4.0).pb(PAD * 3.0).child(el().w_full().h(BAND).window_drag())
            .child(col().w_full().max_w(CONTENT).grow(1.0).min_h(0.0).gap(PAD * 2.0).child(header).child(search).child(list)))
}

impl Window {
    pub fn new(settings: Settings, page: &str) -> Window {
        Window {
            #[cfg(windows)]
            altgr: crate::typist::uses_altgr(),
            settings, page: page.to_owned(), query: TextEdit::new(""), is_in_front: true, held: Mods::NONE, turned_on: None, recording: Recording::default(), apps: TextEdit::new(""), selected: 0,
        }
    }

    pub fn reset_recording(&mut self) {
        self.recording = Recording::default();
    }

    fn line(&self, id: &str) -> Option<&Setting> {
        self.settings.lines.iter().find(|line| line.id == id)
    }

    /// The name of the key to hold for the app letters.
    fn letters_key(&self) -> &str {
        let Some(line) = self.line("letters-key") else { return "" };
        line.choices.split('|').filter_map(|choice| choice.split_once('=')).find(|(id, _)| *id == line.value).map_or("", |(_, name)| name)
    }

    fn is_on(&self, id: &str) -> bool {
        self.line(id).is_some_and(|line| line.value == "On")
    }
}

pub fn spec() -> SharedWindowSpec<State> {
    SharedWindowSpec::new(WINDOW, "bbar Settings", SIZE, view)
        .min_size((720.0, 480.0))
        .centered()
        .titlebar(Titlebar::new(BAND))
        .poll(|s, _, tx| s.poll(tx))
        .on_window_event(record_side)
        .on_key_capture(on_key)
        .on_mods(|s, held, tx| {
            let Some(window) = &mut s.settings else { return };
            let old = window.held;
            window.held = held;
            if window.settings.records != "letters-key" { return; }
            if held.is_empty() && !old.is_empty() {
                finish_modifiers(s, tx);
            } else {
                let previous = letters::modifiers(old.ctrl, old.alt, old.shift, old.logo);
                let current = letters::modifiers(held.ctrl, held.alt, held.shift, held.logo);
                if current & !previous != 0 { window.recording.mask |= current; }
            }
        })
        .on_focus(|s, is_focused, tx| {
            let Some(window) = &mut s.settings else { return };
            #[cfg(windows)]
            if is_focused && !window.is_in_front { window.altgr = crate::typist::uses_altgr(); }
            window.is_in_front = is_focused;
            if !is_focused && !window.settings.records.is_empty() {
                s.stop_recording(tx);
            }
        })
        .on_close(|s, tx| {
            s.on("set-closed", "", tx);
            s.settings = None;
        })
}

fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(window) = &mut s.settings else { return false };
    if window.settings.records == "add-app" {
        return picker_key(s, event, tx);
    }
    if window.settings.records == "letters-key" {
        if tx.key_repeat() { return true; }
        window.reset_recording();
        let key = state::keys(event, tx).filter(|key| *key == window.settings.hotkey).unwrap_or_else(|| recorded_letters_key(event));
        s.set("key", "", &key, tx);
        return true;
    }
    let Some(pressed) = state::keys(event, tx) else { return false };
    // A long press is one press, but it can move in a text.
    if tx.key_repeat() && (!window.settings.records.is_empty() || matches!(pressed.as_str(), "enter" | "escape")) {
        return true;
    }
    if !window.settings.records.is_empty() {
        if tx.text_focused() {
            // Whoever goes on to search does not want to set it anymore.
            s.stop_recording(tx);
            return false;
        }
        s.set("key", "", &pressed, tx);
        return true;
    }
    match pressed.as_str() {
        "escape" if !window.query.text.is_empty() => window.query = TextEdit::new(""),
        "escape" => tx.close_window(),
        "ctrl+f" if window.settings.step == 0 => tx.focus(SEARCH_FIELD, false),
        "up" | "down" if window.settings.step == 0 && window.query.text.is_empty() => {
            let at = PAGES.iter().position(|(id, ..)| *id == window.page).unwrap_or(0);
            let next = if pressed == "up" { at.saturating_sub(1) } else { (at + 1).min(PAGES.len() - 1) };
            open_page(s, PAGES[next].0, tx);
        }
        // Unless the keyboard has gone to something else, which a press of the mouse on it does not mean.
        "enter" if window.settings.step > 0 && !(tx.focused().is_some() && tx.focus_visible()) => go_on(s, tx),
        _ => return false,
    }
    true
}

/// A shared window reports the set through on_mods. Only a physical
/// key event distinguishes the left and right keys or identifies AltGr.
#[derive(Default)]
struct Recording {
    mask: u8,
    single: &'static str,
}

fn record_side(s: &mut State, event: &WindowEvent, tx: &mut Tx) -> bool {
    use PhysicalKeyCode as Code;
    let Some(window) = &mut s.settings else { return false };
    if window.settings.records != "letters-key" { return false; }
    let WindowEvent::Key(event) = event else { return false };
    let PhysicalKey::Code(code) = event.physical_key else { return false };
    let (bit, side) = match code {
        Code::Fn | Code::Hyper | Code::Meta => {
            if event.pressed { s.set("key", "", "custom:unsupported", tx); }
            return true;
        }
        Code::ShiftLeft => (letters::SHIFT, "shiftleft"),
        Code::ShiftRight => (letters::SHIFT, "shiftright"),
        Code::ControlLeft => (letters::CTRL, "controlleft"),
        Code::ControlRight => (letters::CTRL, if cfg!(windows) { "controlright" } else { "unsupported" }),
        Code::AltLeft => (letters::ALT, "altleft"),
        Code::AltRight => (letters::ALT, if cfg!(windows) { "altright" } else { "rightopt" }),
        Code::SuperLeft => (letters::LOGO, "superleft"),
        Code::SuperRight => (letters::LOGO, if cfg!(windows) { "superright" } else { "rightcmd" }),
        _ => return false,
    };
    if event.pressed {
        window.recording.mask |= bit;
        window.recording.single = side;
    } else if window.held.is_empty() {
        finish_modifiers(s, tx);
    }
    false
}

fn finish_modifiers(s: &mut State, tx: &mut Tx) {
    let Some(window) = &mut s.settings else { return };
    let Recording { mask, single } = std::mem::take(&mut window.recording);
    if mask == 0 { return; }
    let key = if mask.count_ones() > 1 {
        letters::modifier_names(mask)
    } else if single.is_empty() {
        match mask {
            letters::SHIFT => "shiftleft",
            letters::CTRL => "controlleft",
            letters::ALT => "altleft",
            _ => "superleft",
        }.to_owned()
    } else { single.to_owned() };
    #[cfg(windows)]
    if key == "altright" && !crate::typist::uses_altgr() {
        s.set("change", "letters-key", "ralt", tx);
        return;
    }
    s.set("key", "", &format!("custom:{key}"), tx);
}

fn recorded_letters_key(event: &KeyEvent) -> String {
    let mods = event.mods;
    let key = match event.key {
        Key::Escape => return "escape".to_owned(),
        _ if !mods.is_empty() => return "shortcut".into(),
        Key::Function(n) if (1..=if cfg!(windows) { 24 } else { 20 }).contains(&n) => return format!("custom:f{n}"),
        Key::Insert => "insert",
        Key::Pause if cfg!(windows) => "pause",
        Key::ContextMenu => "contextmenu",
        Key::CapsLock if cfg!(windows) => "capslock",
        Key::Text(_) | Key::Enter | Key::Command(_) => return "typing".into(),
        _ => "unsupported",
    };
    format!("custom:{key}")
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // As in every dialog of Windows.
    cx.press_on_return();
    let t = theme(cx.system_dark());
    let scale = cx.env().scale;
    let Some(window) = &s.settings else { return el().fill(t.background) };
    let content = if window.settings.records == "add-app" {
        picker(window, scale, &t, cx.system_dark())
    } else if window.settings.step > 0 {
        first_steps(s, window, scale, &t)
    } else {
        pages(s, window, scale, &t)
    };
    el().w_full().h_full().fill(t.background).child(content)
}

type Scene = (&'static str, fn(&mut State));

/// What a debug build can draw without a window: `bbar --scene letters --window settings --snap page.png`.
pub const SCENES: &[Scene] = &[
    ("general", |s| scene(s, "general", 0)),
    ("search", |s| scene(s, "search", 0)),
    ("letters", |s| scene(s, "letters", 0)),
    ("features", |s| scene(s, "features", 0)),
    ("shortcuts", |s| scene(s, "shortcuts", 0)),
    ("step-1", |s| scene(s, "general", 1)),
    ("step-2", |s| scene(s, "general", 2)),
    ("step-3", |s| scene(s, "general", 3)),
    ("step-4", |s| scene(s, "general", 4)),
    #[cfg(windows)]
    ("letters-altgr", |s| {
        s.letters_scene("change\tletters-key\tralt");
        if let Some(window) = &mut s.settings { window.altgr = true; }
        rune::scene_window(spec());
    }),
    ("letters-launcher-removed", State::removed_scene),
    ("letters-record", |s| {
        s.letters_scene("record\tletters-key\t");
        rune::scene_window(spec());
    }),
    ("letters-picker", |s| {
        s.letters_scene("add-app\t\t");
        if let Some(window) = &mut s.settings {
            window.apps = TextEdit::new("code");
            window.apps.focused = true;
        }
        rune::scene_window(spec());
    }),
    ("letters-removed", |s| {
        s.letters_scene("remove-letter\tSpotify\t");
        rune::scene_window(spec());
    }),
];

fn scene(s: &mut State, page: &str, step: usize) {
    s.show_settings(page, step);
    rune::scene_window(spec());
}

/// Goes to a page. What still waits for keys does not anymore.
fn open_page(s: &mut State, page: &str, tx: &mut Tx) {
    s.stop_recording(tx);
    if let Some(window) = &mut s.settings {
        window.page = page.to_owned();
        window.query = TextEdit::new("");
    }
    // Only what changes on a page moves, not the page itself.
    tx.instant();
}

// The pages

fn pages(s: &State, window: &Window, scale: f32, t: &Theme) -> El {
    let typed = window.query.text.trim().to_lowercase();
    let is_search = !typed.is_empty();
    let mut content = col().w_full().max_w(CONTENT).gap(PAD * 2.0);
    for (id, _, name) in PAGES.into_iter().filter(|(id, ..)| is_search || *id == window.page) {
        let lines: Vec<&Setting> = window.settings.lines.iter().filter(|line| line.page == id && (!is_search || is_found(line, &typed))).collect();
        if !lines.is_empty() {
            content = content.child(row().key(format!("name-{id}")).h(34.0).center_y().child(text(name).font(HEADING).color(t.text))).children(cards(s, window, &lines, scale, t));
        }
    }
    if is_search && !window.settings.lines.iter().any(|line| is_found(line, &typed)) {
        content = content.child(text(format!("Nothing fits “{}”", window.query.text.trim())).font(DETAIL).color(t.weak));
    }
    let page = if is_search { "found" } else { &window.page };
    row()
        .w_full()
        .h_full()
        .child(sidebar(window, is_search, t))
        .child(el().w(1.0).h_full().fill(t.line))
        .child(
            col().grow(1.0).min_w(0.0).h_full().child(el().w_full().h(BAND).window_drag()).child(
                // A page of its own for each, or the next one would start where the last one was scrolled to.
                col().key(format!("page-{page}")).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).scroll_fade(ScrollFade::strength(PAD * 3.0).full_at(PAD * 3.0)).items_center().px(PAD * 4.0).pb(PAD * 4.0).child(content),
            ),
        )
}

/// Whether every word is somewhere in the line or the name of its page.
fn is_found(line: &Setting, typed: &str) -> bool {
    let page = PAGES.iter().find(|(id, ..)| *id == line.page).map_or("", |(.., name)| name);
    let all = format!("{page} {} {} {} {}", line.section, line.title, line.detail, line.value).to_lowercase();
    line.kind != "note" && typed.split_whitespace().all(|word| all.contains(word))
}

fn sidebar(window: &Window, is_search: bool, t: &Theme) -> El {
    let entry = |key: &str, glyph: &str, name: &'static str, is_here: bool| {
        let picture = icons::glyph(glyph).map(|(glyph, colour)| el().size(20.0, 20.0).radius(5.0).center().fill(colour).child(icon(glyph, 14.0).color(Color::WHITE)));
        row()
            .key(format!("go-{key}"))
            .role("tab")
            .label(name)
            .a11y_selected(is_here)
            .focusable(true)
            .h(34.0)
            .px(PAD)
            .gap(10.0)
            .radius(PAD)
            .center_y()
            .fill(if is_here { t.selected } else { Color::TRANSPARENT })
            .hover_fill(if is_here { t.selected } else { t.hover })
            .press_fill(t.pressed)
            .children(picture)
            .child(text(name).font(DETAIL).color(t.text))
    };
    let field = row()
        .h(34.0)
        .px(PAD)
        .gap(10.0)
        .mb(PAD)
        .radius(PAD)
        .center_y()
        .fill(t.cap)
        .child(el().size(20.0, 20.0).center().child(icon(&SEARCH, 16.0).color(t.weak)))
        .child(
            text_input(&window.query, DETAIL)
                .key(SEARCH_FIELD)
                .label("Search settings")
                .on_focus_change(|s: &mut State, focused, tx| {
                    if focused && s.settings.as_ref().is_some_and(|w| !w.settings.records.is_empty()) { s.stop_recording(tx); }
                })
                .single_line()
                .grow(1.0)
                .color(t.text)
                .caret_color(t.accent)
                .placeholder("Search settings…", t.weak)
                .on_edit(|s: &mut State| s.settings.as_mut().map_or(&mut s.action_query, |window| &mut window.query)),
        );
    let mut list = col().w(SIDEBAR).min_w(SIDEBAR).h_full().px(PAD + 4.0).pb(PAD + 4.0).gap(2.0).fill(t.footer).child(el().w_full().h(BAND).window_drag()).child(field);
    for (id, glyph, name) in PAGES {
        list = list.child(entry(id, glyph, name, !is_search && id == window.page).on_press(move |s: &mut State, tx: &mut Tx| open_page(s, id, tx)));
    }
    let shown = if window.settings.records == "letters-key" { "" } else { &window.settings.notice };
    let mut notice = row().w_full().px(PAD).pb(PAD).gap(PAD).center_y()
        .child(text(shown.to_owned()).grow(1.0).min_w(0.0).font(SMALL).color(if window.settings.is_error { t.error } else { t.weak }).wrap());
    if let Some(title) = shown.strip_prefix("Removed ") && !title.ends_with("→ Add App") {
        let title = title.to_owned();
        notice = notice.child(button("undo-remove", "Undo", t).on_press(move |s: &mut State, tx: &mut Tx| s.set("undo-remove", &title, "", tx)));
    }
    // Only for those who work on bbar. Everybody else sees them once.
    let steps = cfg!(debug_assertions).then(|| {
        entry("steps", "flag", "First Steps", false).on_press(|s: &mut State, tx: &mut Tx| {
            open_page(s, "general", tx);
            s.set("step", "", "1", tx);
        })
    });
    list.child(spacer()).child(notice).children(steps)
}

/// A card for each heading.
fn cards(s: &State, window: &Window, lines: &[&Setting], scale: f32, t: &Theme) -> Vec<El> {
    lines
        .chunk_by(|one, next| one.section == next.section)
        .map(|lines| {
            let heading = if lines[0].section.is_empty() { None } else if lines[0].section == "Your Apps" && lines[0].page == "letters" {
                Some(row().w_full().h(30.0).center_y().px(PAD * 2.0).mt(PAD).child(text(lines[0].section.clone()).font(SMALL).color(t.weak)).child(spacer()).child(button("add-app", "Add App…", t).on_press(|s: &mut State, tx: &mut Tx| {
                    open_page(s, "letters", tx);
                    if let Some(window) = &mut s.settings {
                        window.apps = TextEdit::new("");
                        window.selected = 0;
                    }
                    s.set("add-app", "", "", tx);
                    tx.focus("app-search", false);
                })))
            } else { Some(text(lines[0].section.clone()).font(SMALL).color(t.weak).ml(PAD * 2.0).mt(PAD)) };
            col().key(format!("card-{}-{}", lines[0].page, lines[0].section)).w_full().gap(PAD).children(heading).child(card(lines.iter().map(|line| setting(s, window, line, scale, t)), t))
        })
        .collect()
}

fn card(lines: impl Iterator<Item = El>, t: &Theme) -> El {
    let mut card = col().w_full().radius(12.0).fill(t.hover).border(1.0, t.line);
    for (index, line) in lines.enumerate() {
        card = card.children((index > 0).then(|| el().key(format!("line-{index}")).h(1.0).mx(PAD * 2.0).fill(t.line))).child(line);
    }
    card
}

/// The name and what it does on the left, and one control on the right.
fn setting(s: &State, window: &Window, line: &Setting, scale: f32, t: &Theme) -> El {
    // Among the features in the first steps every line has one.
    let has_picture = matches!(line.page.as_str(), "features" | "shortcuts") || line.kind == "letter" || window.settings.step == 3;
    let picture = (has_picture && line.kind != "note").then(|| {
        let kind = if line.file.is_empty() { "" } else { "window" };
        picture(s, &Row { kind: kind.to_owned(), icon: line.icon.clone(), title: line.title.clone(), left: line.file.clone(), ..Row::default() }, scale, t)
    });
    let is_letter = line.kind == "letter";
    let (detail, color) = (line.detail.as_str(), t.weak);
    #[cfg(windows)]
    let (detail, color) = if window.altgr && line.page == "letters" && window.line("letters-key").is_some_and(|key| key.value == "ralt") {
        match line.id.as_str() {
            "plugin:letters" => ("Open an app or switch to it by pressing its letter", t.weak),
            "letters-key" => ("This keyboard uses Right Alt for typing. Choose another key.", t.error),
            _ => (detail, color),
        }
    } else { (detail, color) };
    let detail = (!detail.is_empty() && !is_letter).then(|| found(detail, window, color, t).font(KIND.lh(17.0)).wrap());
    let body = row()
        .key(format!("set-{}-{}", line.kind, line.id))
        .w_full()
        .min_h(if detail.is_none() { 44.0 } else { 58.0 })
        .px(PAD * 2.0)
        .py(PAD)
        .gap(GAP)
        .center_y()
        .children(picture)
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(found(&line.title, window, t.text, t).font(TITLE).truncate()).children(detail));
    let is_waiting = window.settings.records == line.id;
    let (id, value) = (line.id.clone(), line.value.clone());
    match line.kind.as_str() {
        // The whole line is the switch, because it is easier to hit.
        "switch" => body
            .role("switch")
            .label(line.title.clone())
            .checked(line.value == "On")
            .focusable(true)
            .radius(12.0)
            .hover_fill(t.hover)
            .on_press(move |s: &mut State, tx: &mut Tx| s.set("change", &id, "", tx))
            .child(switch(line.value == "On", t)),
        "choice" if line.id == "letters-key" && is_waiting => {
            let ask = if window.settings.is_error { window.settings.notice.as_str() } else { "Press a key or keys" };
            body.child(recorder(line, true, ask, "", t))
        }
        "choice" => body.child(choices(line, t)),
        "keys" => body.child(recorder(line, is_waiting, "Press the new keys", &keys_text(&line.value), t)),
        "letter" => {
            let title = line.title.clone();
            let remove = control("remove", format!("Remove {title}"), t).group_opacity(0.0, 1.0)
                .on_press(move |s: &mut State, tx: &mut Tx| s.set("remove-letter", &title, "", tx))
                .child(text("×").font(TITLE).color(t.weak));
            let shared = (!line.detail.is_empty() && !is_waiting).then(|| text(line.detail.clone()).font(KIND.lh(17.0)).color(t.weak).truncate());
            let ask = if line.choices == "pinned" { "Press a letter · Backspace to reset" } else { "Press a letter" };
            body.hover_group().children(shared).child(recorder(line, is_waiting, ask, &line.value, t)).child(remove)
        }
        "name" => {
            let is_keys = line.choices == "keys";
            let change = if is_keys {
                recorder(line, is_waiting, "Press the new keys", &keys_text(&line.value), t)
            } else {
                let id = line.id.clone();
                frame(control("alias", format!("Change {}", line.value), t), t).on_press(move |s: &mut State, tx: &mut Tx| s.set("alias", &id, "", tx)).child(text(line.value.clone()).font(SMALL).color(t.text))
            };
            let kind = line.choices.clone();
            body.child(change).child(button("remove", "Remove", t).on_press(move |s: &mut State, tx: &mut Tx| s.set("remove", &id, &kind, tx)))
        }
        "hidden" => body.child(button("show", "Show Again", t).on_press(move |s: &mut State, tx: &mut Tx| s.set("show", &id, &value, tx))),
        _ => body,
    }
}

/// A text in which the words that were searched for stand out.
fn found(title: &str, window: &Window, colour: Color, t: &Theme) -> El {
    let (typed, low) = (window.query.text.trim().to_lowercase(), title.to_lowercase());
    // Some letters get longer in lower case, and then the places would not fit.
    match typed.split_whitespace().find_map(|word| Some((low.find(word)?, word.len()))) {
        Some((at, len)) if low.len() == title.len() && title.is_char_boundary(at) && title.is_char_boundary(at + len) => {
            parts(&format!("{}\u{1}{}\u{1}{}", &title[..at], &title[at..at + len], &title[at + len..]), colour, t.accent)
        }
        _ => text(title.to_owned()).color(colour),
    }
}

/// `Ctrl+Alt+V`, or `⌘⌥V` on a Mac.
fn keys_text(chord: &str) -> String {
    chord.split('+').filter(|key| !key.is_empty()).map(key_name).collect::<Vec<_>>().join(if cfg!(target_os = "macos") { "" } else { "+" })
}

/// What stands in a frame can be changed by a press on it.
fn frame(control: El, t: &Theme) -> El {
    control.min_w(28.0).border(1.0, t.edge)
}

fn control(key: &'static str, label: String, t: &Theme) -> El {
    row().key(key).role("button").label(label).focusable(true).h(28.0).px(PAD).gap(PAD).radius(6.0).center().hover_fill(t.cap).press_fill(t.pressed)
}

fn button(key: &'static str, label: &'static str, t: &Theme) -> El {
    control(key, label.to_owned(), t).fill(t.cap).child(text(label).font(SMALL).color(t.text))
}

/// Shows keys, and takes new ones after a press on them.
fn recorder(line: &Setting, is_waiting: bool, asks: &str, shown: &str, t: &Theme) -> El {
    let id = line.id.clone();
    let body = control("record", format!("Change {}", line.title), t).on_press(move |s: &mut State, tx: &mut Tx| s.set("record", &id, "", tx));
    if is_waiting {
        return body.fill(t.accent.alpha(0.16)).border(1.0, t.accent).child(text(asks.to_owned()).font(SMALL).color(t.text));
    }
    frame(body, t).child(text(shown.to_owned()).font(SMALL).color(t.text))
}

fn choices(line: &Setting, t: &Theme) -> El {
    let mut all = row().role("radiogroup").label(line.title.clone()).h(30.0).padding(2.0).radius(PAD).fill(t.cap);
    for (value, name) in line.choices.split('|').filter_map(|choice| choice.split_once('=')) {
        let is_chosen = value == line.value;
        let (id, value) = (line.id.clone(), value.to_owned());
        all = all.child(
            row()
                .key(format!("choice-{value}"))
                .role("radio")
                .label(name.to_owned())
                .checked(is_chosen)
                .focusable(true)
                .h_full()
                .px(10.0)
                .radius(6.0)
                .center()
                .fill(if is_chosen { t.selected } else { Color::TRANSPARENT })
                .hover_fill(if is_chosen { t.selected } else { t.hover })
                .on_press(move |s: &mut State, tx: &mut Tx| if id == "letters-key" && value.starts_with("custom") {
                    if let Some(window) = &mut s.settings { window.reset_recording(); }
                    s.set("record", "letters-key", "", tx);
                } else {
                    #[cfg(windows)]
                    if id == "letters-key" && value == "ralt" && crate::typist::uses_altgr() {
                        s.set("change", &id, "altgr", tx);
                        return;
                    }
                    s.set("change", &id, &value, tx)
                })
                .child(text(name.to_owned()).font(SMALL).color(if is_chosen { t.text } else { t.weak })),
        );
    }
    all
}

// The first steps

fn go_on(s: &mut State, tx: &mut Tx) {
    let Some(window) = &mut s.settings else { return };
    match window.settings.step {
        // The step is about this, so the large button does it.
        2 if !window.is_on("plugin:letters") => {
            window.turned_on = Some(Instant::now());
            s.set("change", "plugin:letters", "", tx);
        }
        2 if window.turned_on.is_some_and(|at| at.elapsed() < state::DOUBLE) => {}
        STEPS => s.leave_settings("", tx),
        step => s.set("step", "", &(step + 1).to_string(), tx),
    }
}

fn first_steps(s: &State, window: &Window, scale: f32, t: &Theme) -> El {
    let step = window.settings.step;
    let some = |ids: &[&str]| card(ids.iter().filter_map(|id| window.line(id)).map(|line| setting(s, window, line, scale, t)), t);
    let has_letters = window.is_on("plugin:letters");
    let (says, colour) = if step == 1 { welcome(window, t) } else { (String::new(), t.weak) };
    let (title, about, body) = match step {
        1 => ("Welcome to bbar", says, hotkey(window, t)),
        2 => (
            "Switch apps with one letter",
            if has_letters { format!("Try it: hold {}", window.letters_key()) } else { window.line("plugin:letters").map_or(String::new(), |line| line.detail.clone()) },
            col().w_full().gap(PAD * 2.0).child(open_apps(s, window, has_letters, scale, t)).child(some(&["letters-key"])),
        ),
        3 => ("Pick what you want", "You can change all of this later in the settings".to_owned(), some(&["autostart", "plugin:clips", "plugin:snippets", "plugin:files"])),
        _ => ("You are ready", "Try one of these now".to_owned(), examples(window, t)),
    };
    let dots = row().gap(6.0).center_y().motion(motion::SNAP).children(
        (1..=STEPS).map(|at| el().key(format!("dot-{at}")).size(if at == step { 18.0 } else { 6.0 }, 6.0).radius(3.0).fill(if at == step { t.accent } else { t.weak.alpha(0.45) })),
    );
    let large = |key: &'static str, name: &str| control(key, name.to_owned(), t).h(32.0).px(PAD * 1.5).radius(PAD);
    let back = (step > 1).then(|| {
        large("back", "Back").fill(t.cap).on_press(move |s: &mut State, tx: &mut Tx| s.set("step", "", &(step - 1).to_string(), tx)).child(text("Back").font(TITLE).color(t.text))
    });
    let is_offer = step == 2 && !has_letters;
    // The way out always stands beside the large button.
    let later = match step {
        1 => Some(large("skip", "Skip").on_press(|s: &mut State, tx: &mut Tx| s.leave_settings("", tx)).child(text("Skip").font(TITLE).color(t.weak))),
        2 if is_offer => Some(large("later", "Not Now").on_press(|s: &mut State, tx: &mut Tx| s.set("step", "", "3", tx)).child(text("Not Now").font(TITLE).color(t.weak))),
        _ => None,
    };
    let name = if is_offer { "Turn On" } else if step == STEPS { "Start Using bbar" } else { "Continue" };
    let next = large("next", name)
        .px(PAD * 2.0)
        .fill(t.accent)
        .hover_fill(t.accent.alpha(0.88))
        .on_press(go_on)
        .child(text(name).font(TITLE).color(t.background))
        .child(icon(&RETURN, 13.0).color(t.background.alpha(0.7)));
    col()
        .w_full()
        .h_full()
        .items_center()
        .child(el().w_full().h(BAND).window_drag())
        .child(
            col()
                .key(format!("step-{step}"))
                // The next step comes up a little, and the last one is gone at once, or their texts would mix.
                .transition(Transition::asymmetric(Transition::opacity().combined(Transition::offset(0.0, PAD)), Transition::none()))
                .w(CONTENT)
                .grow(1.0)
                .min_h(0.0)
                .center()
                .gap(PAD * 3.0)
                .children((step == 1).then(|| icon(&MARK, 56.0).color(t.accent)))
                .child(col().items_center().gap(PAD).child(text(title).font(WELCOME).color(t.text)).child(text(about).font(DETAIL).color(colour).wrap().align(Align::Center)))
                .child(body),
        )
        .child(row().w(CONTENT).h(72.0).center_y().child(row().w(0.0).grow(1.0).children(back)).child(dots).child(row().w(0.0).grow(1.0).gap(PAD).child(spacer()).children(later).child(next)))
}

/// What the first step says about the hotkey now.
fn welcome(window: &Window, t: &Theme) -> (String, Color) {
    let settings = &window.settings;
    if !settings.notice.is_empty() && settings.is_error {
        (settings.notice.clone(), t.error)
    } else if settings.records == "hotkey" {
        ("Press the new keys, or Esc to keep these".to_owned(), t.accent)
    } else if settings.has_tried {
        ("That works".to_owned(), t.on)
    } else {
        ("Press these keys to open it from anywhere".to_owned(), t.weak)
    }
}

fn hotkey(window: &Window, t: &Theme) -> El {
    let settings = &window.settings;
    let caps = settings.hotkey.split('+').map(|key| {
        // Whoever holds one sees that bbar notices.
        let is_held = match key {
            "ctrl" => window.held.cmd,
            "alt" => window.held.alt,
            "shift" => window.held.shift,
            "super" => window.held.logo,
            _ => false,
        };
        let (fill, edge) = if settings.has_tried { (t.on.alpha(0.18), t.on) } else if is_held { (t.accent.alpha(0.18), t.accent) } else { (t.cap, t.edge) };
        row().key(format!("key-{key}")).h(48.0).min_w(48.0).px(PAD * 2.0).radius(10.0).center().motion(motion::SNAP).fill(fill).border(1.0, edge).child(text(key_name(key)).font(HEADING).color(t.text))
    });
    col()
        .items_center()
        .gap(PAD * 2.0)
        .child(row().gap(PAD).children(caps))
        .child(button("record", "Use Other Keys", t).on_press(|s: &mut State, tx: &mut Tx| s.set("record", "hotkey", "", tx)))
}

/// Some apps that are open, with their letters.
fn open_apps(s: &State, window: &Window, is_on: bool, scale: f32, t: &Theme) -> El {
    let apps = window.settings.lines.iter().filter(|line| line.kind == "letter" && !line.value.is_empty()).take(6).map(|line| {
        let row_of = Row { kind: "window".to_owned(), icon: line.icon.clone(), title: line.title.clone(), left: line.file.clone(), ..Row::default() };
        row()
            .key(format!("app-{}", line.id))
            .h(40.0)
            .px(PAD)
            .gap(PAD)
            .radius(PAD)
            .center_y()
            .fill(t.hover)
            .child(picture(s, &row_of, scale, t))
            .child(text(line.title.clone()).font(ASIDE).color(t.text).truncate().max_w(130.0))
            .child(cap(text(line.value.clone()).font(KEYCAP).color(t.text), t))
    });
    row().w_full().gap(PAD).flex_wrap().justify_center().opacity(if is_on { 1.0 } else { 0.5 }).children(apps)
}

/// What to type, which a press on it does, and two keys.
fn examples(window: &Window, t: &Theme) -> El {
    let line = |what: El, does: &'static str| row().w_full().h(48.0).px(PAD * 2.0).gap(GAP).radius(12.0).center_y().child(row().w(150.0).child(what)).child(text(does).font(DETAIL).color(t.weak)).child(spacer());
    let typed = |what: &'static str, does: &'static str| {
        line(row().h(24.0).px(PAD).radius(6.0).center().fill(t.cap).child(text(what).font(SMALL).color(t.text)), does)
            .key(format!("try-{what}"))
            .role("button")
            .label(format!("Try {what}"))
            .focusable(true)
            .hover_fill(t.hover)
            .press_fill(t.pressed)
            .on_press(move |s: &mut State, tx: &mut Tx| s.leave_settings(what, tx))
            .child(icon(&ARROW, 16.0).color(t.weak))
    };
    let mut lines = Vec::new();
    if window.is_on("plugin:answers") {
        lines.push(typed("20% off 150", "Sums, units, money and dates"));
    }
    if window.is_on("plugin:clips") {
        lines.push(typed("clipboard history", "What you copied before"));
    }
    if window.is_on("plugin:timers") {
        lines.push(typed("timer 10 min", "Tells you when it ends"));
    }
    lines.push(line(keys("ctrl+k", t.text, t), "Everything else you can do with a result"));
    lines.push(line(keys("ctrl+,", t.text, t), "Opens the settings"));
    card(lines.into_iter(), t)
}
