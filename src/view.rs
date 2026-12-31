//! Draws the window: the search field, the list, and what the keys do.

use rune::tok::motion;
use rune::{Anim, Chord, Color, Cx, El, GrowthSpec, ScrollFade, ScrollSpec, Span, Tx, col, el, icon, rich, row, spacer, text, text_input};

use crate::core::Row;
use crate::icons::{self, ARROW, BACK, MARK, RETURN, SEARCH};
use crate::state::{FIELD, LIST, PANEL_FIELD, PANEL_LIST, State};
use crate::preview::preview;
use crate::theme::*;

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let is_dark = cx.system_dark();
    let t = theme(is_dark);
    let scale = cx.env().scale;
    let line = || el().w_full().h(1.0).fill(t.line);
    #[cfg(target_os = "macos")]
    let surface = col().system_material(rune::SystemMaterial::Popover).fill(t.background.alpha(0.72));
    #[cfg(windows)]
    let surface = col().fill(t.background);
    surface
        .w_full()
        .h_full()
        // Else a row that the mouse has left fades out.
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT)
        .child(search(s, &t))
        .child(line())
        .child(match &s.model.preview {
            Some(shown) => row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(col().w(NARROW).min_w(NARROW).h_full().child(list(s, is_dark, scale)))
                .child(el().w(1.0).h_full().fill(t.line))
                .child(preview(s, shown, &t)),
            None if !s.model.nothing.is_empty() => col()
                .w_full().grow(1.0).center().gap(GAP).px(PAD * 4.0).pb(SECTION_HEIGHT)
                .child(icon(&SEARCH, 32.0).color(t.faint))
                .child(text(s.model.nothing.clone()).font(TITLE).color(t.weak).truncate()),
            None => list(s, is_dark, scale),
        })
        .child(line())
        .child(footer(s, &t))
        .children(s.celebration.is_some().then(|| confetti(&t)))
        .children(s.model.is_panel_open.then(|| panel(s, &t)))
}

/// A small, contained celebration. It disappears after the first launch.
fn confetti(t: &Theme) -> El {
    let pieces = [(72.0, 86.0, t.accent), (146.0, 124.0, t.on), (230.0, 74.0, t.error), (318.0, 142.0, t.accent), (410.0, 92.0, t.on), (508.0, 132.0, t.error), (620.0, 78.0, t.accent), (690.0, 118.0, t.on)];
    el().key("onboarding-confetti").w_full().h_full().absolute(0.0, 0.0).inert().children(pieces.into_iter().enumerate().map(|(index, (x, y, colour))| {
        el().key(format!("confetti-{index}")).size(7.0, 12.0).absolute(x, y).radius(2.0).fill(colour).rotate((index as f32 * 0.35) - 0.7)
    }))
}

fn search(s: &State, t: &Theme) -> El {
    let leading = if s.model.can_go_back {
        el().key("back").role("button").label("Back")
            .size(32.0, 32.0).radius(PAD).center()
            .hover_fill(t.hover).press_fill(t.selected)
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.on("back", "", tx);
                tx.focus_when_shown(FIELD, false);
            })
            .child(icon(&BACK, 20.0).color(t.text))
    } else {
        el().w(32.0).center().child(icon(&SEARCH, 22.0).color(t.weak))
    };
    row()
        .h(SEARCH_HEIGHT)
        .px(12.0)
        .gap(PAD)
        .center_y()
        .window_drag()
        .child(leading)
        .child(
            text_input(&s.query, QUERY)
                .key(FIELD)
                .label("Search")
                .single_line()
                .grow(1.0)
                .color(t.text)
                .caret_color(t.accent)
                .placeholder(s.model.hint.clone(), t.weak)
                .active_descendant(s.row_key(s.model.selected).unwrap_or_default())
                .on_edit(|s: &mut State| &mut s.query)
                .on_input_change(|s: &mut State, tx| {
                    let query = s.query.text.clone();
                    s.on("typed", &query, tx);
                })
                .on_input_key(State::on_key),
        )
}

/// Only the rows in sight are there, and so are only their icons.
fn list(s: &State, is_dark: bool, scale: f32) -> El {
    let rows = col()
        .key("rows")
        .px(PAD)
        .pb(PAD)
        .growth(GrowthSpec::default())
        .virtual_rows(s.model.rows.len(), ROW_HEIGHT, |s: &State, index| s.row_key(index).unwrap_or_default().into(), move |s: &State, index| item(s, index, scale, &theme(is_dark)))
        .virtual_row_heights(|s: &State, index| height(s, index));
    col().key(LIST).role("listbox").label("Results").grow(1.0).min_h(0.0).mb(REST - FADE).w_full().scroll(ScrollSpec::default()).scroll_fade(ScrollFade::strength(FADE).full_at(1.0)).scroll_margin(FADE).child(rows)
}

