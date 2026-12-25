use aravan_media::voice::{RATE, SILENCE, Tick};

/// Sounds like speech to a computer: a low voice with overtones that rises,
/// falls and stops between the words.
pub struct Voice {
    at: usize,
    phase: f32,
    pitch: f32,
}

impl Voice {
    pub fn new(pitch: f32) -> Voice {
        Voice {
            at: 0,
            phase: 0.0,
            pitch,
        }
    }

    pub fn tick(&mut self) -> Tick {
        let mut tick = SILENCE;
        for pair in tick.as_chunks_mut::<2>().0 {
            let time = self.at as f32 / RATE as f32;
            let turn = std::f32::consts::TAU;
            let pitch = self.pitch * (1.0 + 0.15 * (turn * 0.7 * time).sin());
            self.phase = (self.phase + pitch / RATE as f32) % 1.0;
            let overtones = (1..20).map(|n| (turn * self.phase * n as f32).sin() / n as f32);
            let syllable = (turn * 1.5 * time).sin().max(0.0);
            pair.fill(overtones.sum::<f32>() * syllable * 0.2);
            self.at += 1;
        }
        tick
    }
}
