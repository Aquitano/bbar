//! The first shortcut belongs to the film. The next one opens the real launcher.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use rune::{Curve, Image, Shape, SurfaceFit, canvas};

use super::*;
use super::film::{Clip, Film};

fn white() -> Color { Color::srgb(0xf6f1ef) }
fn red() -> Color { Color::srgb(0xe5534b) }
fn black() -> Color { Color::srgb(0x0d0c0e) }
const HOVER: Curve = Curve::ease_in_out(0.12);

struct Success {
    title: String,
    line: &'static str,
    letter: Option<char>,
    due: Option<Instant>,
}

pub(crate) struct First {
    // Recording and cancelling both clear the core's transient notice.
    pub(crate) conflict: Option<String>,
    entered: f64,
    leaving: Option<f64>,
    held: Option<f64>,
    base_down: bool,
    base_changed: bool,
    opened: Option<Instant>,
    pointer: bool,
    position: Option<(f32, f32)>,
    success: Option<Success>,
    turned_on: Option<Instant>,
    now: f64,
    epoch: Option<f64>,
    pressed: Option<f64>,
    film: Option<Film>,
    stills: [Image; 2],
    stills_ready: bool,
    reduced: Option<bool>,
}

/// Whether this process has drawn the film.
static FILMED: AtomicBool = AtomicBool::new(false);

/// The graphics driver keeps hundreds of megabytes until the process ends. So bbar starts again after the
/// first steps, once nobody would notice.
pub(super) fn let_go(app: Option<&rune::AppHandle<State>>) {
    if cfg!(debug_assertions) || !FILMED.swap(false, Relaxed) { return; }
    let Some(app) = app.cloned() else { return };
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(20));
        let again = app.clone();
        app.update(move |s, _| if s.settings.is_none() && !state::is_shown() && !letters::is_held() { again.relaunch() });
    });
}

impl First {
    pub fn new() -> Self {
        FILMED.store(true, Relaxed);
        Self {
            conflict: None, entered: 0.0, leaving: None, held: None, base_down: false, base_changed: false,
            opened: None, success: None, pointer: false, position: None, turned_on: None,
            now: 0.0, epoch: None, pressed: None, film: None, stills: film::stills(), stills_ready: false, reduced: None }
    }

    pub(super) fn enter(&mut self, step: usize) {
        self.entered = self.now;
        self.leaving = None;
        self.success = None;
        self.opened = None;
        self.held = None;
        self.base_down = false;
        if step == 4 { self.hop(); }
    }

    fn hop(&mut self) {
        if let Some(film) = &mut self.film { film.cut(Clip::Hop); }
    }

    pub(crate) fn opened(&mut self, step: usize) {
        // Opening the launcher again cancels the pending return from either exercise.
        if self.success.as_ref().is_some_and(|s| s.due.is_some()) { self.success = None; }
        if step != 2 { return; }
        self.opened = Some(Instant::now());
        self.pointer = false;
        self.position = None;
    }

    pub(crate) fn closed(&mut self) { self.opened = None; }

    pub(super) fn base(&mut self, down: bool) {
        self.base_changed |= self.base_down != down;
        self.base_down = down;
    }

    pub(crate) fn pointer(&mut self, event: &WindowEvent) {
        if self.opened.is_none() { return; }
        // Showing the launcher under a stationary pointer also reports its position.
        self.pointer |= match *event {
            WindowEvent::PointerMoved { x, y, .. } => self.position.replace((x, y)).is_some_and(|p| p != (x, y)),
            WindowEvent::PointerButton { .. } | WindowEvent::Wheel { .. } | WindowEvent::Touch { .. } => true,
            _ => false,
        };
    }

