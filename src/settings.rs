//! The settings window: the pages, a search over all of them, and the first steps of a new user.
//!
//! What there is to set comes from `core/settings.blood`. Here is only how it looks and where the user is in it.

mod film;
pub(crate) mod first;

use std::collections::HashMap;
use std::time::Instant;

use rune::tok::motion;
use rune::{Align, Color, Cx, El, GrowthSpec, Key, KeyEvent, Mods, PhysicalKey, PhysicalKeyCode, PointerButton, ScrollFade, ScrollSpec, SharedWindowSpec, TextEdit, TextStyle, Titlebar, Transition, Tx, WindowEvent, col, el, icon, row, spacer, text, text_input};

use crate::letters;
use crate::core::{Row, Setting, Settings};
use crate::icons::{self, ARROW, MARK, RETURN, SEARCH};
use crate::state::{self, State};
use crate::theme::*;
use crate::view::{cap, key_name, keys, picture, switch};

pub const WINDOW: &str = "settings";
const SIZE: (f32, f32) = (980.0, 700.0);
const SEARCH_FIELD: &str = "settings-search";
/// Above the pages, where the window can be moved and has its buttons.
const BAND: f32 = 44.0;
const SIDEBAR: f32 = 250.0;
const PAGE: f32 = 860.0;
const LABEL: TextStyle = TextStyle::new(14.5, 500.0).lh(20.0);
const NOTE: TextStyle = TextStyle::new(12.5, 400.0).lh(18.0);
/// How wide the first steps get.
const CONTENT: f32 = 560.0;
const STEPS: usize = 4;

/// The feature pages follow these in the order sent by the core.
const TOP: &[(&str, &str, &str)] = &[
    ("general", "gear", "General"),
    ("search", "search", "Search"),
    ("shortcuts", "keyboard", "Shortcuts"),
    ("about", "mark", "About"),
];

struct Editor {
    id: String,
    kind: String,
    keyword: TextEdit,
    value: TextEdit,
}

pub struct Window {
    pub(crate) first: Option<Box<first::First>>,
    pub settings: Settings,
    page: String,
    query: TextEdit,
    back: Vec<String>,
    forward: Vec<String>,
    drafts: HashMap<String, Editor>,
    results: Vec<Match>,
    confirm: Option<String>,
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
    col().grow(1.0).min_w(0.0).h_full().items_center().padding(20.0)
        .child(col().w_full().max_w(PAGE).grow(1.0).min_h(0.0).gap(PAD * 2.0).child(header).child(search).child(list))
}

impl Window {
    pub fn new(settings: Settings, page: &str) -> Window {
        Window {
            #[cfg(windows)]
            altgr: crate::typist::uses_altgr(),
            back: Vec::new(), forward: Vec::new(), drafts: HashMap::new(), confirm: None,
            results: matches(&settings, ""),
            first: (settings.step != 0).then(|| Box::new(first::First::new())),
            settings, page: page.to_owned(), query: TextEdit::new(""), is_in_front: true, held: Mods::NONE, turned_on: None, recording: Recording::default(), apps: TextEdit::new(""), selected: 0,
        }
    }

    pub fn refresh(&mut self, settings: Settings) {
        if settings.step == 0 { self.first = None; }
        else if self.first.is_none() { self.first = Some(Box::new(first::First::new())); }
        self.settings = settings;
        self.results = matches(&self.settings, &self.query.text);
    }

