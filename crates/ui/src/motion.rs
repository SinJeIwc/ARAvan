//! How much moves in the window.

use gpui_kit::App;
use serde::{Deserialize, Serialize};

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
