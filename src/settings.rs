//! The settings window: the pages, a search over all of them, and the first steps of a new user.
//!
//! What there is to set comes from `core/settings.blood`. Here is only how it looks and where the user is in it.

use rune::{Align, Color, Cx, El, KeyEvent, ScrollSpec, SharedWindowSpec, TextEdit, Titlebar, Tx, col, el, icon, row, spacer, text, text_input};

use crate::core::{Row, Setting, Settings};
use crate::icons::{self, MARK, SEARCH};
use crate::state::{self, State};
use crate::theme::*;
use crate::view::{cap, key_name, keys, picture, switch};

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
}

impl Window {
    pub fn new(settings: Settings, page: &str) -> Window {
        Window { settings, page: page.to_owned(), query: TextEdit::new(""), is_in_front: true }
    }
}

pub fn spec() -> SharedWindowSpec<State> {
    SharedWindowSpec::new(WINDOW, "bbar Settings", SIZE, view)
        .min_size((720.0, 480.0))
        .centered()
        .titlebar(Titlebar::new(BAND))
        .poll(|s, _, tx| s.poll(tx))
        .on_key_capture(on_key)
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
        // Without a button that has the focus.
        "enter" if window.settings.step > 0 && tx.focused().is_none() => go_on(s, tx),
        _ => return false,
    }
    true
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = theme(cx.system_dark());
    let scale = cx.env().scale;
    let Some(window) = &s.settings else { return el().fill(t.background) };
    let content = if window.settings.step > 0 { first_steps(s, window, scale, &t) } else { pages(s, window, scale, &t) };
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

// The pages

fn pages(s: &State, window: &Window, scale: f32, t: &Theme) -> El {
    let typed = window.query.text.trim().to_lowercase();
    let is_search = !typed.is_empty();
    let mut content = col().w_full().max_w(CONTENT).gap(PAD * 3.0);
    for (id, _, name) in PAGES.into_iter().filter(|(id, ..)| is_search || *id == window.page) {
        let lines: Vec<&Setting> = window.settings.lines.iter().filter(|line| line.page == id && (!is_search || is_found(line, &typed))).collect();
        if !lines.is_empty() {
            content = content.child(text(name).key(format!("name-{id}")).font(HEADING).color(t.text)).children(cards(s, window, &lines, scale, t));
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
                col().key(format!("page-{page}")).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).items_center().px(PAD * 4.0).pb(PAD * 4.0).child(content),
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
        .gap(PAD)
        .mb(PAD)
        .radius(PAD)
        .center_y()
        .fill(t.cap)
        .child(icon(&SEARCH, 16.0).color(t.weak))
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
        list = list.child(entry(id, glyph, name, !is_search && id == window.page).on_press(move |s: &mut State, tx: &mut Tx| {
            s.stop_recording(tx);
            if let Some(window) = &mut s.settings {
                window.page = id.to_owned();
                window.query = TextEdit::new("");
            }
        }));
    }
    let notice = text(window.settings.notice.clone()).font(SMALL).color(if window.settings.is_error { t.error } else { t.weak }).wrap().px(PAD).pb(PAD);
    list.child(spacer()).child(notice).child(entry("steps", "open", "First Steps", false).on_press(|s: &mut State, tx: &mut Tx| s.set("step", "", "1", tx)))
}