    // Only completed actions count. Escape, a failed search and opening the action panel do not.
    pub(crate) fn action(&mut self, settings: &Settings, event: &str, text: &str, effects: &[Vec<String>], app: Option<&rune::AppHandle<State>>) {
        if event == "failed" && self.success.as_ref().is_some_and(|s| s.due.is_some()) {
            self.success = None;
        }
        if self.success.is_some() { return; }
        let (title, line, letter) = match settings.step {
            2 if matches!(event, "key" | "press" | "press-action") => {
                let Some(start) = self.opened else { return };
                if !effects.iter().any(|e| matches!(e[0].as_str(), "run" | "put" | "copy" | "script") || e[0] == "window" && e[1] == "switch") { return; }
                let mouse = self.pointer || event != "key";
                (format!("{:.1} seconds.", start.elapsed().as_secs_f64()), if mouse { "From anywhere, in any app." } else { "You never touched the mouse." }, None)
            }
            3 if event == "letter" => {
                let Some(effect) = effects.iter().find(|e| e[0] == "window" && e[1] == "switch" || e[0] == "run") else { return };
                let name = if effect[0] == "run" {
                    effect.get(3).map(String::as_str)
                } else if let Some(app) = settings.lines.iter().find(|line| line.id == effect[2]) {
                    Some(app.title.as_str())
                } else {
                    // They can also press a letter beyond the six shown here.
                    text.lines().skip(1).find_map(|line| {
                        let mut parts = line.split('\t');
                        if parts.next()? == effect[2] { parts.nth(1) } else { None }
                    })
                };
                let Some(name) = name else { return };
                (format!("That was {name}."), "", text.chars().next().map(|c| c.to_ascii_uppercase()))
            }
            _ => return,
        };
        let due = Instant::now() + Duration::from_millis(1500);
        self.success = Some(Success { title, line, letter, due: Some(due) });
        // A completely covered window may get no frames. Wake it even then, unless they moved on.
        if let Some(app) = app.cloned() {
            std::thread::spawn(move || {
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                app.update(move |s, tx| {
                    if let Some(w) = &s.settings && let Some(first) = &w.first
                        && first.success.as_ref().and_then(|result| result.due) == Some(due) {
                        #[cfg(windows)]
                        crate::others::earn_front();
                        tx.focus_window(WINDOW);
                    }
                });
            });
        }
    }

    fn done(&self) -> Option<&Success> { self.success.as_ref().filter(|s| s.due.is_none()) }

    pub(super) fn falling(&self) -> bool { self.film.as_ref().is_some_and(|f| f.current == Clip::Fall) }

    fn start(&mut self, step: usize, reduced: bool) {
        self.reduced = Some(reduced);
        let clip = match step {
            1 if self.pressed.is_some() => Clip::Fall,
            1 => Clip::Wait,
            4 => Clip::Hop,
            _ => Clip::Rest,
        };
        self.film = (!reduced && !cfg!(all(target_os = "macos", target_arch = "x86_64"))).then(|| Film::new(clip));
    }
}

pub(crate) fn press(s: &mut State, tx: &mut Tx) {
    tx.instant();
    let Some(w) = &mut s.settings else { return };
    let Some(first) = &mut w.first else { return };
    if first.conflict.is_some() {
        s.set("record", "hotkey", "", tx);
        return;
    }
    if first.falling() {
        if let Some(film) = &mut first.film { film.cut(Clip::Rest); }
    } else if w.settings.step == 1 && first.pressed.is_none() && (first.film.is_some() || first.reduced.is_none()) {
        // The global shortcut can arrive before the first layout has told us about reduced motion.
        first.pressed = Some(first.now);
        if let Some(film) = &mut first.film { film.cut(Clip::Fall); }
        tx.request_urgent_frame();
        return;
    }
    if w.settings.step == 1 { s.set("step", "", "2", tx); }
}

fn finish(s: &mut State, tx: &mut Tx) {
    s.set("step", "", "0", tx);
    tx.close_window();
}

pub(super) fn next(s: &mut State, tx: &mut Tx) {
    let Some(w) = &mut s.settings else { return };
    let offer = w.settings.step == 3 && !w.is_on("plugin:letters");
    let Some(first) = &mut w.first else { return };
    if offer {
        first.turned_on = Some(Instant::now());
        s.set("change", "plugin:letters", "", tx);
    } else if first.turned_on.is_none_or(|at| at.elapsed() >= state::DOUBLE) {
        advance(s, tx);
    }
}

