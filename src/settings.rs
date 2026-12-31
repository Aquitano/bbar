//! The settings window: the pages, a search over all of them, and the first steps of a new user.
//!
//! What there is to set comes from `core/settings.blood`. Here is only how it looks and where the user is in it.

use std::time::Instant;

use rune::{Color, Cx, El, KeyEvent, Mods, ScrollFade, ScrollSpec, SharedWindowSpec, TextEdit, Titlebar, Tx, col, el, icon, row, spacer, text, text_input};

#[path = "first_steps.rs"]
mod first_steps;

use crate::core::{Row, Setting, Settings};
use crate::icons::{self, SEARCH};
use crate::state::{self, State};
use crate::theme::*;
use crate::view::{key_name, parts, picture, switch};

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
    /// The app letter pressed during the in-window practice.
    pub(crate) letter_test: Option<String>,
}

impl Window {
    pub fn new(settings: Settings, page: &str) -> Window {
        Window { settings, page: page.to_owned(), query: TextEdit::new(""), is_in_front: true, held: Mods::NONE, turned_on: None, letter_test: None }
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
        .on_key_capture(on_key)
        .on_mods(|s, held, _| {
            if let Some(window) = &mut s.settings {
                window.held = held;
            }
        })
        .on_focus(|s, is_focused, tx| {
            let Some(window) = &mut s.settings else { return };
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
        "enter" if window.settings.step > 0 && !(tx.focused().is_some() && tx.focus_visible()) => first_steps::go_on(s, tx),
        _ => return false,
    }
    true
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // As in every dialog of Windows.
    cx.press_on_return();
    let t = theme(cx.system_dark());
    let scale = cx.env().scale;
    let Some(window) = &s.settings else { return el().fill(t.background) };
    let content = if window.settings.step > 0 { first_steps::first_steps(s, window, scale, &t) } else { pages(s, window, scale, &t) };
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
    #[cfg(debug_assertions)]
    if !is_search && window.page == "development" {
        content = development_page(s, t);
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

#[cfg(debug_assertions)]
fn development_page(_: &State, t: &Theme) -> El {
    let action = |key: &'static str, title: &'static str, detail: &'static str, f: fn(&mut State, &mut Tx)| {
        row()
            .key(key)
            .w_full()
            .min_h(58.0)
            .px(PAD * 2.0)
            .gap(GAP)
            .center_y()
            .role("button")
            .label(title)
            .focusable(true)
            .radius(12.0)
            .hover_fill(t.hover)
            .press_fill(t.pressed)
            .focus_ring(2.0, 1.0, t.accent)
            .on_press(f)
            .child(col().grow(1.0).min_w(0.0).child(text(title).font(TITLE).color(t.text)).child(text(detail).font(KIND).color(t.weak)))
            .child(icon(&crate::icons::RETURN, 14.0).color(t.weak))
    };
    col()
        .w_full()
        .gap(PAD * 2.0)
        .child(row().h(34.0).center_y().child(text("Development").font(HEADING).color(t.text)))
        .child(text("Only this debug build has these controls. The installed bbar never shows them.").font(DETAIL).color(t.weak).wrap())
        .child(card([
            action("dev-restart", "Restart First Steps", "Show the onboarding from the beginning", State::restart_first_steps),
            action("dev-new", "Start over as a new user", "Clear this development user's data and start fresh", State::reset_development),
            action("dev-step", "Jump to a step", "Use the step buttons below while testing", State::restart_first_steps),
        ].into_iter(), t))
        .child(row().gap(PAD).children((1..=STEPS).map(|step| {
            control("dev-step", format!("Jump to step {step}"), t)
                .child(text(format!("Step {step}")).font(SMALL).color(t.text))
                .on_press(move |s: &mut State, tx: &mut Tx| s.jump_to_step(step, tx))
        })))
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
    let notice = text(window.settings.notice.clone()).font(SMALL).color(if window.settings.is_error { t.error } else { t.weak }).wrap().px(PAD).pb(PAD);
    list = list.child(spacer()).child(notice);
    #[cfg(debug_assertions)]
    {
        list = list.child(entry("development", "flag", "Development", window.page == "development").on_press(|s: &mut State, tx: &mut Tx| open_page(s, "development", tx)));
    }
    list
}

/// A card for each heading.
fn cards(s: &State, window: &Window, lines: &[&Setting], scale: f32, t: &Theme) -> Vec<El> {
    lines
        .chunk_by(|one, next| one.section == next.section)
        .map(|lines| {
            let heading = (!lines[0].section.is_empty()).then(|| text(lines[0].section.clone()).font(SMALL).color(t.weak).ml(PAD * 2.0).mt(PAD));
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
    let detail = (!line.detail.is_empty() && !is_letter).then(|| found(&line.detail, window, t.weak, t).font(KIND.lh(17.0)).wrap());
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
        "choice" => body.child(choices(line, t)),
        "keys" => body.child(recorder(line, is_waiting, "Press the new keys", &keys_text(&line.value), t)),
        "letter" => {
            let own = (line.choices == "pinned").then(|| {
                let title = line.title.clone();
                button("own", "Reset", t).on_press(move |s: &mut State, tx: &mut Tx| s.set("own-letter", &title, "", tx))
            });
            let shown = if line.value.is_empty() { "None" } else { &line.value };
            // The lines of the apps stay equally high, so this stands beside the letter.
            let shared = (!line.detail.is_empty()).then(|| text(line.detail.clone()).font(KIND.lh(17.0)).color(t.weak).truncate());
            body.children(own).children(shared).child(recorder(line, is_waiting, "Press a letter", shown, t))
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
fn recorder(line: &Setting, is_waiting: bool, asks: &'static str, shown: &str, t: &Theme) -> El {
    let id = line.id.clone();
    let body = control("record", format!("Change {}", line.title), t).on_press(move |s: &mut State, tx: &mut Tx| s.set("record", &id, "", tx));
    if is_waiting {
        return body.fill(t.accent.alpha(0.16)).border(1.0, t.accent).child(text(asks).font(SMALL).color(t.text));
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
                .on_press(move |s: &mut State, tx: &mut Tx| s.set("change", &id, &value, tx))
                .child(text(name.to_owned()).font(SMALL).color(if is_chosen { t.text } else { t.weak })),
        );
    }
    all
}