/// Whether a heading stands above this row.
fn starts_section(s: &State, index: usize) -> bool {
    let rows = &s.model.rows;
    index == 0 || rows[index - 1].section != rows[index].section
}

fn height(s: &State, index: usize) -> f32 {
    let row = if s.model.rows[index].kind == "answer" { ANSWER_HEIGHT } else { ROW_HEIGHT };
    row + if starts_section(s, index) { SECTION_HEIGHT } else { 0.0 }
}

fn item(s: &State, index: usize, scale: f32, t: &Theme) -> El {
    let Some(item) = s.model.rows.get(index) else { return el() };
    let is_selected = index == s.model.selected;
    // What Ctrl opens the row with.
    let number = (s.has_numbers && index < 9).then(|| cap(text((index + 1).to_string()).font(KEYCAP).color(t.text), t));
    // An answer is a card, selected or not. As large as it is, it needs less light than a row.
    let (rest, selected) = if item.kind == "answer" { (t.hover, t.cap) } else { (Color::TRANSPARENT, t.selected) };
    let body = if item.kind == "answer" { answer(item, t).children(number.map(|number| number.pin(None, Some(PAD), Some(PAD), None))) } else { line(s, item, scale, is_selected, number, t) }
        .role("option")
        .label(item.title.replace('\u{1}', ""))
        .a11y_selected(is_selected)
        .radius(PAD)
        .fill(if is_selected { selected } else { rest })
        .hover_fill(if is_selected { selected } else { t.hover })
        .press_fill(t.pressed)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.press("press", index, tx);
        });
    let heading = starts_section(s, index).then(|| row().h(SECTION_HEIGHT).px(PAD).pb(4.0).items_end().child(text(item.section.clone()).font(SMALL).color(t.weak).truncate()));
    col().w_full().children(heading).child(body)
}

fn line(s: &State, item: &Row, scale: f32, is_selected: bool, number: Option<El>, t: &Theme) -> El {
    let kind = match item.kind.as_str() {
        "app" | "store" => "Application",
        "command" | "script" | "web" => "Command",
        "file" => "File",
        "folder" => "Folder",
        "snippet" => "Snippet",
        "window" => "Window",
        "bookmark" => "Bookmark",
        _ => "",
    };
    // Beside a preview there is only room for the name.
    let is_narrow = s.model.preview.is_some();
    let kind = if is_narrow { "" } else { kind };
    let (weak, faint) = if is_selected { (t.weak_selected, t.weak_selected) } else { (t.weak, t.faint) };
    let is_file = matches!(item.kind.as_str(), "file" | "folder");
    let detail = text(item.detail.clone()).font(ASIDE).color(weak).grow(1.0).min_w(0.0);
    row()
        .h(ROW_HEIGHT)
        .px(PAD)
        .gap(GAP)
        .center_y()
        .child(picture(s, item, scale, t))
        // The name comes first, and the path takes what is left.
        .child(title(s, item, t).font(if is_file { DETAIL } else { TITLE }).truncate().shrink_by(0.0).max_w(match (is_narrow, &number) {
            (true, None) => NARROW_NAME,
            (true, Some(_)) => NARROW_NAME - KEY - 2.0 * GAP,
            (false, _) => NAME_WIDTH,
        }))
        .children((!item.tag.is_empty()).then(|| cap(text(item.tag.clone()).font(KEYCAP).color(weak), t)))
        // The end of a path says more than its middle.
        .child(if is_file { detail.truncate_middle() } else { detail.truncate() })
        .child(number.unwrap_or_else(|| match (item.kind.as_str(), item.right.as_str()) {
            ("setting", "On") => switch(true, t),
            ("setting", "Off") => switch(false, t),
            _ => text(kind).font(KIND).color(faint),
        }))
}

/// The letters that were typed stand out from the others.
fn title(s: &State, item: &Row, t: &Theme) -> El {
    match s.marked(item) {
        Some(marked) => parts(&marked, t.weak_selected, t.text),
        None => text(item.title.clone()).color(t.text),
    }
}

/// A text where what stands between two bytes 1 has another colour.
pub fn parts(marked: &str, colour: Color, inside: Color) -> El {
    let mut plain = String::new();
    let mut spans = Vec::new();
    for (index, part) in marked.split('\u{1}').enumerate() {
        let start = plain.len();
        plain.push_str(part);
        if index % 2 == 1 {
            spans.push(Span::new(start, plain.len()).color(inside));
        }
    }
    rich(plain, spans).color(colour)
}

