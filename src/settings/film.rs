//! The old picture covers the new surface until its decoder has delivered a frame.

use std::sync::Arc;

use rune::{El, Image, ImageCache, MediaStream, Player, PlayerState, SurfaceFit, el};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Clip { Wait, Fall, Rest, Hop }

use Clip::*;

pub(super) struct Film {
    players: [Player; 4],
    pub current: Clip,
    previous: Option<Clip>,
    warm: Option<Clip>,
    landed: Option<f64>,
    switched: Option<f64>,
}

fn player(bytes: &[u8], repeats: bool) -> Player {
    let clip = Player::video_only(MediaStream::from_bytes(Arc::from(bytes), "video/mp4", "mp4"));
    clip.set_looping(repeats);
    clip.preload();
    clip
}

impl Film {
    pub fn new(current: Clip) -> Self {
        let players = [
            player(include_bytes!("../../assets/first/wait.mp4"), true),
            player(include_bytes!("../../assets/first/fall.mp4"), false),
            player(include_bytes!("../../assets/first/rest.mp4"), true),
            player(include_bytes!("../../assets/first/hop.mp4"), false),
        ];
        players[current as usize].play();
        Self { players, current, previous: None, warm: None, landed: None, switched: None }
    }

    pub fn cut(&mut self, next: Clip) {
        if next == self.current {
            if next == Hop {
                self.players[Hop as usize].seek(0.0);
                self.players[Hop as usize].play();
                self.switched = None;
            }
            return;
        }
        let old = &self.players[self.current as usize];
        if !matches!(old.state(), PlayerState::Ended) { old.pause(); }
        // A second press can skip the fall before even its first picture arrived.
        if self.landed.is_some() { self.previous = Some(self.current); }
        if self.previous == Some(next) { self.previous = None; }
        self.current = next;
        self.switched = None;
        self.landed = None;
        if self.warm.take() != Some(next) && matches!(next, Rest | Hop) {
            self.players[next as usize].seek(0.0);
        }
        self.players[next as usize].play();
    }

    pub fn time(&self) -> f64 {
        if self.landed.is_none() { 0.0 } else { self.players[self.current as usize].time() }
    }

    pub fn tick(&mut self, now: f64) -> bool {
        if self.players.iter().any(|clip| matches!(clip.state(), PlayerState::Failed(_))) { return false; }
        // A shortcut sent to a minimized window can arrive long after its last poll.
        let switched = *self.switched.get_or_insert(now);
        let clip = &self.players[self.current as usize];
        if self.landed.is_none() && clip.presented_time().is_some() && !clip.is_seeking() {
            self.landed = Some(now);
        }
        // Media Foundation can spend three seconds waiting for the GPU alone.
        let Some(landed) = self.landed else { return now - switched < 8.0 };
        if now - landed >= 0.1 { self.previous = None; }
        if self.previous.is_none() && self.warm.is_none() {
            let next = match self.current { Wait => Fall, Rest => Hop, Fall | Hop => Rest };
            let ready = &self.players[next as usize];
            // Only rewind once the previous picture is no longer covering the cut.
            if matches!(next, Rest | Hop) { ready.seek(0.0); }
            ready.preload();
            self.warm = Some(next);
        }
        if matches!(self.current, Fall | Hop) {
            if matches!(clip.state(), PlayerState::Ended) {
                self.cut(Rest);
            } else if now - landed.max(switched) > clip.duration().unwrap_or(5.0) + 2.0 {
                return false;
            }
        }
        true
    }

    pub fn changing(&self) -> bool {
        self.previous.is_some() || self.landed.is_none() || matches!(self.current, Fall | Hop)
    }

    pub fn draw(&self, mut stage: El, now: f64, size: (f32, f32), still: &Image) -> El {
        let layer = |id: Clip| el().key(format!("film-{}", id as usize)).transition(rune::Transition::none()).absolute(0.0, 0.0)
            .size(size.0, size.1).video(&self.players[id as usize], SurfaceFit::Fill);
        // Windows parks an undrawn decoder after three seconds. Keep pulling its paused first
        // picture underneath the opaque playing clip, including while the user is thinking.
        if let Some(next) = self.warm { stage = stage.child(layer(next)); }
        stage = stage.child(layer(self.current));
        if let Some(old) = self.previous {
            let fade = self.landed.map_or(0.0, |at| ((now - at) / 0.1).clamp(0.0, 1.0));
            stage = stage.child(layer(old).opacity(1.0 - fade as f32));
        } else if self.landed.is_none() {
            stage = stage.child(el().key("poster").absolute(0.0, 0.0).size(size.0, size.1)
                .pixels_fit(still.pixels(), SurfaceFit::Fill));
        }
        stage
    }
}

pub(super) fn stills() -> [Image; 2] {
    let cache = ImageCache::new(Arc::new(|| {}));
    [cache.load(&include_bytes!("../../assets/first/wait.jpg")[..]), cache.load(&include_bytes!("../../assets/first/rest.jpg")[..])]
}
