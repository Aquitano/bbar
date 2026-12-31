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
    landed: Option<f64>,
    switched: f64,
}

fn player(bytes: &[u8], repeats: bool) -> Player {
    let clip = Player::video_only(MediaStream::from_bytes(Arc::from(bytes), "video/mp4", "mp4"));
    clip.set_looping(repeats);
    clip.preload();
    clip
}

impl Film {
    pub fn new(current: Clip, now: f64) -> Self {
        let players = [
            player(include_bytes!("../../assets/first/wait.mp4"), true),
            player(include_bytes!("../../assets/first/fall.mp4"), false),
            player(include_bytes!("../../assets/first/rest.mp4"), true),
            player(include_bytes!("../../assets/first/hop.mp4"), false),
        ];
        players[current as usize].play();
        Self { players, current, previous: None, landed: None, switched: now }
    }

    pub fn cut(&mut self, next: Clip, now: f64) {
        if next == self.current {
            if next == Hop {
                self.players[Hop as usize].seek(0.0);
                self.switched = now;
            }
            return;
        }
        let old = &self.players[self.current as usize];
        if !matches!(old.state(), PlayerState::Ended) { old.pause(); }
        // A second press can skip the fall before even its first picture arrived.
        if self.landed.is_some() { self.previous = Some(self.current); }
        if self.previous == Some(next) { self.previous = None; }
        self.current = next;
        self.switched = now;
        self.landed = None;
        self.players[next as usize].play();
    }

    pub fn time(&self) -> f64 { self.players[self.current as usize].time() }

    pub fn tick(&mut self, now: f64) -> bool {
        if self.players.iter().any(|clip| matches!(clip.state(), PlayerState::Failed(_))) { return false; }
        let clip = &self.players[self.current as usize];
        if self.landed.is_none() && clip.presented_time().is_some() && !clip.is_seeking() {
            self.landed = Some(now);
        }
        if self.landed.is_some_and(|at| now - at >= 0.1) { self.previous = None; }
        // Some unsupported decoders never get past Loading.
        if self.landed.is_none() && now - self.switched > 2.0 { return false; }
        if matches!(self.current, Fall | Hop) {
            if matches!(clip.state(), PlayerState::Ended) {
                self.cut(Rest, now);
            } else if now - self.switched > clip.duration().unwrap_or(5.0) + 2.0 {
                return false;
            }
        }
        true
    }

    pub fn changing(&self) -> bool {
        self.previous.is_some() || self.landed.is_none() || matches!(self.current, Fall | Hop)
    }

    pub fn draw(&self, mut stage: El, now: f64, size: (f32, f32)) -> El {
        let layer = |id: Clip| el().key(format!("film-{}", id as usize)).transition(rune::Transition::none()).absolute(0.0, 0.0)
            .size(size.0, size.1).video(&self.players[id as usize], SurfaceFit::Fill);
        // Keep the new surface fully opaque, even while covered. Rune pulls frames only as it draws.
        stage = stage.child(layer(self.current));
        if let Some(old) = self.previous {
            let fade = self.landed.map_or(0.0, |at| ((now - at) / 0.1).clamp(0.0, 1.0));
            stage = stage.child(layer(old).opacity(1.0 - fade as f32));
        }
        stage
    }
}

pub(super) fn stills() -> [Image; 2] {
    let cache = ImageCache::new(Arc::new(|| {}));
    [cache.load(&include_bytes!("../../assets/first/wait.jpg")[..]), cache.load(&include_bytes!("../../assets/first/rest.jpg")[..])]
}
