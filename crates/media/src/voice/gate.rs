use super::{TICK, Tick};

/// Lets the voice through and keeps back what is quieter, like the keyboard.
pub struct Gate {
    /// For so many ticks it stays open, whatever comes.
    left: u32,
    is_open: bool,
}

/// A third of a second: words end quietly, and there are pauses in them.
const AFTER_THE_VOICE: u32 = 33;

impl Default for Gate {
    fn default() -> Gate {
        Gate {
            left: 0,
            is_open: true,
        }
    }
}

impl Gate {
    pub fn pass(&mut self, tick: &mut Tick, is_loud: bool) {
        self.left = match is_loud {
            true => AFTER_THE_VOICE,
            false => self.left.saturating_sub(1),
        };
        let was_open = std::mem::replace(&mut self.is_open, self.left > 0);
        if was_open && self.is_open {
            return;
        }
        // Not at once, that clicks.
        let (from, to) = (f32::from(was_open), f32::from(self.is_open));
        for (i, pair) in tick.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let much = from + (to - from) * i as f32 / TICK as f32;
            *pair = pair.map(|sample| sample * much);
        }
    }
}