/// A card for each heading.
fn cards(s: &State, window: &Window, lines: &[&Setting], scale: f32, t: &Theme) -> Vec<El> {
    lines
        .chunk_by(|one, next| one.section == next.section)
        .map(|lines| {
            let heading = (!lines[0].section.is_empty()).then(|| text(lines[0].section.clone()).font(SMALL).color(t.weak).ml(PAD * 2.0));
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
    let has_picture = matches!(line.page.as_str(), "features" | "shortcuts") || line.kind == "letter";
    let picture = (has_picture && line.kind != "note").then(|| {
        let kind = if line.file.is_empty() { "" } else { "window" };
        picture(s, &Row { kind: kind.to_owned(), icon: line.icon.clone(), title: line.title.clone(), left: line.file.clone(), ..Row::default() }, scale, t)
    });
    let detail = (!line.detail.is_empty()).then(|| text(line.detail.clone()).font(KIND.lh(17.0)).color(t.weak).wrap());
    let body = row()
        .key(format!("set-{}-{}", line.kind, line.id))
        .w_full()
        .min_h(if line.detail.is_empty() { 44.0 } else { 58.0 })
        .px(PAD * 2.0)
        .py(PAD)
        .gap(GAP)
        .center_y()
        .children(picture)
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(text(line.title.clone()).font(TITLE).color(t.text).truncate()).children(detail));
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
        "keys" => body.child(recorder(line, is_waiting, "Press the new keys", keys(&line.value, t.text, t), t)),
        "letter" => {
            let own = (line.choices == "pinned").then(|| {
                let title = line.title.clone();
                button("own", "Use First Letter", t).on_press(move |s: &mut State, tx: &mut Tx| s.set("own-letter", &title, "", tx))
            });
            let shown = if line.value.is_empty() { text("None").font(SMALL).color(t.weak) } else { cap(text(line.value.clone()).font(KEYCAP).color(t.text), t) };
            body.children(own).child(recorder(line, is_waiting, "Press a letter", shown, t))
        }
        "name" => {
            let is_keys = line.choices == "keys";
            let change = if is_keys {
                recorder(line, is_waiting, "Press the new keys", keys(&line.value, t.text, t), t)
            } else {
                let id = line.id.clone();
                control("alias", format!("Change {}", line.value), t).on_press(move |s: &mut State, tx: &mut Tx| s.set("alias", &id, "", tx)).child(cap(text(line.value.clone()).font(KEYCAP).color(t.text), t))
            };
            let kind = line.choices.clone();
            body.child(change).child(button("remove", "Remove", t).on_press(move |s: &mut State, tx: &mut Tx| s.set("remove", &id, &kind, tx)))
        }
        "hidden" => body.child(button("show", "Show Again", t).on_press(move |s: &mut State, tx: &mut Tx| s.set("show", &id, &value, tx))),
        _ => body,
    }
}

fn control(key: &'static str, label: String, t: &Theme) -> El {
    row().key(key).role("button").label(label).focusable(true).h(28.0).px(PAD).gap(PAD).radius(6.0).center().hover_fill(t.cap).press_fill(t.pressed)
}

fn button(key: &'static str, label: &'static str, t: &Theme) -> El {
    control(key, label.to_owned(), t).fill(t.cap).child(text(label).font(SMALL).color(t.text))
}

