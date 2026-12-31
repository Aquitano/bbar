use super::*;
use rune::tok::motion;
use rune::{Align, Transition};
use crate::icons::{ARROW, MARK, RETURN};
use crate::view::{cap, keys};

/// The four short steps a new user sees before the real launcher.
pub(super) fn first_steps(s: &State, window: &Window, scale: f32, t: &Theme) -> El {
    let step = window.settings.step;
    let body = match step {
        1 => welcome_step(window, t),
        2 => outcome_step(s, window, scale, t),
        3 => letters_step(s, window, scale, t),
        _ => ready_step(window, t),
    };
    let back = (step > 1).then(||
        footer_button("back", "Back", t)
            .on_press(move |s: &mut State, tx: &mut Tx| s.set("step", "", &(step - 1).to_string(), tx))
            .child(text("Back").font(TITLE).color(t.text)),
    );
    let is_offer = step == 2 && !window.is_on("plugin:letters");
    let later = match step {
        1 => Some(footer_button("skip", "Skip", t).on_press(|s: &mut State, tx: &mut Tx| s.leave_settings("", tx)).child(text("Skip").font(TITLE).color(t.weak))),
        2 if is_offer => Some(footer_button("later", "Not now", t).on_press(|s: &mut State, tx: &mut Tx| s.set("step", "", "3", tx)).child(text("Not now").font(TITLE).color(t.weak))),
        _ => None,
    };
    let name = if is_offer { "Turn on App Letters" } else if step == STEPS { "Open bbar" } else { "Continue" };
    let next = footer_button("next", name, t)
        .fill(t.accent)
        .hover_fill(t.accent.alpha(0.86))
        .on_press(go_on)
        .child(text(name).font(TITLE).color(t.background))
        .child(icon(&RETURN, 13.0).color(t.background.alpha(0.72)));
    col()
        .w_full()
        .h_full()
        .items_center()
        .child(el().w_full().h(BAND).window_drag())
        .child(body.key(format!("step-{step}")).grow(1.0).min_h(0.0))
        .child(
            row()
                .w(CONTENT)
                .h(72.0)
                .center_y()
                .child(row().w(0.0).grow(1.0).children(back))
                .child(progress(step, t))
                .child(row().w(0.0).grow(1.0).gap(PAD).child(spacer()).children(later).child(next)),
        )
}

pub(super) fn go_on(s: &mut State, tx: &mut Tx) {
    let Some(window) = &mut s.settings else { return };
    match window.settings.step {
        2 if !window.is_on("plugin:letters") => {
            window.turned_on = Some(Instant::now());
            s.set("change", "plugin:letters", "", tx);
        }
        2 if window.turned_on.is_some_and(|at| at.elapsed() < state::DOUBLE) => {}
        STEPS => s.leave_settings("", tx),
        step => s.set("step", "", &(step + 1).to_string(), tx),
    }
}

fn welcome_step(window: &Window, t: &Theme) -> El {
    let (says, colour) = welcome(window, t);
    col()
        .w(CONTENT)
        .items_center()
        .center()
        .gap(PAD * 2.0)
        .child(welcome_mark(t))
        .child(col().items_center().gap(PAD).child(text("Your work, one key away").font(WELCOME).color(t.text)).child(text(says).font(DETAIL).color(colour).wrap().align(Align::Center)))
        .child(hotkey(window, t))
}

/// The mark starts as a quiet outline, then fills and lifts a small glow.
fn welcome_mark(t: &Theme) -> El {
    el()
        .key("welcome-mark")
        .size(84.0, 84.0)
        .radius(24.0)
        .center()
        .fill(t.accent.alpha(0.10))
        .border(1.0, t.accent.alpha(0.70))
        .box_shadow(rune::Shadow { x: 0.0, y: 8.0, blur: 24.0, spread: 0.0, color: t.accent.alpha(0.24), inset: false })
        .transition(Transition::asymmetric(Transition::opacity(), Transition::none()))
        .child(icon(&MARK, 52.0).color(t.accent))
}

