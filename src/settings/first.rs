//! The first shortcut belongs to the film. The next one opens the real launcher.

use std::time::Duration;

use rune::{Curve, Image, SurfaceFit};

use super::*;
use super::film::{Clip, Film};

fn white() -> Color { Color::srgb(0xf6f1ef) }
fn red() -> Color { Color::srgb(0xe5534b) }
fn black() -> Color { Color::srgb(0x0d0c0e) }
const HOVER: Curve = Curve::ease_in_out(0.12);

pub(crate) struct First {
    now: f64,
    epoch: Option<f64>,
    pressed: Option<f64>,
    film: Option<Film>,
    stills: [Image; 2],
    reduced: Option<bool>,
}

impl First {
    pub fn new() -> Self {
        Self { now: 0.0, epoch: None, pressed: None, film: None, stills: film::stills(), reduced: None }
    }

    pub(crate) fn falling(&self) -> bool { self.film.as_ref().is_some_and(|f| f.current == Clip::Fall) }

    fn start(&mut self, step: usize, reduced: bool) {
        self.reduced = Some(reduced);
        self.film = (!reduced).then(|| Film::new(if step == 1 { Clip::Wait } else { Clip::Rest }, self.now));
    }
}

pub(crate) fn press(s: &mut State, tx: &mut Tx) {
    tx.instant();
    let Some(w) = &mut s.settings else { return };
    let Some(first) = &mut w.first else { return };
    if first.falling() {
        if let Some(film) = &mut first.film { film.cut(Clip::Rest, first.now); }
    } else if w.settings.step == 1 && let Some(film) = &mut first.film {
        first.pressed = Some(first.now);
        film.cut(Clip::Fall, first.now);
        tx.request_urgent_frame();
        return;
    }
    s.set("step", "", "2", tx);
}

pub(super) fn poll(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    let Some(w) = &mut s.settings else { return false };
    let Some(first) = &mut w.first else { return false };
    tx.instant();
    let before = first.now;
    first.now = t - *first.epoch.get_or_insert(t);
    if let Some(film) = &mut first.film && !film.tick(first.now) { first.film = None; }
    if w.settings.step == 1 && first.pressed.is_some() && (!first.falling() || first.film.as_ref().is_some_and(|f| f.time() >= 4.3)) {
        s.set("step", "", "2", tx);
        return true;
    }
    let animating = first.film.as_ref().is_some_and(Film::changing)
        || first.now < 2.0 && first.stills.iter().any(|i| !i.is_ready())
        || w.settings.step == 1 && (8.0..8.32).contains(&first.now);
    if animating {
        tx.wake_after(Duration::ZERO);
    } else if w.settings.step == 1 && first.now < 8.0 {
        tx.wake_after(Duration::from_secs_f64(8.0 - first.now));
    }
    animating || w.settings.step == 1 && before < 8.32 && first.now >= 8.32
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
        stage = film.draw(stage, first.now, (width, height));
    }
    stage = stage.child(el().key("ground").absolute(0.0, height * 0.48).size(width, height * 0.52)
        .linear_gradient(std::f32::consts::PI, [(0.0, black().alpha(0.0)), (0.44, black().alpha(0.78)), (1.0, black())]))
        .child(el().key("drag").absolute(0.0, 0.0).size(width, BAND).window_drag());
    if !wait { return stage.child(first_steps(s, w, cx.env().scale, &theme(true))); }
    let fade = first.pressed.map_or(1.0, |at| 1.0 - ((first.now - at) / 0.15).clamp(0.0, 1.0) as f32);
    if fade <= 0.0 { return stage; }
    let mut content = col().key("intro").absolute(0.0, height * 0.82 - 31.0).w(width).items_center().gap(12.0).opacity(fade)
        .child(caps(w, true, first.pressed.is_some()));
    let recording = w.settings.records == "hotkey";
    if first.pressed.is_none() && (recording || w.settings.is_error || first.now >= 8.0) {
        let hint = if w.settings.is_error { &w.settings.notice } else if recording { "Press new keys or Esc to cancel" } else { "Press them together" };
        let opacity = if recording || w.settings.is_error || reduced { 1.0 } else { ((first.now - 8.0) / 0.32).min(1.0) as f32 };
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
        "shift" => w.held.shift,
        "alt" => w.held.alt,
        "super" => w.held.logo,
        _ => false,
    };
    if recording {
        keys = ["ctrl", "shift", "alt", "super"].into_iter().filter(|k| held(k)).collect();
        keys.push("…");
    }
    let (height, pad, font) = if large { (62.0, 22.0, TextStyle::new(21.0, 500.0)) } else { (40.0, 14.0, LABEL) };
    let mut group = row().key("hotkey-caps").gap(if large { 10.0 } else { 6.0 }).center_y();
    if !recording {
        group = group.role("button").label(format!("Press {}", keys_text(hotkey))).focusable(true).on_press(press);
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