pub fn switch(is_on: bool, t: &Theme) -> El {
    let knob = el().key("knob").size(14.0, 14.0).absolute(if is_on { 16.0 } else { 2.0 }, 2.0).radius(7.0).fill(Color::WHITE);
    el().key("switch").size(32.0, 18.0).radius(9.0).fill(if is_on { t.on } else { t.off }).motion(motion::SNAP).child(knob)
}

/// Windows' icon, or a glyph on a tile.
pub fn picture(s: &State, item: &Row, scale: f32, t: &Theme) -> El {
    let square = || el().size(ICON, ICON).center();
    let tile = |colour: Color| square().radius(6.0).fill(colour);
    // A colour is its own picture.
    if let Some(colour) = icons::colour(&item.left).filter(|_| item.icon == "clip-color") {
        return tile(colour);
    }
    let drawn = icons::text_file(item);
    if drawn.is_none() && let Some(image) = s.shell.as_ref().and_then(|shell| shell.of(item, scale)) {
        return square().pixels(image.pixels());
    }
    match drawn.or_else(|| icons::glyph(&item.icon)) {
        Some((glyph, colour)) => tile(colour).gradient(Color::WHITE.alpha(0.16), Color::TRANSPARENT).child(icon(glyph, 16.0).color(Color::WHITE)),
        None => tile(t.cap).child(text(icons::initial(item)).font(SMALL).color(t.weak)),
    }
}

/// The question on the left and its answer on the right.
fn answer(item: &Row, t: &Theme) -> El {
    let half = |content: El, below: &str| {
        col().w(0.0).grow(1.0).h_full().center().gap(14.0).px(PAD * 2.0).child(content).child(
            row().h(22.0).px(PAD).radius(5.0).fill(t.cap).center_y().child(text(below.to_owned()).font(SMALL).color(t.text)),
        )
    };
    let line = || el().w(1.0).fill(t.line);
    let result = text(item.detail.clone()).color(t.text);
    let result = if item.detail.chars().count() > ANSWER_LETTERS { result.font(LONG_ANSWER).wrap_anywhere().max_lines(4) } else { result.font(ANSWER).truncate() };
    // The unit and its gap move the number up by half their height, and the arrow points from number to number.
    let above = ANSWER_HEIGHT / 2.0 - 18.0 - 9.0 - PAD;
    row()
        .h(ANSWER_HEIGHT)
        .child(half(question(&item.title, t), &item.left))
        .child(col().h_full().items_center().gap(PAD).child(line().h(above)).child(icon(&ARROW, 18.0).color(t.weak_selected)).child(line().grow(1.0)))
        .child(half(row().gap(GAP).center_y().min_w(0.0).children(icons::colour(&item.icon).map(|colour| el().size(ICON, ICON).radius(6.0).fill(colour))).child(result), &item.right))
}

/// The core puts the byte 1 around what is only there to connect the numbers.
fn question(marked: &str, t: &Theme) -> El {
    parts(marked, t.text, t.weak_selected).font(ANSWER).truncate()
}

fn footer(s: &State, t: &Theme) -> El {
    let notice = text(s.model.notice.clone()).font(SMALL).color(if s.model.is_error { t.error } else { t.text });
    let button = |key: &'static str, label: &str| row().key(key).role("button").label(label.to_owned()).h(28.0).px(PAD).gap(PAD).radius(6.0).center_y().hover_fill(t.hover).press_fill(t.pressed);
    let first = &s.model.main_action;
    let main = (!first.is_empty()).then(|| {
        button("first-action", first)
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.press("press", s.model.selected, tx);
            })
            .child(text(first.clone()).font(SMALL).color(t.text))
            .child(cap(icon(&RETURN, 13.0).color(t.weak), t))
    });
    let has_actions = !first.is_empty() && s.model.rows.get(s.model.selected).is_some_and(|row| row.kind != "prompt");
    let more = has_actions.then(|| button("open-actions", "Actions")
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.on("panel", "", tx);
        })
        .child(text("Actions").font(SMALL).color(t.weak))
        .child(keys("ctrl+k", t.weak, t)));
    row()
        .h(FOOTER_HEIGHT)
        .fill(t.footer)
        .pl(PAD * 2.0)
        .pr(PAD)
        .gap(4.0)
        .center_y()
        .child(el().w(ICON).center().child(icon(&MARK, 20.0).color(t.accent)))
        .children((!s.model.mode.is_empty()).then(|| cap(text(s.model.mode.clone()).font(KEYCAP).color(t.text), t).ml(PAD - 4.0)))
        .child(notice.ml(PAD - 4.0).grow(1.0).truncate())
        .children(main)
        .children(more.is_some().then(|| el().w(1.0).h(14.0).fill(t.line)))
        .children(more)
}