    pub fn visit(&mut self, page: &str) {
        if self.page != page {
            self.back.push(std::mem::replace(&mut self.page, page.into()));
            self.forward.clear();
        }
        self.query = TextEdit::new("");
        self.selected = 0;
        self.confirm = None;
        self.reset_recording();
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
        .min_size((760.0, 520.0))
        .centered()
        .titlebar(Titlebar::new(BAND))
        .poll(|s, t, tx| s.poll(tx) | first::poll(s, t, tx))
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
    if window.settings.step == 0 && window.settings.records.is_empty() && event.mods.alt && !tx.text_focused() && matches!(event.key, Key::Left | Key::Right) {
        history(s, event.key == Key::Right, tx);
        return true;
    }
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
        "escape" if !window.query.text.is_empty() => {
            let page = window.page.clone();
            open_page(s, &page, tx);
        }
        "escape" if window.confirm.is_some() || window.drafts.contains_key(&window.page) => cancel(s, tx),
        "enter" | "ctrl+enter" if matches!(tx.focused(), Some("edit-keyword" | "edit-value")) => {
            if pressed == "enter" && tx.focused() == Some("edit-value") && window.page == "snippets" { return false; }
            save_edit(s, tx);
        }
        "up" | "down" if !window.query.text.trim().is_empty() && tx.focused() == Some(SEARCH_FIELD) => {
            let last = window.results.len().saturating_sub(1);
            window.selected = if pressed == "up" { window.selected.saturating_sub(1) } else { (window.selected + 1).min(last) };
            tx.scroll_into_view(format!("match-{}", window.selected));
        }
        "enter" if !window.query.text.trim().is_empty() && tx.focused() == Some(SEARCH_FIELD) => {
            let at = window.selected;
            select_match(s, at, tx);
        }
        "escape" => tx.close_window(),
        "ctrl+f" if window.settings.step == 0 => tx.focus(SEARCH_FIELD, false),
        "up" | "down" if window.settings.step == 0 && window.query.text.trim().is_empty() && (!tx.text_focused() || tx.focused() == Some(SEARCH_FIELD)) => {
            let at = window.results.iter().position(|r| r.page == window.page).unwrap_or(0);
            let next = if pressed == "up" { at.saturating_sub(1) } else { (at + 1).min(window.results.len() - 1) };
            let page = window.results[next].page.clone();
            open_page(s, &page, tx);
            tx.focus(format!("go-{page}"), true);
        }
        "enter" if window.first.as_ref().is_some_and(|f| f.falling()) => first::press(s, tx),
        "enter" if window.settings.step == 1 => return false,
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
    if let WindowEvent::PointerButton { button: button @ (PointerButton::Back | PointerButton::Forward), pressed: true, .. } = event
        && window.settings.step == 0 {
        history(s, *button == PointerButton::Forward, tx);
        return true;
    }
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
    let dark = s.model.scheme().is_dark(cx.system_dark());
    let t = theme(dark);
    cx.caption_color(t.text);
    cx.focus_ring(1.5, 1.0, t.accent);
    let scale = cx.env().scale;
    let Some(window) = &s.settings else { return el().fill(t.background) };
    if window.first.is_some() {
        cx.caption_color(Color::srgb(0xf6f1ef));
        cx.focus_ring(1.5, 1.0, Color::srgb(0xe5534b));
        return first::view(s, window, cx);
    }
    let page = if window.settings.records == "add-app" { picker(window, scale, &t, dark) } else { pages(s, window, scale, &t) };
    let content = layout(window, page, &t);
    el().w_full().h_full().fill(t.background).child(content)
}

type Scene = (&'static str, fn(&mut State));

/// What a debug build can draw without a window: `bbar --scene letters --window settings --snap page.png`.
pub const SCENES: &[Scene] = &[
    ("general", |s| scene(s, "general", 0)),
    ("search", |s| scene(s, "search", 0)),
    ("shortcuts", |s| scene(s, "shortcuts", 0)),
    ("about", |s| scene(s, "about", 0)),
    ("letters", |s| scene(s, "letters", 0)),
    ("clips", |s| scene(s, "clips", 0)),
    ("files", |s| scene(s, "files", 0)),
    ("answers", |s| scene(s, "answers", 0)),
    ("snippets", |s| scene(s, "snippets", 0)),
    ("timers", |s| scene(s, "timers", 0)),
    ("emoji", |s| scene(s, "emoji", 0)),
    ("web", |s| scene(s, "web", 0)),
    ("bookmarks", |s| scene(s, "bookmarks", 0)),
    ("windows", |s| scene(s, "windows", 0)),
    ("processes", |s| scene(s, "processes", 0)),
    ("scripts", |s| scene(s, "scripts", 0)),
    #[cfg(target_os = "macos")]
    ("workspaces", |s| scene(s, "workspaces", 0)),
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

fn history(s: &mut State, forward: bool, tx: &mut Tx) {
    let Some(w) = &mut s.settings else { return };
    let (from, to) = if forward { (&mut w.forward, &mut w.back) } else { (&mut w.back, &mut w.forward) };
    let Some(page) = from.pop() else { return };
    to.push(std::mem::replace(&mut w.page, page.clone()));
    open_page(s, &page, tx);
}

fn open_page(s: &mut State, page: &str, tx: &mut Tx) {
    let Some(w) = &mut s.settings else { return };
    w.visit(page);
    s.on("settings-page", page, tx);
    s.stop_recording(tx);
    tx.instant();
    tx.scroll_into_view(format!("go-{page}"));
}

fn layout(w: &Window, page: El, t: &Theme) -> El {
    let arrow = |forward: bool, enabled: bool| {
        let (key, name, glyph) = if forward { ("forward", "Forward", &icons::FORWARD) } else { ("back", "Back", &icons::BACK) };
        let arrow = control(key, name.into(), t).child(icon(glyph, 16.0).color(t.weak));
        if enabled { arrow.on_press(move |s: &mut State, tx: &mut Tx| history(s, forward, tx)) } else { arrow.opacity(0.35).inert() }
    };
    let divider = || el().w(1.0).h_full().fill(t.line);
    let title = row().w_full().h(BAND).fill(t.footer).center_y()
        .child(row().w(SIDEBAR).h_full().window_drag().center_y().px(if cfg!(target_os = "macos") { 86.0 } else { 18.0 })
            .child(text("Settings").font(LABEL).color(t.weak)))
        .child(divider())
        .child(row().h_full().center_y().px(10.0).child(arrow(false, !w.back.is_empty())).child(arrow(true, !w.forward.is_empty())))
        .child(el().grow(1.0).h_full().window_drag());
    col().w_full().h_full().child(title).child(el().w_full().h(1.0).fill(t.line))
        .child(row().grow(1.0).min_h(0.0).w_full().child(sidebar(w, t)).child(divider()).child(page))
}

fn pages(s: &State, w: &Window, scale: f32, t: &Theme) -> El {
    let lines: Vec<_> = w.settings.lines.iter().filter(|l| l.page == w.page).collect();
    let mut content = col().w_full().max_w(PAGE).gap(20.0);
    let off = lines.first().is_some_and(|l| l.id.starts_with("plugin:") && l.value == "Off");
    for (index, card) in cards(s, w, &lines, scale, t).into_iter().enumerate() {
        content = content.child(if off && index > 0 { card.opacity(0.44).inert() } else { card });
    }
    col().key(format!("page-{}", w.page)).grow(1.0).min_w(0.0).h_full().scroll(ScrollSpec::default())
        .scroll_fade(ScrollFade::strength(18.0).full_at(18.0)).items_center().padding(20.0).child(content)
}

fn tile(name: &str, size: f32) -> El {
    let name = if name == "switch" { "apps" } else { name };
    let (glyph, color) = icons::glyph(name).unwrap_or((&MARK, Color::srgb(0x343434)));
    el().size(size, size).center().radius(size * 0.23).fill(color).child(icon(glyph, size * 0.72).color(Color::WHITE))
}

#[derive(Clone)]
struct Match {
    page: String,
    glyph: String,
    title: String,
    target: Option<String>,
}

fn matches(settings: &Settings, query: &str) -> Vec<Match> {
    let query = query.trim().to_lowercase();
    let fits = |text: &str| {
        let text = text.to_lowercase();
        query.split_whitespace().all(|word| text.contains(word))
    };
    let mut results: Vec<Match> = Vec::new();
    let features = settings.lines.iter().filter(|l| l.kind == "switch" && l.id.starts_with("plugin:"))
        .map(|l| (l.page.as_str(), l.icon.as_str(), l.title.as_str()));
    for (page, glyph, name) in TOP.iter().copied().chain(features) {
        if query.is_empty() || fits(name) {
            results.push(Match { page: page.into(), glyph: glyph.into(), title: name.into(), target: None });
            continue;
        }
        for l in settings.lines.iter().filter(|l| l.page == page && l.kind != "app") {
            if l.kind == "example" && results.iter().any(|r| r.page == page && r.title.eq_ignore_ascii_case(&l.title)) { continue; }
            if fits(&format!("{name} {} {} {} {} {}", l.section, l.title, l.detail, l.value, l.choices)) {
                results.push(Match { page: page.into(), glyph: glyph.into(), title: if l.kind == "clear" { "Clear History".into() } else { l.title.clone() }, target: Some(format!("set-{}-{}", l.kind, l.id)) });
            }
        }
    }
    results
}

fn select_match(s: &mut State, at: usize, tx: &mut Tx) {
    let Some(w) = &s.settings else { return };
    if let Some(result) = w.results.get(at).cloned() {
        open_page(s, &result.page, tx);
        tx.focus(format!("go-{}", result.page), true);
        if let Some(target) = &result.target { tx.scroll_center(target.clone()); }
    }
}

fn sidebar(w: &Window, t: &Theme) -> El {
    let searching = !w.query.text.trim().is_empty();
    let field = row().w_full().h(36.0).px(10.0).gap(8.0).radius(7.0).center_y().fill(t.cap)
        .child(icon(&SEARCH, 16.0).color(t.weak))
        .child(text_input(&w.query, DETAIL).key(SEARCH_FIELD).label("Search settings").single_line()
            .on_focus_change(|s: &mut State, focused, tx| {
                if focused && s.settings.as_ref().is_some_and(|w| !w.settings.records.is_empty()) { s.stop_recording(tx); }
            })
            .grow(1.0).color(t.text).caret_color(t.accent).placeholder("Search settings…", t.weak)
            .on_edit(|s: &mut State| s.settings.as_mut().map_or(&mut s.action_query, |w| &mut w.query))
            .on_input_change(move |s: &mut State, tx| {
                let Some(w) = &mut s.settings else { return };
                w.selected = 0;
                let active = !w.query.text.trim().is_empty();
                if active != searching {
                    let page = if active { String::new() } else { w.page.clone() };
                    s.on("settings-page", &page, tx);
                } else {
                    w.results = matches(&w.settings, &w.query.text);
                }
            }));
    let mut list = col().key(if searching { "results" } else { "pages" }).w_full().min_h(0.0).grow(1.0)
        .scroll(ScrollSpec::default()).scroll_fade(ScrollFade::strength(18.0).full_at(18.0)).pb(12.0);
    if !searching {
        list = list.on_layout_tx(|s: &mut State, _, tx| {
            if let Some(w) = &s.settings { tx.scroll_into_view(format!("go-{}", w.page)); }
        });
    }
    if w.results.is_empty() { list = list.child(text("No matching settings").font(BODY).color(t.weak).ml(8.0)); }
    for (i, result) in w.results.iter().enumerate() {
        let page = result.page.clone();
        let here = if searching { i == w.selected } else { page == w.page };
        let off = w.line(&format!("plugin:{page}")).is_some_and(|l| l.value == "Off");
        let entry = row().key(if searching { format!("match-{i}") } else { format!("go-{page}") })
            .w_full().h(38.0).px(8.0).gap(10.0).radius(7.0).center_y()
            .role("tab").label(result.title.clone()).a11y_selected(here).focusable(true)
            .fill(if here { t.cap } else { Color::TRANSPARENT }).hover_fill(if here { t.cap } else { t.hover }).press_fill(t.pressed)
            .child(tile(&result.glyph, 24.0).opacity(if off { 0.5 } else { 1.0 }))
            .child(text(result.title.clone()).grow(1.0).min_w(0.0).font(LABEL).color(if off { t.weak } else { t.text }).truncate())
            .on_press(move |s: &mut State, tx: &mut Tx| if searching { select_match(s, i, tx) } else { open_page(s, &page, tx) });
        list = list.child(if !searching && i == TOP.len() { entry.mt(18.0) } else { entry });
    }
    let mut side = col().w(SIDEBAR).min_w(SIDEBAR).h_full().px(12.0).pt(16.0).gap(12.0).child(field).child(list);
    let shown = &w.settings.notice;
    if !shown.is_empty() && w.settings.records != "letters-key" {
        let mut notice = row().w_full().px(PAD).pb(PAD).gap(PAD).center_y()
            .child(text(shown.clone()).grow(1.0).min_w(0.0).font(SMALL).color(if w.settings.is_error { t.error } else { t.weak }).wrap());
        if let Some(title) = shown.strip_prefix("Removed ") && !title.ends_with("→ Add App") {
            let title = title.to_owned();
            notice = notice.child(button("undo-remove", "Undo", t).on_press(move |s: &mut State, tx: &mut Tx| s.set("undo-remove", &title, "", tx)));
        }
        side = side.child(notice);
    }
    side
}

/// A card for each heading.
fn cards(s: &State, window: &Window, lines: &[&Setting], scale: f32, t: &Theme) -> Vec<El> {
    lines
        .chunk_by(|one, next| one.section == next.section)
        .map(|lines| {
            let heading = if lines[0].section.is_empty() { None } else if lines[0].section == "Your Apps" && lines[0].page == "letters" {
                Some(row().w_full().h(30.0).center_y().px(2.0).child(text(lines[0].section.clone()).font(LABEL).color(t.text)).child(spacer()).child(button("add-app", "Add App…", t).on_press(|s: &mut State, tx: &mut Tx| {
                    if let Some(window) = &mut s.settings {
                        window.apps = TextEdit::new("");
                        window.selected = 0;
                    }
                    s.set("add-app", "", "", tx);
                    tx.focus("app-search", false);
                })))
            } else { Some(text(lines[0].section.clone()).font(LABEL).color(t.text).ml(2.0).mt(4.0)) };
            col().key(format!("card-{}-{}", lines[0].page, lines[0].section)).w_full().gap(PAD).children(heading).child(card(lines.iter().map(|line| setting(s, window, line, scale, t)), t))
        })
        .collect()
}

fn card(lines: impl Iterator<Item = El>, t: &Theme) -> El {
    let mut card = col().w_full().radius(10.0).fill(t.hover);
    for (index, line) in lines.enumerate() {
        card = card.children((index > 0).then(|| el().key(format!("line-{index}")).h(1.0).w_full().fill(t.line))).child(line);
    }
    card
}

/// The name and what it does on the left, and one control on the right.
fn setting(s: &State, window: &Window, line: &Setting, scale: f32, t: &Theme) -> El {
    if let Some(edit) = window.drafts.get(&window.page) && edit.id == line.id && edit.kind == line.kind {
        return editor(edit, t).key(format!("edit-{}-{}", line.kind, line.id));
    }
    let head = window.settings.step == 0 && (line.kind == "switch" && line.id.starts_with("plugin:") || line.kind == "version");
    let picture = if head {
        Some(tile(&line.icon, 44.0))
    } else if line.kind == "letter" || !line.file.is_empty() {
        Some(picture(s, &Row { kind: "window".into(), icon: line.icon.clone(), title: line.title.clone(), left: line.file.clone(), ..Row::default() }, scale, t))
    } else if (line.page == "shortcuts" && line.kind != "note") || line.kind == "command" || window.settings.step == 3 {
        Some(tile(&line.icon, 24.0))
    } else { None };
    let is_letter = line.kind == "letter";
    let (detail, color) = (if line.kind == "version" { concat!("Version ", env!("CARGO_PKG_VERSION")) } else { line.detail.as_str() }, t.weak);
    #[cfg(windows)]
    let (detail, color) = if window.altgr && line.page == "letters" && window.line("letters-key").is_some_and(|key| key.value == "ralt") {
        match line.id.as_str() {
            "plugin:letters" => ("Open an app or switch to it by pressing its letter", t.weak),
            "letters-key" => ("This keyboard uses Right Alt for typing. Choose another key.", t.error),
            _ => (detail, color),
        }
    } else { (detail, color) };
    // The full Hyper chord needs its own line at the minimum window width.
    if line.id == "letters-key" && line.value.contains('+') && window.settings.records != line.id {
        return col().w_full().key("set-choice-letters-key").px(16.0).py(12.0).gap(8.0)
            .child(row().w_full().center_y().gap(GAP).child(text(line.title.clone()).font(LABEL).color(t.text))
                .child(text(detail.to_owned()).font(NOTE).color(color)))
            .child(choices(line, t));
    }
    let detail = (!detail.is_empty() && !is_letter && line.kind != "example").then(|| {
        let detail = text(detail.to_owned()).font(NOTE).color(color);
        if matches!(line.kind.as_str(), "snippet" | "link" | "command") { detail.truncate() } else { detail.wrap() }
    });
    let title = text(line.title.clone()).font(if head { HEADING } else { LABEL }).color(t.text);
    let title = if line.kind == "command" { title.wrap().max_lines(2) } else { title.truncate() };
    let body = row()
        .key(format!("set-{}-{}", line.kind, line.id))
        .w_full()
        .min_h(if head { 80.0 } else if window.settings.step > 0 { 58.0 } else if detail.is_none() { 56.0 } else { 66.0 })
        .px(PAD * 2.0)
        .py(PAD)
        .gap(GAP)
        .center_y()
        .children(picture)
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(title).children(detail));
    let is_waiting = window.settings.records == line.id;
    let (id, value) = (line.id.clone(), line.value.clone());
    match line.kind.as_str() {
        "folder" => {
            let title = line.title.clone();
            body.child(button("folder", "Open Folder", t).on_press(move |s: &mut State, _: &mut Tx| s.open_resource(&id, &title)))
        }
        "example" | "resource" => {
            let typed = line.title.clone();
            let example = line.kind == "example";
            let page = line.page.clone();
            let action = body.role("button").label(typed.clone()).focusable(true).radius(10.0).hover_fill(t.hover)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if example {
                        if s.settings.as_ref().is_some_and(|w| !w.query.text.trim().is_empty()) {
                            s.on("settings-page", &page, tx);
                        }
                        s.leave_settings(&typed, tx);
                    } else {
                        s.open_resource(&id, &typed);
                    }
                });
            match line.kind.as_str() {
                "example" => action.child(text(line.detail.clone()).font(NOTE).color(t.weak).truncate()).child(icon(&ARROW, 16.0).color(t.weak)),
                _ => action.child(icon(&ARROW, 16.0).color(t.weak)),
            }
        }
        "note" if !value.is_empty() => body.child(text(value).font(NOTE).color(t.weak)),
        "command" => {
            let shown = if value.is_empty() { "Record Hotkey".into() } else { keys_text(&value) };
            body.child(recorder(line, is_waiting, "Press keys", &shown, t))
                .children((!value.is_empty() && !is_waiting).then(|| control("remove", format!("Remove hotkey for {}", line.title), t)
                    .on_press(move |s: &mut State, tx: &mut Tx| s.set("remove", &value, "keys", tx))
                    .child(text("×").font(TITLE).color(t.weak))))
                .child(edit_button(line, t))
        }
        "link" | "snippet" | "clear" => removal(body, window, line, t),
        // The whole line is the switch, because it is easier to hit.
        "switch" => body
            .role("switch")
            .label(line.title.clone())
            .checked(line.value == "On")
            .focusable(true)
            .radius(12.0)
            .hover_fill(t.hover)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if let Some(w) = &mut s.settings { w.confirm = None; }
                s.set("change", &id, "", tx);
            })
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
        "name" | "fixed-keys" => {
            let change = if line.kind == "fixed-keys" {
                text(keys_text(&line.value)).font(SMALL).color(t.weak)
            } else if line.choices == "keys" {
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

fn cancel(s: &mut State, tx: &mut Tx) {
    if let Some(w) = &mut s.settings && w.confirm.take().is_none() { w.drafts.remove(&w.page); }
    s.stop_recording(tx);
}

fn save_edit(s: &mut State, tx: &mut Tx) {
    let Some(w) = &mut s.settings else { return };
    let Some(edit) = w.drafts.remove(&w.page) else { return };
    let keyword = edit.keyword.text.trim().replace(['\t', '\n', '\r'], " ");
    if edit.kind == "command" {
        s.set("command-alias", &edit.id, &keyword, tx);
    } else {
        let value = if edit.kind == "snippet" {
            edit.value.text.replace('\\', "\\\\").replace('\r', "\\r").replace('\n', "\\n").replace('\t', "\\t")
        } else {
            edit.value.text.trim().replace(['\t', '\n', '\r'], " ")
        };
        s.set(&format!("edit-{}", edit.kind), &edit.id, &format!("{keyword}\n{value}"), tx);
    }
    if let Some(w) = &mut s.settings && w.settings.is_error { w.drafts.insert(w.page.clone(), edit); }
}

fn editor(edit: &Editor, t: &Theme) -> El {
    let alias = edit.kind == "command";
    let snippet = edit.kind == "snippet";
    let field = |key, label: &'static str, value: &TextEdit, multiline| {
        let input = text_input(value, DETAIL).key(key).label(label).w_full().color(t.text).caret_color(t.accent)
            .placeholder(label, t.weak).on_edit(move |s: &mut State| {
                let Some(edit) = s.settings.as_mut().and_then(|w| w.drafts.get_mut(&w.page)) else { return &mut s.action_query };
                if key == "edit-keyword" { &mut edit.keyword } else { &mut edit.value }
            });
        col().key(format!("field-{key}")).w_full().padding(8.0).radius(7.0).fill(t.cap).child(if multiline { input.h(84.0) } else { input.single_line() })
    };
    col().w_full().gap(10.0).padding(16.0)
        .child(field("edit-keyword", if alias { "Short name" } else { "Keyword" }, &edit.keyword, false))
        .children((!alias).then(|| field("edit-value", if snippet { "Text to paste" } else { "Web address" }, &edit.value, snippet)))
        .child(row().w_full().center_y().gap(8.0).child(spacer())
            .child(button("cancel", "Cancel", t).on_press(|s: &mut State, tx: &mut Tx| {
                if let Some(w) = &mut s.settings { w.drafts.remove(&w.page); }
                s.stop_recording(tx);
            }))
            .child(button("save", "Save", t).on_press(save_edit)))
}

fn edit_button(line: &Setting, t: &Theme) -> El {
    let (id, kind, value) = (line.id.clone(), line.kind.clone(), line.value.clone());
    let alias = kind == "command";
    let keyword = if alias { line.choices.clone() } else { id.clone() };
    let title = if !alias { "Edit" } else if keyword.is_empty() { "Add Alias" } else { &keyword };
    frame(control("edit", title.into(), t), t).child(text(title.to_owned()).font(SMALL).color(t.text).max_w(112.0).truncate())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if let Some(w) = &s.settings && let Some(edit) = w.drafts.get(&w.page) {
                tx.scroll_into_view(format!("edit-{}-{}", edit.kind, edit.id));
                tx.focus("edit-keyword", true);
                s.on("failed", "Save or cancel this edit first", tx);
                return;
            }
            s.stop_recording(tx);
            let value = if kind == "snippet" {
                let Some(body) = s.snippet_text(&id) else { s.on("failed", "This snippet no longer exists", tx); return };
                body
            } else { value.clone() };
            let Some(w) = &mut s.settings else { return };
            w.confirm = None;
            w.drafts.insert(w.page.clone(), Editor { id: id.clone(), kind: kind.clone(), keyword: TextEdit::new(&keyword), value: TextEdit::new(&value) });
            tx.focus("edit-keyword", true);
            tx.scroll_into_view(format!("edit-{kind}-{id}"));
        })
}