fn advance(s: &mut State, tx: &mut Tx) {
    let Some(w) = &mut s.settings else { return };
    let Some(first) = &mut w.first else { return };
    if w.settings.step == 4 { return finish(s, tx); }
    if first.reduced == Some(true) {
        let next = w.settings.step + 1;
        s.set("step", "", &next.to_string(), tx);
    } else {
        first.leaving.get_or_insert(first.now);
        tx.wake_after(Duration::ZERO);
    }
}

pub(super) fn poll(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    let Some(w) = &mut s.settings else { return false };
    let Some(first) = &mut w.first else { return false };
    tx.instant();
    let before = first.now;
    first.now = t - *first.epoch.get_or_insert(t);
    let mut changed = std::mem::take(&mut first.base_changed) || first.film.as_ref().is_some_and(Film::changing);
    if let Some(film) = &mut first.film && !film.tick(first.now) {
        first.film = None;
        changed = true;
    }
    if !first.stills_ready && first.stills.iter().all(Image::is_ready) {
        first.stills_ready = true;
        changed = true;
    }
    if w.settings.step == 1 && first.reduced.is_some() && first.pressed.is_some()
        && (!first.falling() || first.film.as_ref().is_some_and(|f| f.time() >= 4.3)) {
        s.set("step", "", "2", tx);
        // After a decoder failure the film can no longer wake us for the text entrance.
        tx.wake_after(Duration::ZERO);
        return true;
    }
    if first.leaving.is_some_and(|at| first.now - at >= 0.12) {
        let step = w.settings.step + 1;
        s.set("step", "", &step.to_string(), tx);
        tx.wake_after(Duration::ZERO);
        return true;
    }
    if w.is_in_front && let Some(success) = &mut first.success && let Some(due) = success.due {
        if let Some(delay) = due.checked_duration_since(Instant::now()) {
            tx.wake_after(delay);
        } else {
            success.due = None;
            first.held = None;
            first.entered = first.now;
            first.hop();
        }
    }
    if w.settings.step == 3 && w.is_in_front && letters::enabled() && first.done().is_none() {
        let down = letters::is_held();
        changed |= down != first.held.is_some();
        if down { first.held.get_or_insert(first.now); } else { first.held = None; }
        tx.wake_after(Duration::from_millis(30));
    }
    let motion = first.reduced != Some(true);
    let elapsed = first.now - first.entered;
    let animating = first.leaving.is_some() || motion && (w.settings.step > 1 && elapsed < 0.48
        || w.settings.step == 4 && elapsed < 2.6 || first.held.is_some_and(|at| first.now - at < 0.35))
        || first.film.as_ref().is_some_and(Film::changing)
        || first.now < 2.0 && !first.stills_ready
        || w.settings.step == 1 && (8.0..8.32).contains(&first.now);
    if animating {
        tx.wake_after(Duration::ZERO);
    } else if w.settings.step == 1 && first.now < 8.0 {
        tx.wake_after(Duration::from_secs_f64(8.0 - first.now));
    }
    animating || changed || w.settings.step == 1 && before < 8.32 && first.now >= 8.32
        || elapsed == 0.0 || before - first.entered < 2.6 && elapsed >= 2.6
}

