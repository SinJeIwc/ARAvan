//! How much moves in the window, and how.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

use gpui_kit::base::{Spring, TransitionId, spring};
use gpui_kit::{App, SpringConfig, SpringState, Window};
use serde::{Deserialize, Serialize};

use crate::look;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Motion {
    #[default]
    All,
    Calm,
    Still,
}

impl Motion {
    /// The system knows better: people turn animations off for a reason.
    pub fn allowed(self, cx: &App) -> Motion {
        match cx.reduce_motion() {
            true => Motion::Still,
            false => self,
        }
    }

    /// How fast the caravan walks, next to its usual pace.
    pub(crate) fn pace(self) -> f32 {
        match self {
            Motion::All => 1.,
            Motion::Calm => 0.3,
            Motion::Still => 0.,
        }
    }
}

/// Goes to where it has to be with a little swing. If it is sent elsewhere on
/// the way, it turns without stopping.
pub(crate) fn slide(
    id: impl Into<TransitionId>,
    to: f32,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let swing = Spring::new(Duration::from_millis(340)).with_damping(0.7);
    spring(id, to, swing, window, cx)
}

/// Where a spring let go at 0 is after so many seconds on its way to 1.
pub(crate) fn sprung(spring: SpringConfig, seconds: f32) -> f32 {
    let start = SpringState {
        position: 0.,
        velocity: 0.,
    };
    spring.step(start, 1., seconds).position
}

/// What has just happened in a view and is still seen moving.
pub(crate) struct Moments<K> {
    since: HashMap<K, Instant>,
}

/// Any of our springs has come to rest by then.
const MOMENT: Duration = Duration::from_secs(1);
/// After a long break everything comes at once, and nobody can follow that.
const MOST: usize = 6;

impl<K> Default for Moments<K> {
    fn default() -> Self {
        let since = HashMap::new();
        Moments { since }
    }
}

impl<K: Eq + Hash> Moments<K> {
    pub fn begin(&mut self, what: K, cx: &App) {
        let still = look::taste(cx).motion.allowed(cx) == Motion::Still;
        if !still && self.since.len() < MOST {
            self.since.insert(what, cx.background_executor().now());
        }
    }

    /// How many seconds ago it was, if it is not over yet.
    pub fn since(&self, what: &K, cx: &App) -> Option<f32> {
        let since = cx.background_executor().now() - *self.since.get(what)?;
        (since < MOMENT).then_some(since.as_secs_f32())
    }

    /// To be called whenever the view is drawn. Asks for the next frame while
    /// there is something to show.
    pub fn go_on(&mut self, window: &mut Window, cx: &App) {
        let now = cx.background_executor().now();
        self.since.retain(|_, since| now - *since < MOMENT);
        if !self.since.is_empty() {
            window.request_animation_frame();
        }
    }
}
