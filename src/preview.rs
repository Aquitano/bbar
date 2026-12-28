//! What stands beside the list: the whole text or image of the chosen row, and what is known about it.

use rune::{El, ScrollSpec, SurfaceFit, col, el, row, spacer, text};

use crate::core::Preview;
use crate::state::{PREVIEW, State};
use crate::theme::*;

pub fn preview(s: &State, shown: &Preview, t: &Theme) -> El {
    let body = if shown.kind == "image" {
        let picture = el().w_full().h_full().radius(6.0);
        el().w_full().h_full().padding(PAD * 2.0).child(match s.picture() {
            Some(image) => picture.pixels_fit(image.pixels(), SurfaceFit::Fit),
            None => picture,
        })
    } else {
        // The key starts another text at its top.
        col()
            .key(format!("{PREVIEW}-{}", s.model.selected))
            .w_full()
            .h_full()
            .scroll(ScrollSpec::default())
            .child(text(shown.body.clone()).font(BODY).color(t.text).wrap_anywhere().padding(PAD * 2.0))
    };
    let facts = shown.facts.iter().map(|(name, value)| {
        row()
            .h(28.0)
            .gap(GAP)
            .center_y()
            .child(text(name.clone()).font(SMALL).color(t.weak))
            .child(spacer())
            .child(text(value.clone()).font(SMALL).color(t.text).truncate())
    });
    col()
        .grow(1.0)
        .w(0.0)
        .h_full()
        .child(el().w_full().grow(1.0).min_h(0.0).child(body))
        .child(el().w_full().h(1.0).fill(t.line))
        .child(col().w_full().px(PAD * 2.0).py(6.0).children(facts))
}