pub(super) fn view(s: &State, w: &Window, cx: &mut Cx<State>) -> El {
    let first = w.first.as_ref().unwrap();
    let reduced = cx.is_reduced_motion();
    let (width, height) = cx.window_size();
    let wait = w.settings.step == 1;
    let still = &first.stills[usize::from(!wait)];
    let mut stage = el().key("stage").size(width, height).fill(black()).pixels_fit(still.pixels(), SurfaceFit::Fill);
    if first.reduced != Some(reduced) {
        stage = stage.child(el().key(format!("motion-{reduced}")).absolute(0.0, 0.0).size(1.0, 1.0)
            .on_layout_tx(move |s: &mut State, _, tx| {
                if let Some(w) = &mut s.settings && let Some(f) = &mut w.first {
                    f.start(w.settings.step, reduced);
                    tx.wake_after(Duration::ZERO);
                }
            }));
    }
    if let Some(film) = &first.film && !reduced {
        stage = film.draw(stage, first.now, (width, height), still);
    }
    stage = stage.child(el().key("ground").absolute(0.0, height * 0.55).size(width, height * 0.45)
        .linear_gradient(std::f32::consts::PI, [(0.0, black().alpha(0.0)), (0.40, black().alpha(0.72)), (1.0, black().alpha(0.96))]))
        .child(el().key("drag").absolute(0.0, 0.0).size(width, BAND).window_drag());
    if !wait {
        let age = first.now - first.entered;
        if w.settings.step == 4 && !reduced && age < 2.6 {
            stage = stage.child(confetti(width, height, age as f32));
        }
        return stage.child(exercise(s, w, first, cx.env().scale, width, height));
    }
    let fade = first.pressed.map_or(1.0, |at| 1.0 - ((first.now - at) / 0.15).clamp(0.0, 1.0) as f32);
    if fade <= 0.0 { return stage; }
    let mut content = col().key("intro").absolute(0.0, height * 0.82 - 31.0).w(width).items_center().gap(12.0).opacity(fade)
        .child(caps(w, true, first.pressed.is_some()));
    let recording = w.settings.records == "hotkey";
    let error = w.settings.is_error.then_some(w.settings.notice.as_str()).or(first.conflict.as_deref());
    if first.pressed.is_none() && (recording || error.is_some() || first.now >= 8.0) {
        let hint = error.unwrap_or(if recording { "Press new keys or Esc to cancel" } else { "Press them together" });
        let opacity = if recording || error.is_some() || reduced { 1.0 } else { ((first.now - 8.0) / 0.32).min(1.0) as f32 };
        let mut line = row().gap(8.0).center_y().opacity(opacity).child(text(hint.to_owned()).font(BODY).color(white().alpha(0.68)));
        if !recording {
            line = line.child(row().key("record").role("button").label("Use other keys").focusable(true).center().px(9.0).h(30.0)
                .radius(7.0).hover_fill(white().alpha(0.1)).hover_motion(HOVER, HOVER)
                .on_press(|s: &mut State, tx: &mut Tx| s.set("record", "hotkey", "", tx))
                .child(text("Use other keys").font(LABEL).color(white())));
        }
        content = content.child(line);
    }
    stage.child(content)
}

fn caps(w: &Window, large: bool, all: bool) -> El {
    let recording = w.settings.records == "hotkey";
    let hotkey = match w.settings.hotkey.as_str() {
        "alt+shift+space" => "shift+alt+space",
        other => other,
    };
    let mut keys: Vec<_> = hotkey.split('+').collect();
    let held = |key: &str| match key {
        "ctrl" => w.held.cmd || cfg!(windows) && w.held.ctrl,
        "control" => cfg!(target_os = "macos") && w.held.ctrl,
        "shift" => w.held.shift,
        "alt" => w.held.alt,
        "super" => cfg!(windows) && w.held.logo,
        _ => w.first.as_ref().is_some_and(|first| first.base_down),
    };
    if recording {
        keys = ["control", "ctrl", "shift", "alt", "super"].into_iter().filter(|k| held(k)).collect();
        keys.push("…");
    }
    let (height, pad, font) = if large { (62.0, 22.0, TextStyle::new(21.0, 500.0)) } else { (40.0, 14.0, LABEL) };
    let mut group = row().key("hotkey-caps").gap(if large { 10.0 } else { 6.0 }).center_y();
    if !recording {
        let label = if large && w.first.as_ref().is_some_and(|f| f.conflict.is_some()) {
            "Use other keys".to_owned()
        } else { format!("Press {}", keys_text(hotkey)) };
        group = group.role("button").label(label).focusable(true).on_press(if large { press } else { State::show });
    }
    group.children(keys.into_iter().map(|key| {
        let down = all || held(key);
        let edge = if down || recording { red() } else { white().alpha(0.24) };
        let fill = if down { Color::srgb(0x712e2b) } else { Color::srgb(0x252426) };
        row().key(format!("cap-{key}")).h(height).px(pad).min_w(if key == "space" { height * 2.55 } else { height })
            .radius(height * 0.19).center().border(1.0, edge).fill(fill)
            .offset(0.0, if down { 2.0 } else { 0.0 })
            .child(text(key_name(key)).font(font).color(white()))
    }))
}