/// Shows keys, and takes new ones after a press on them.
fn recorder(line: &Setting, is_waiting: bool, asks: &'static str, shown: El, t: &Theme) -> El {
    let id = line.id.clone();
    let body = control("record", format!("Change {}", line.title), t).on_press(move |s: &mut State, tx: &mut Tx| s.set("record", &id, "", tx));
    if is_waiting {
        return body.fill(t.accent.alpha(0.16)).border(1.0, t.accent).child(text(asks).font(SMALL).color(t.text));
    }
    // The keys end where the switches do, unless a button comes after them.
    body.child(shown).mr(if line.kind == "name" { 0.0 } else { -PAD })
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

// The first steps

fn go_on(s: &mut State, tx: &mut Tx) {
    let step = s.settings.as_ref().map_or(0, |window| window.settings.step);
    if step < STEPS {
        return s.set("step", "", &(step + 1).to_string(), tx);
    }
    s.set("step", "", "0", tx);
    tx.close_window();
    s.show(tx);
}

fn first_steps(s: &State, window: &Window, scale: f32, t: &Theme) -> El {
    let step = window.settings.step;
    let of = |ids: &[&str]| -> Vec<&Setting> { ids.iter().filter_map(|id| window.settings.lines.iter().find(|line| line.id == *id)).collect() };
    let some = |ids: &[&str]| card(of(ids).into_iter().map(|line| setting(s, window, line, scale, t)), t);
    let (title, about, body) = match step {
        1 => ("Welcome to bbar", "These keys open it from anywhere:".to_owned(), hotkey(window, t)),
        2 => (
            "Switch apps with one letter",
            format!("Hold {} and press the first letter of an open app. Hold it alone to see them all.", window.settings.letters_key),
            col().w_full().gap(PAD * 2.0).child(some(&["plugin:letters", "letters-key"])).child(open_apps(s, window, scale, t)),
        ),
        3 => ("Pick what you want", "You can change all of this later in the settings.".to_owned(), some(&["autostart", "plugin:clips", "plugin:snippets", "plugin:files"])),
        _ => ("You are ready", "Some things to type or press in bbar:".to_owned(), examples(t)),
    };
    let dots = row().gap(6.0).center_y().children((1..=STEPS).map(|at| el().size(if at == step { 18.0 } else { 6.0 }, 6.0).radius(3.0).fill(if at == step { t.accent } else { t.cap })));
    let back = if step == 1 {
        button("skip", "Skip", t).on_press(|s: &mut State, tx: &mut Tx| s.set("step", "", "0", tx))
    } else {
        button("back", "Back", t).on_press(move |s: &mut State, tx: &mut Tx| s.set("step", "", &(step - 1).to_string(), tx))
    };
    let next = control("next", "Continue".to_owned(), t)
        .px(PAD * 2.0)
        .fill(t.accent)
        .hover_fill(t.accent.alpha(0.88))
        .on_press(go_on)
        .child(text(if step == STEPS { "Start Using bbar" } else { "Continue" }).font(SMALL).color(t.background));
    col()
        .w_full()
        .h_full()
        .items_center()
        .child(el().w_full().h(BAND).window_drag())
        .child(
            col()
                .key(format!("step-{step}"))
                .w(CONTENT)
                .grow(1.0)
                .min_h(0.0)
                .center()
                .gap(PAD * 3.0)
                .children((step == 1).then(|| icon(&MARK, 56.0).color(t.accent)))
                .child(col().items_center().gap(PAD).child(text(title).font(WELCOME).color(t.text)).child(text(about).font(DETAIL).color(t.weak).wrap().align(Align::Center)))
                .child(body),
        )
        .child(row().w(CONTENT).h(72.0).center_y().child(row().w(0.0).grow(1.0).child(back)).child(dots).child(row().w(0.0).grow(1.0).child(spacer()).child(next)))
}

fn hotkey(window: &Window, t: &Theme) -> El {
    let settings = &window.settings;
    let is_waiting = settings.records == "hotkey";
    let caps = settings.hotkey.split('+').map(|key| {
        row().h(48.0).min_w(48.0).px(PAD * 2.0).radius(10.0).center().fill(t.cap).border(1.0, t.edge).child(text(key_name(key)).font(HEADING).color(t.text))
    });
    let (says, colour) = if !settings.notice.is_empty() && settings.is_error {
        (settings.notice.clone(), t.error)
    } else if is_waiting {
        ("Press the new keys, or Esc to keep these".to_owned(), t.accent)
    } else if settings.has_tried {
        ("That works".to_owned(), t.on)
    } else {
        ("Try them now".to_owned(), t.weak)
    };
    col()
        .items_center()
        .gap(PAD * 2.0)
        .child(row().gap(PAD).children(caps))
        .child(text(says).font(TITLE).color(colour))
        .child(button("record", "Use Other Keys", t).on_press(|s: &mut State, tx: &mut Tx| s.set("record", "hotkey", "", tx)))
}

/// Some apps that are open, with their letters.
fn open_apps(s: &State, window: &Window, scale: f32, t: &Theme) -> El {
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
    row().w_full().gap(PAD).flex_wrap().justify_center().children(apps)
}

fn examples(t: &Theme) -> El {
    let typed = |what: &'static str| row().h(24.0).px(PAD).radius(6.0).center().fill(t.cap).child(text(what).font(SMALL).color(t.text));
    let line = |what: El, does: &'static str| row().h(48.0).px(PAD * 2.0).gap(GAP).center_y().child(row().w(180.0).child(what)).child(text(does).font(DETAIL).color(t.weak));
    let lines = [
        line(typed("20% off 150"), "Sums, units, money and dates"),
        line(typed("clipboard history"), "What you copied before"),
        line(typed("a file name"), "Finds it anywhere on this computer"),
        line(keys("ctrl+k", t.text, t), "Everything else you can do with a result"),
        line(keys("ctrl+,", t.text, t), "Opens the settings"),
    ];
    card(lines.into_iter(), t)
}