fn outcome_step(s: &State, window: &Window, _scale: f32, t: &Theme) -> El {
    let cards = [
        ("history", "Get back what you copied an hour ago", "plugin:clips", "clipboard history", "Copied text", "Open the thing you used earlier"),
        ("apps", "Open any app from the keyboard", "", "open apps", "Code", "Type a name and press Enter"),
        ("answers", "Get a quick answer while you work", "plugin:answers", "20% off 150", "30", "Sums, money, units and dates"),
        ("snippets", "Write your usual words anywhere", "plugin:snippets", "\"email", "you@example.com", "Your address, ready to paste"),
        ("files", "Find a file without opening folders", "plugin:files", "kind:image", "photo.png", "Search by name, kind or size"),
    ];
    let cards: Vec<El> = cards.into_iter().map(|(id, title, plugin, query, answer, detail)| {
        let enabled = plugin.is_empty() || window.is_on(plugin);
        demo_card(id, title, query, answer, detail, enabled, t)
    }).collect();
    let mut grid = col().grow(1.0).min_w(0.0).gap(PAD);
    let mut cards = cards.into_iter();
    while let Some(left) = cards.next() {
        let right = cards.next();
        grid = grid.child(row().w_full().gap(PAD).child(left).children(right));
    }
    row()
        .w(CONTENT)
        .grow(1.0)
        .min_h(0.0)
        .gap(PAD * 4.0)
        .center_y()
        .child(col().w(190.0).min_w(170.0).gap(PAD).child(text("What gets easier").font(WELCOME).color(t.text).wrap()).child(text("bbar brings the useful part of your tools close to your hands.").font(DETAIL).color(t.weak).wrap()).child(optional_choices(s, window, t)))
        .child(grid)
}

fn optional_choices(_: &State, window: &Window, t: &Theme) -> El {
    let choices = [("autostart", "Start with Windows"), ("plugin:clips", "Keep what you copy"), ("plugin:snippets", "Fill snippets"), ("plugin:files", "Search files")];
    col().gap(4.0).children(choices.into_iter().filter_map(|(id, title)| {
        let line = window.line(id)?;
        let is_on = line.value == "On";
        let id = id.to_owned();
        Some(row().key(format!("option-{id}")).h(27.0).gap(PAD).center_y().role("switch").label(title).checked(is_on).focusable(true).radius(7.0).hover_fill(t.hover).on_press(move |s: &mut State, tx: &mut Tx| s.set("change", &id, "", tx)).child(text(title).font(KEYCAP).color(t.text)).child(switch(is_on, t)))
    }))
}

fn demo_card(id: &str, title: &str, query: &str, answer: &str, detail: &str, enabled: bool, t: &Theme) -> El {
    let quiet = row().h(35.0).gap(GAP).center_y().child(el().size(24.0, 24.0).radius(7.0).fill(t.accent.alpha(0.16)).center().child(icon(&SEARCH, 14.0).color(t.accent))).child(text(query.to_owned()).font(SMALL).color(t.weak).truncate());
    let demo = col().gap(4.0).group_opacity(0.0, 1.0).children([
        row().h(24.0).gap(PAD).center_y().child(cap(text(query.to_owned()).font(KEYCAP).color(t.text), t)).child(text("Enter").font(KEYCAP).color(t.weak)),
        row().h(28.0).gap(PAD).center_y().child(el().size(18.0, 18.0).radius(5.0).fill(t.on.alpha(0.18)).center().child(icon(&RETURN, 11.0).color(t.on))).child(col().child(text(answer.to_owned()).font(TITLE).color(t.text)).child(text(detail.to_owned()).font(KEYCAP).color(t.weak))),
    ]);
    col()
        .key(format!("demo-{id}"))
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .min_h(122.0)
        .px(PAD * 1.5).py(PAD * 1.5)
        .gap(PAD)
        .radius(14.0)
        .fill(if enabled { t.hover } else { t.cap })
        .border(1.0, if enabled { t.line } else { t.edge })
        .opacity(if enabled { 1.0 } else { 0.52 })
        .hover_group()
        .group_focus_within(format!("demo-{id}"))
        .focusable(true)
        .hover_scale(1.02)
        .focus_ring(2.0, 2.0, t.accent)
        .child(text(title.to_owned()).font(TITLE).color(t.text).wrap())
        .child(quiet.group_opacity(1.0, 0.0))
        .child(demo)
        .label(title.to_owned())
}

fn letters_step(_s: &State, window: &Window, _scale: f32, t: &Theme) -> El {
    let apps: Vec<&Setting> = window.settings.lines.iter().filter(|line| line.kind == "letter" && !line.value.is_empty()).take(8).collect();
    let tested = window.letter_test.as_deref().map(str::to_ascii_uppercase);
    let key = window.letters_key();
    let held = crate::letters::is_held();
    let keys = apps.iter().map(|line| {
        let letter = line.value.to_ascii_uppercase();
        let works = tested.as_deref() == Some(letter.as_str());
        row()
            .key(format!("letter-test-{}", line.id))
            .h(46.0)
            .min_w(126.0)
            .px(PAD)
            .gap(PAD)
            .center_y()
            .radius(10.0)
            .fill(if works { t.on.alpha(0.18) } else if held { t.accent.alpha(0.12) } else { t.hover })
            .border(1.0, if works { t.on } else if held { t.accent } else { t.line })
            .child(cap(text(letter).font(HEADING).color(if works { t.on } else { t.text }), t))
            .child(col().gap(1.0).child(text(line.title.clone()).font(SMALL).color(t.text).truncate()).child(text(if works { "That works" } else { "Hold and press" }).font(KEYCAP).color(if works { t.on } else { t.weak })))
    });
    row()
        .w(CONTENT)
        .grow(1.0)
        .min_h(0.0)
        .gap(PAD * 4.0)
        .center_y()
        .child(col().w(205.0).min_w(180.0).gap(PAD).child(text("One letter per app").font(WELCOME).color(t.text).wrap()).child(text(format!("Hold {key}. Press a letter. Stay right here.")).font(DETAIL).color(if tested.is_some() { t.on } else { t.weak }).wrap()).child(text(if held { "The key is held" } else { "Try it when you are ready" }).font(SMALL).color(t.weak)))
        .child(col().grow(1.0).min_w(0.0).gap(PAD).children(keys).opacity(if apps.is_empty() { 0.5 } else { 1.0 }))
}