const TITLE: TextStyle = TextStyle::new(34.0, 600.0).lh(42.0).tracking(-0.9);
const LINE: TextStyle = TextStyle::new(15.0, 400.0).lh(22.0);

fn exercise(s: &State, w: &Window, first: &First, scale: f32, width: f32, height: f32) -> El {
    let step = w.settings.step;
    let done = first.done();
    let offer = step == 3 && !w.is_on("plugin:letters");
    let (title, line, action) = match step {
        2 => ("Now open something", "Press the keys again and type the first letters of an app.".to_owned(), caps(w, false, false)),
        3 => {
            let key = w.line("letters-key").map_or("", |line| &line.value);
            let mut apps = w.settings.lines.iter().filter(|l| l.kind == "letter").peekable();
            let line = apps.peek().map_or_else(|| format!("Open an app, then hold {key} to see its letter."), |app| {
                format!("{key} and {} is always {}.", app.value, app.title)
            });
            let t = theme(true);
            let caps = row().gap(9.0).center_y().opacity(if offer { 0.45 } else { 1.0 }).children(apps.enumerate().map(|(i, app)| {
                let item = Row { kind: "window".into(), icon: app.icon.clone(), title: app.title.clone(), left: app.file.clone(), ..Row::default() };
                let hit = first.success.as_ref().and_then(|result| result.letter).is_some_and(|c| app.value.starts_with(c));
                let lift = first.held.map_or(0.0, |at| ease((first.now - at - i as f64 * 0.03) / 0.16));
                let dy = if first.reduced == Some(true) { 0.0 } else { -6.0 * lift };
                row().key(format!("app-{}", app.id)).label(format!("{}, {}", app.value, app.title))
                    .center_y().h(48.0).px(13.0).gap(10.0).radius(10.0).offset(0.0, dy)
                    .fill(if hit { Color::srgb(0x712e2b) } else { white().alpha(0.09 + 0.06 * lift) })
                    .border(1.0, if hit { red() } else { white().alpha(0.18) })
                    .child(picture(s, &item, scale, &t))
                    .child(text(app.value.clone()).font(TextStyle::new(17.0, 500.0)).color(white()))
            }));
            ("Hold a key, press a letter", line, caps)
        }
        _ => {
            let group = row().center_y().padding(4.0).radius(12.0).fill(white().alpha(0.07))
                .child(toggle(w, "autostart")).child(el().w(1.0).h(20.0).fill(white().alpha(0.14))).child(toggle(w, "plugin:clips"));
            ("You’re set", if w.settings.is_error { w.settings.notice.clone() } else { String::new() }, group)
        }
    };
    let (title, line) = done.map_or((title, line.as_str()), |success| (success.title.as_str(), success.line));
    let age = first.now - first.entered;
    let opacity = first.leaving.map_or(1.0, |at| (1.0 - (first.now - at) / 0.12).clamp(0.0, 1.0) as f32);
    let reveal = |item: El, delay: f64| {
        let amount = if first.reduced == Some(true) { 1.0 } else { ease((age - delay) / 0.32) };
        item.opacity(amount * opacity).offset(0.0, (1.0 - amount) * 10.0)
    };
    let text_y = height * 0.605;
    let mut body = col().key(format!("exercise-{step}")).absolute(40.0, text_y).w(width - 80.0).gap(4.0)
        .child(reveal(text(title.to_owned()).font(TITLE).color(white()).truncate(), 0.0));
    if !line.is_empty() { body = body.child(reveal(text(line.to_owned()).font(LINE).color(white().alpha(0.68)).truncate(), 0.05)); }
    let dots = row().gap(6.0).center_y().label(format!("Step {step} of 4")).children((1..=4).map(|i| {
        el().size(if i == step { 18.0 } else { 5.0 }, 5.0).radius(3.0).fill(if i == step { red() } else { white().alpha(0.25) })
    }));
    let name = if step == 4 { "Done" } else if offer { "Turn on" } else { "Continue" };
    let footer = row().absolute(40.0, height - (height * 0.11).max(56.0)).w(width - 80.0).h(40.0).center_y()
        // Its word, not its edge, stands under the title.
        .child(row().w(0.0).grow(1.0).offset(-12.0, 0.0).children((step < 4).then(|| action_button("skip", "Skip", false, finish))))
        .child(dots)
        .child(row().w(0.0).grow(1.0).gap(8.0).center_y().child(spacer())
            .children(offer.then(|| action_button("later", "Not now", false, advance)))
            .child(action_button("next", name, offer || done.is_some() || step == 4, next)));
    let top = if line.is_empty() { 56.0 } else { 78.0 };
    el().key("steps").absolute(0.0, 0.0).size(width, height)
        .child(body)
        .child(reveal(action.absolute(40.0, text_y + top + ((height - 520.0) * 0.08).clamp(0.0, 22.0)), 0.1))
        .child(reveal(footer, 0.15))
}

