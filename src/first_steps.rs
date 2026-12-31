use super::*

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

pub(super) fn first_steps(s: &State, window: &Window, scale: f32, t: &Theme) -> El {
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