fn removal(body: El, w: &Window, line: &Setting, t: &Theme) -> El {
    let history = line.kind == "clear";
    let (id, kind) = (line.id.clone(), line.kind.clone());
    if w.confirm.as_ref() == Some(&id) {
        // A second click at the same spot must never confirm a removal.
        body.child(button("confirm", if history { "Clear All Copies and Pins" } else { "Confirm Removal" }, t)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let Some(w) = &mut s.settings else { return };
                if w.confirm.take().as_ref() == Some(&id) {
                    if history { s.set("clear-history", "", "confirmed", tx); }
                    else { s.set(&format!("remove-{kind}"), &id, "", tx); }
                }
            }))
            .child(button("cancel", "Cancel", t).min_w(if history { 112.0 } else { 72.0 }).on_press(cancel))
    } else {
        body.children((!history).then(|| edit_button(line, t)))
            .child(button("remove", if history { "Clear History…" } else { "Remove" }, t)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.stop_recording(tx);
                    if let Some(w) = &mut s.settings { w.confirm = Some(id.clone()); }
                }))
    }
}

/// `Ctrl+Alt+V`, or `⌘⌥V` on a Mac.
fn keys_text(chord: &str) -> String {
    chord.split('+').filter(|key| !key.is_empty()).map(key_name).collect::<Vec<_>>().join(if cfg!(target_os = "macos") { "" } else { "+" })
}