fn ease(t: f64) -> f32 { 1.0 - (1.0 - t.clamp(0.0, 1.0) as f32).powi(4) }

fn action_button(key: &'static str, name: &'static str, main: bool, press: fn(&mut State, &mut Tx)) -> El {
    let fill = if main { white() } else { Color::TRANSPARENT };
    row().key(key).role("button").label(name).focusable(true).center().px(if main { 23.0 } else { 12.0 }).h(40.0).radius(9.0)
        .fill(fill).hover_fill(if main { Color::srgb(0xe4dddb) } else { white().alpha(0.09) })
        .hover_motion(HOVER, HOVER).press_fill(if main { white().alpha(0.76) } else { white().alpha(0.15) })
        .on_press(press).child(text(name).font(LABEL).color(if main { black() } else { white().alpha(0.74) }))
}

fn toggle(w: &Window, id: &'static str) -> El {
    let Some(line) = w.line(id) else { return el() };
    let on = line.value == "On";
    row().key(id).role("switch").label(line.title.clone()).focusable(true).checked(on)
        .h(42.0).px(14.0).radius(9.0).center_y().gap(24.0).hover_fill(white().alpha(0.08)).hover_motion(HOVER, HOVER)
        .on_press(move |s: &mut State, tx: &mut Tx| s.set("change", id, "", tx))
        .child(text(line.title.clone()).font(LABEL).color(white()))
        .child(switch(on, &theme(true)))
}

