//! Who is being greeted at the moment, and where.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use aravan_protocol::{DeviceId, UserId};
use gpui_kit::{App, Bounds, Hsla, Pixels, Window};

use super::{Entrance, Guise, Layer, entrance};
use crate::look;
use crate::motion::Motion;

/// Whoever enters a room is greeted, but not after every lost line.
const PAUSE: Duration = Duration::from_secs(60);
/// The tile comes first.
const LATE: Duration = Duration::from_millis(430);
/// More of them at once are only noise.
const MOST: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arena {
    Tile(DeviceId),
    /// The person tries it on themselves.
    Card,
}

#[derive(Default)]
pub struct Plays {
    plays: Vec<Play>,
    /// In which view it is, where, and how round its corners are.
    arenas: Vec<(Layer, Arena, Bounds<Pixels>, Pixels)>,
    greeted: HashMap<UserId, Instant>,
    /// No two of them look the same.
    seed: u16,
}

struct Play {
    entrance: Entrance,
    colours: [Hsla; 2],
    arena: Arena,
    since: Instant,
    seed: u16,
}

impl Plays {
    /// This view is being drawn anew.
    pub fn begin(&mut self, layer: Layer) {
        self.arenas.retain(|(of, ..)| *of != layer);
    }

    pub fn place(&mut self, layer: Layer, arena: Arena, bounds: Bounds<Pixels>, round: Pixels) {
        self.arenas.push((layer, arena, bounds, round));
    }

    /// Greets a friend who enters.
    pub fn greet(&mut self, who: UserId, arena: Arena, guise: &Guise, cx: &App) {
        let now = cx.background_executor().now();
        self.greeted.retain(|_, since| now - *since < PAUSE);
        if !self.greeted.contains_key(&who) && self.start(guise, arena, now + LATE, cx) {
            self.greeted.insert(who, now);
        }
    }

    /// The person wants to see how friends will see them.
    pub fn rehearse(&mut self, guise: &Guise, late: Duration, cx: &App) {
        self.plays.retain(|play| play.arena != Arena::Card);
        let since = cx.background_executor().now() + late;
        self.start(guise, Arena::Card, since, cx);
    }

    fn start(&mut self, guise: &Guise, arena: Arena, since: Instant, cx: &App) -> bool {
        let lively = look::taste(cx).motion.allowed(cx) == Motion::All;
        let is_full = self.is_playing(cx) && self.plays.len() >= MOST;
        if !lively || is_full || guise.entrance == Entrance::Quiet {
            return false;
        }
        self.seed = self.seed.wrapping_add(17);
        self.plays.push(Play {
            entrance: guise.entrance,
            colours: guise.colours,
            arena,
            since,
            seed: self.seed,
        });
        true
    }

    /// As long as it is so, every frame should be painted.
    pub fn is_playing(&mut self, cx: &App) -> bool {
        let now = cx.background_executor().now();
        self.plays.retain(|play| {
            let passed = now.saturating_duration_since(play.since);
            passed.as_secs_f32() < entrance::LENGTH
        });
        !self.plays.is_empty()
    }

    pub fn paint(&self, layers: &[Layer], window: &mut Window, cx: &App) {
        let now = cx.background_executor().now();
        for play in &self.plays {
            let mut arenas = self.arenas.iter();
            let arena =
                arenas.find(|(layer, arena, ..)| layers.contains(layer) && *arena == play.arena);
            let passed = now.checked_duration_since(play.since);
            if let (Some((.., place, round)), Some(passed)) = (arena, passed) {
                entrance::paint(
                    play.entrance,
                    play.colours,
                    play.seed,
                    passed.as_secs_f32(),
                    (*place, *round),
                    window,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use aravan_protocol::Look;
    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn no_more_than_three_at_once(cx: &mut TestAppContext) {
        cx.update(look::init);
        let look = Look {
            entrance: Entrance::Bolt.number(),
            ..Look::default()
        };
        let mut plays = Plays::default();
        cx.update(|cx| {
            for n in 0..5 {
                let (who, arena) = (UserId([n; 32]), Arena::Tile(DeviceId([n; 32])));
                plays.greet(who, arena, &Guise::new(who, Some(&look)), cx);
            }
            assert!(plays.is_playing(cx) && plays.plays.len() == MOST);
        });
        cx.executor().advance_clock(Duration::from_millis(3100));
        cx.update(|cx| assert!(!plays.is_playing(cx)));
    }

    #[gpui_kit::test]
    fn next_try_replaces_the_one_before(cx: &mut TestAppContext) {
        cx.update(look::init);
        let look = Look {
            entrance: Entrance::Salute.number(),
            ..Look::default()
        };
        let guise = Guise::new(UserId([1; 32]), Some(&look));
        let mut plays = Plays::default();
        cx.update(|cx| {
            for _ in 0..5 {
                plays.rehearse(&guise, LATE, cx);
            }
            assert_eq!(plays.plays.len(), 1);
        });
    }
}