/// What stands in a frame can be changed by a press on it.
fn frame(control: El, t: &Theme) -> El {
    control.min_w(30.0).fill(t.cap)
}

fn control(key: &'static str, label: String, t: &Theme) -> El {
    row().key(key).role("button").label(label).focusable(true).h(30.0).px(PAD).gap(PAD).radius(7.0).center().hover_fill(t.cap).press_fill(t.pressed)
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
                .fill(if is_chosen { t.accent.alpha(0.13) } else { Color::TRANSPARENT })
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

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn window(folder: &std::path::Path) -> Runtime<State> {
        std::fs::write(folder.join("snippets.txt"), "sig\tFirst\\nLast\n").unwrap();
        let mut state = State::new(folder);
        state.show_settings("general", 0);
        let mut rt = Runtime::new(state, view, SIZE, Env::default());
        rt.hooks.on_key_capture = Some(on_key);
        rt.frame(0.0);
        rt
    }

    fn click(rt: &mut Runtime<State>, key: &str) {
        let [x, y, w, h] = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}")).rect;
        assert!(y + h <= SIZE.1, "{key} is below the window");
        rt.pointer_down(x + w * 0.5, y + h * 0.5);
        rt.pointer_up(x + w * 0.5, y + h * 0.5);
        rt.frame(0.1);
    }

    fn draft(rt: &mut Runtime<State>) {
        click(rt, "go-snippets");
        rt.update(|_, tx| tx.focus_in("set-snippet-sig", "edit", true));
        rt.frame(0.1);
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::NONE });
        rt.frame(0.1);
        rt.key(KeyEvent { key: Key::Text("x".into()), mods: Mods::NONE });
        rt.frame(0.1);
        assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("edit-keyword")));
    }

    #[test]
    fn the_first_shortcut_starts_the_fall_and_the_second_skips_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = window(dir.path());
        rt.update(|s, tx| s.set("step", "", "1", tx));
        rt.frame(0.1);
        rt.frame(0.1);
        assert_eq!(rt.state.settings.as_ref().unwrap().settings.step, 1);
        rt.update(State::on_hotkey);
        let w = rt.state.settings.as_ref().unwrap();
        assert!(w.first.as_ref().unwrap().falling(), "step {}", w.settings.step);
        assert!(!state::is_shown());
        rt.update(State::on_hotkey);
        let w = rt.state.settings.as_ref().unwrap();
        assert_eq!(w.settings.step, 2);
        assert!(!w.first.as_ref().unwrap().falling());
    }

    #[test]
    fn search_opens_the_hit_without_saving_a_draft() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = window(dir.path());
        draft(&mut rt);
        click(&mut rt, SEARCH_FIELD);
        rt.key(KeyEvent { key: Key::Text("theme".into()), mods: Mods::NONE });
        rt.frame(0.1);
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::NONE });
        rt.frame(0.1);
        rt.state.finish_saving();
        assert_eq!(std::fs::read_to_string(dir.path().join("snippets.txt")).unwrap(), "sig\tFirst\\nLast\n");
        assert_eq!(rt.state.settings.as_ref().unwrap().page, "general");
    }

    #[test]
    fn word_navigation_in_a_field_does_not_go_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = window(dir.path());
        draft(&mut rt);
        assert_eq!(rt.state.settings.as_ref().unwrap().back, ["general"]);
        rt.key(KeyEvent { key: Key::Left, mods: Mods { alt: true, ..Mods::NONE } });
        rt.frame(0.1);
        assert_eq!(rt.state.settings.as_ref().unwrap().page, "snippets");
    }

    #[test]
    fn returning_to_an_edit_keeps_the_draft_and_the_whole_snippet() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = window(dir.path());
        draft(&mut rt);
        click(&mut rt, "go-timers");
        click(&mut rt, "back");
        click(&mut rt, "save");
        rt.state.finish_saving();
        assert_eq!(std::fs::read_to_string(dir.path().join("snippets.txt")).unwrap(), "sigx\tFirst\\nLast\n");
    }

    #[test]
    fn every_plugin_switch_gets_a_page_in_core_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = window(dir.path());
        rt.update(|s, _| {
            let w = s.settings.as_mut().unwrap();
            let mut settings = std::mem::take(&mut w.settings);
            settings.lines.push(Setting { page: "music".into(), id: "plugin:music".into(), kind: "switch".into(), title: "Music".into(), ..Setting::default() });
            w.refresh(settings);
        });
        rt.frame(0.1);
        let pages: Vec<_> = rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with("go-")).skip(4).collect();
        let switches: Vec<_> = rt.state.settings.as_ref().unwrap().settings.lines.iter()
            .filter(|l| l.id.starts_with("plugin:")).map(|l| format!("go-{}", l.page)).collect();
        assert_eq!(pages, switches);
    }
}