/// A single canvas. Each piece starts at the key and follows its own arc in window coordinates.
fn confetti(width: f32, height: f32, age: f32) -> El {
    let mut shape = Shape::new();
    let mut seed = 169_u32;
    let mut sample = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed as f32 / u32::MAX as f32
    };
    for i in 0..68 {
        let t = age - 0.15 - sample() * 0.15;
        let x = width * (0.5 + (sample() - 0.5) * (0.22 + 0.54 * t));
        let y = height * (0.49 - (0.35 + sample() * 0.68) * t + 0.48 * t * t);
        let angle = sample() * std::f32::consts::TAU + (sample() - 0.5) * 10.0 * t;
        let r = 2.2 + 2.3 * sample();
        if t < 0.0 || y > height * 0.58 { continue; }
        let (sin, cos) = angle.sin_cos();
        let point = |[a, b]: [f32; 2]| [x + r * (a * cos - b * sin), y + r * (a * sin + b * cos)];
        let points = if i % 4 == 0 {
            vec![[0.0,-1.7],[0.83,0.0],[0.8,0.58],[0.46,0.94],[0.0,1.08],[-0.46,0.94],[-0.8,0.58],[-0.83,0.0]]
        } else {
            vec![[-0.56,-1.25],[0.56,-1.25],[0.56,1.25],[-0.56,1.25]]
        };
        let colour = [red(), Color::srgb(0x9b2b25), white()][i % 3];
        let fade = ((0.58 - y / height) / 0.09).clamp(0.0, 1.0);
        shape = shape.fill(points.into_iter().map(point).collect::<Vec<_>>(), colour.alpha(fade));
    }
    canvas(shape).key("confetti").absolute(0.0, 0.0).size(width, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn steps(folder: &std::path::Path, step: usize) -> Runtime<State> {
        let mut state = State::new(folder);
        state.show_settings("general", step);
        let mut rt = Runtime::new(state, super::super::view, SIZE, Env::default());
        rt.hooks.on_key_capture = Some(on_key);
        rt.frame(0.0);
        rt.frame(0.1);
        rt
    }

    fn first(rt: &mut Runtime<State>) -> &mut First {
        rt.state.settings.as_mut().unwrap().first.as_mut().unwrap()
    }

    #[test]
    #[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
    fn the_shortcut_opens_the_bar_as_soon_as_the_prompt_appears() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = steps(dir.path(), 1);
        rt.update(State::on_hotkey);
        // The text enters 700 ms before the clip ends.
        rt.update(|s, tx| s.set("step", "", "2", tx));
        assert!(first(&mut rt).falling());
        rt.update(State::on_hotkey);
        assert!(first(&mut rt).opened.is_some());
    }

    #[test]
    fn opening_the_bar_again_cancels_the_return_from_a_launch() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = steps(dir.path(), 2);
        rt.update(State::on_hotkey);
        rt.update(|s, tx| {
            s.on("apps", "code\tVisual Studio Code\tC:\\code.exe\n", tx);
            s.on("typed", "vsc", tx);
            s.on("key", "enter", tx);
        });
        assert!(first(&mut rt).success.as_ref().unwrap().due.is_some());
        rt.update(State::on_hotkey);
        assert!(first(&mut rt).success.is_none());
        assert!(first(&mut rt).opened.is_some());
        rt.state.finish_saving();
    }

    #[test]
    fn launching_from_the_bar_times_the_search_and_returns_to_the_exercise() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = steps(dir.path(), 2);
        rt.update(State::on_hotkey);
        assert!(first(&mut rt).opened.is_some());
        rt.update(|s, tx| {
            s.on("apps", "code\tVisual Studio Code\tC:\\code.exe\n", tx);
            s.on("typed", "vsc", tx);
        });
        first(&mut rt).opened = Some(Instant::now() - Duration::from_millis(1800));
        rt.update(|s, tx| { s.on("key", "enter", tx); });
        let f = first(&mut rt);
        assert!(f.done().is_none());
        f.success.as_mut().unwrap().due = Some(Instant::now());
        rt.update(|s, tx| { poll(s, 1.6, tx); });
        let f = first(&mut rt);
        let result = f.done().unwrap();
        assert_eq!(result.title, "1.8 seconds.");
        assert_eq!(result.line, "You never touched the mouse.");
        #[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
        assert!(f.film.as_ref().is_some_and(|film| film.current == Clip::Hop));
        rt.state.finish_saving();
    }

    #[test]
    fn a_decoder_that_never_delivers_a_picture_cannot_block_setup() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = steps(dir.path(), 1);
        rt.update(|s, tx| { poll(s, 0.0, tx); });
        rt.update(State::on_hotkey);
        // Simulate a decoder stuck in Loading by advancing the clock without presenting a frame.
        rt.update(|s, tx| { poll(s, 0.0, tx); });
        rt.update(|s, tx| { poll(s, 8.1, tx); });
        assert!(first(&mut rt).film.is_none());
        assert_eq!(rt.state.settings.as_ref().unwrap().settings.step, 2);
        rt.update(next);
        rt.update(|s, tx| { poll(s, 8.3, tx); });
        assert_eq!(rt.state.settings.as_ref().unwrap().settings.step, 3);
        rt.update(advance);
        rt.update(|s, tx| { poll(s, 8.5, tx); });
        assert_eq!(rt.state.settings.as_ref().unwrap().settings.step, 4);
        rt.update(State::on_hotkey);
        assert!(rt.state.settings.as_ref().unwrap().first.is_none());
        rt.state.finish_saving();
    }

    #[test]
    #[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
    fn closing_during_the_fall_releases_the_film() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = steps(dir.path(), 1);
        rt.update(State::on_hotkey);
        assert!(first(&mut rt).falling());
        rt.update(close);
        assert!(rt.state.settings.is_none());
        rt.state.finish_saving();
    }
}