pub fn cap(content: El, t: &Theme) -> El {
    row().h(KEY).min_w(KEY).px(5.0).radius(5.0).fill(t.cap).border(1.0, t.line).center().child(content)
}

/// `ctrl+k` as keys to press. On a Mac the core's `ctrl` is Cmd.
pub fn keys(chord: &str, colour: Color, t: &Theme) -> El {
    let caps = chord.split('+').filter(|key| !key.is_empty()).map(|key| match key {
        "enter" => cap(icon(&RETURN, 13.0).color(colour), t),
        _ => cap(text(key_name(key)).font(KEYCAP).color(colour), t),
    });
    row().gap(3.0).children(caps)
}

pub fn key_name(key: &str) -> String {
    match key {
        "ctrl" if cfg!(target_os = "macos") => "⌘".to_owned(),
        "alt" if cfg!(target_os = "macos") => "⌥".to_owned(),
        "shift" if cfg!(target_os = "macos") => "⇧".to_owned(),
        _ => Chord::parse(key).map_or_else(|_| capital(key), |chord| chord.label()),
    }
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn panel(s: &State, t: &Theme) -> El {
    let title = s.model.rows.get(s.model.selected).map(|row| row.title.replace('\u{1}', "")).unwrap_or_default();
    let mut list = col().key(PANEL_LIST).role("listbox").label("Actions")
        .h(36.0 * s.model.actions.len().clamp(1, 9) as f32 + 12.0)
        .scroll(ScrollSpec::default()).scroll_margin(6.0).padding(6.0);
    for (index, action) in s.model.actions.iter().enumerate() {
        let is_selected = index == s.model.selected_action;
        list = list.child(
            row()
                .key(format!("action-{}", action.title))
                .role("option")
                .label(action.title.clone())
                .a11y_selected(is_selected)
                .h(36.0)
                .shrink_by(0.0)
                .px(PAD)
                .gap(10.0)
                .radius(6.0)
                .center_y()
                .fill(if is_selected { t.selected } else { Color::TRANSPARENT })
                .hover_fill(if is_selected { t.selected } else { t.hover })
                .press_fill(t.pressed)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.press("press-action", index, tx);
                })
                .children(icons::glyph(&action.icon).map(|(glyph, _)| icon(glyph, 18.0).color(if action.icon == "trash" { t.error } else { t.text })))
                .child(text(action.title.clone()).font(TITLE.lh(18.0)).color(t.text).truncate())
                .child(spacer())
                .child(keys(&action.keys, if is_selected { t.weak_selected } else { t.weak }, t)),
        );
    }
    if s.model.actions.is_empty() {
        list = list.child(row().h(36.0).px(PAD).center_y().child(text("No action has this name").font(DETAIL).color(t.weak)));
    }
    let field = text_input(&s.action_query, DETAIL)
        .key(PANEL_FIELD)
        .label("Search for actions")
        .active_descendant(s.model.actions.get(s.model.selected_action).map(|action| format!("action-{}", action.title)).unwrap_or_default())
        .single_line()
        .grow(1.0)
        .color(t.text)
        .caret_color(t.accent)
        .placeholder("Search for actions…", t.weak)
        .on_edit(|s: &mut State| &mut s.action_query)
        .on_input_change(|s: &mut State, tx| {
            let query = s.action_query.text.clone();
            s.on("typed-action", &query, tx);
        })
        .on_input_key(State::on_key);
    let card = col()
        .key("panel")
        .pin(None, None, Some(PAD), Some(FOOTER_HEIGHT + PAD))
        .w(340.0)
        .radius(12.0)
        .fill(t.panel)
        .border(1.0, t.edge)
        .shadow(8.0, 24.0, Color::BLACK.alpha(0.26))
        // Else a press on the card would be one beside it.
        .on_press(|_: &mut State| {})
        .child(row().h(36.0).px(14.0).pt(6.0).center_y().child(text(title).font(SMALL).color(t.weak).truncate()))
        .child(list)
        .child(el().w_full().h(1.0).fill(t.line))
        .child(row().h(40.0).px(14.0).center_y().child(field));
    el().key("beside-panel")
        .fill(t.shade)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.on("panel", "", tx);
        })
        .child(card)
}