fn ready_step(window: &Window, t: &Theme) -> El {
    col()
        .w(CONTENT)
        .items_center()
        .center()
        .gap(PAD * 2.0)
        .child(col().items_center().gap(PAD).child(text("You are ready").font(WELCOME).color(t.text)).child(text("Open bbar once. Then try something useful.").font(DETAIL).color(t.weak)))
        .child(hotkey(window, t))
        .child(examples(window, t))
}

fn progress(step: usize, t: &Theme) -> El {
    row().gap(6.0).center_y().children((1..=STEPS).map(|at| {
        el().key(format!("progress-{at}")).h(4.0).w(if at == step { 30.0 } else { 12.0 }).radius(2.0).fill(if at == step { t.accent } else { t.weak.alpha(0.42) })
    }))
}

fn footer_button(key: &'static str, label: &str, t: &Theme) -> El {
    control(key, label.to_owned(), t).h(36.0).px(PAD * 1.5).radius(10.0).focus_ring(2.0, 2.0, t.accent)
}

fn welcome(window: &Window, t: &Theme) -> (String, Color) {
    let settings = &window.settings;
    if !settings.notice.is_empty() && settings.is_error { (settings.notice.clone(), t.error) }
    else if settings.records == "hotkey" { ("Press the new keys, or Esc to keep these".to_owned(), t.accent) }
    else if settings.has_tried { ("That works".to_owned(), t.on) }
    else { ("Press these keys to open it from anywhere".to_owned(), t.weak) }
}

fn hotkey(window: &Window, t: &Theme) -> El {
    let settings = &window.settings;
    let caps = settings.hotkey.split('+').map(|key| {
        let is_held = match key { "ctrl" => window.held.cmd, "alt" => window.held.alt, "shift" => window.held.shift, "super" => window.held.logo, _ => false };
        let (fill, edge) = if settings.has_tried { (t.on.alpha(0.18), t.on) } else if is_held { (t.accent.alpha(0.18), t.accent) } else { (t.cap, t.edge) };
        row().key(format!("key-{key}")).h(48.0).min_w(48.0).px(PAD * 2.0).radius(10.0).center().motion(motion::SNAP).fill(fill).border(1.0, edge).child(text(key_name(key)).font(HEADING).color(t.text))
    });
    col().items_center().gap(PAD).child(row().gap(PAD).children(caps)).child(button("record", "Record another", t).on_press(|s: &mut State, tx: &mut Tx| s.set("record", "hotkey", "", tx)))
}

fn examples(window: &Window, t: &Theme) -> El {
    let line = |what: El, does: &'static str| row().w_full().h(42.0).px(PAD * 1.5).gap(GAP).radius(10.0).center_y().child(row().w(150.0).child(what)).child(text(does).font(SMALL).color(t.weak)).child(spacer());
    let typed = |what: &'static str, does: &'static str| line(row().h(24.0).px(PAD).radius(6.0).center().fill(t.cap).child(text(what).font(SMALL).color(t.text)), does)
        .key(format!("try-{what}"))
        .role("button")
        .label(format!("Try {what}"))
        .focusable(true)
        .hover_fill(t.hover)
        .press_fill(t.pressed)
        .focus_ring(2.0, 1.0, t.accent)
        .on_press(move |s: &mut State, tx: &mut Tx| s.leave_settings(what, tx))
        .child(icon(&ARROW, 16.0).color(t.weak));
    let mut lines = Vec::new();
    if window.is_on("plugin:answers") { lines.push(typed("20% off 150", "Sums, units, money and dates")); }
    if window.is_on("plugin:clips") { lines.push(typed("clipboard history", "What you copied before")); }
    if window.is_on("plugin:timers") { lines.push(typed("timer 10 min", "Tells you when it ends")); }
    lines.push(line(keys("ctrl+k", t.text, t), "Everything else you can do with a result"));
    lines.push(line(keys("ctrl+,", t.text, t), "Opens the settings"));
    card(lines.into_iter(), t)
}
