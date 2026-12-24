use super::{TICK, Tick};

/// Several people talking at once are louder than the speakers can play. The
/// tops of such waves must not be cut off, that crackles: everything becomes
/// quieter for a moment instead.
pub struct Mixer {
    gain: f32,
}

/// How much closer to the normal volume every tick gets.
const RECOVERY: f32 = 0.05;

/// The loudest that comes out, a little under the limit.
const TOP: f32 = 0.98;

impl Default for Mixer {
    fn default() -> Mixer {
        Mixer { gain: 1.0 }
    }
}

impl Mixer {
    /// Takes the sum of all voices.
    pub fn finish(&mut self, sum: &mut Tick) {
        let peak = sum
            .iter()
            .fold(0.0, |peak: f32, sample| peak.max(sample.abs()));
        let allowed = if peak > TOP { TOP / peak } else { 1.0 };
        let before = self.gain;
        self.gain = allowed.min(before + (1.0 - before) * RECOVERY);
        if self.gain == 1.0 && before == 1.0 {
            return;
        }
        // Down at once, up slowly.
        let begin = before.min(allowed);
        let step = (self.gain - begin) / TICK as f32;
        for (i, pair) in sum.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let gain = begin + step * i as f32;
            *pair = pair.map(|sample| (sample * gain).clamp(-1.0, 1.0));
        }
        if self.gain > 0.9999 {
            self.gain = 1.0;
        }
    }
}
