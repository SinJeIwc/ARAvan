//! How loud somebody seems to be. The numbers from the program jump, and the
//! ring around a face must not.

/// How fast it follows a voice up and down, in shares of the way in a second.
const RISE: f32 = 22.;
const FALL: f32 = 7.;
/// Nobody sees anything quieter.
const NOTHING: f32 = 0.005;

#[derive(Default)]
pub struct Meter {
    aim: f32,
    value: f32,
}

impl Meter {
    pub fn hear(&mut self, loudness: f32) {
        self.aim = loudness.clamp(0., 1.);
    }

    pub fn step(&mut self, seconds: f32) {
        let speed = if self.aim > self.value { RISE } else { FALL };
        self.value += (self.aim - self.value) * (1. - (-speed * seconds).exp());
        if self.aim == 0. && self.value < NOTHING {
            self.value = 0.;
        }
    }

    pub fn arrive(&mut self) {
        self.value = self.aim;
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn is_quiet(&self) -> bool {
        self.aim == 0. && self.value == 0.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_rises_fast_and_falls_slowly() {
        const FRAME: f32 = 1. / 30.;
        let frames = |meter: &mut Meter, done: fn(f32) -> bool| {
            let mut frames = 0;
            while !done(meter.value()) {
                meter.step(FRAME);
                frames += 1;
                assert!(frames < 100);
            }
            frames
        };
        let mut meter = Meter::default();
        assert!(meter.is_quiet());
        meter.hear(1.);
        assert!(!meter.is_quiet());
        let up = frames(&mut meter, |value| value > 0.9);
        meter.hear(0.);
        let down = frames(&mut meter, |value| value < 0.1);
        assert!(up <= 4 && down >= 2 * up, "{up} {down}");
        frames(&mut meter, |value| value == 0.);
        assert!(meter.is_quiet());
        meter.hear(7.);
        meter.arrive();
        assert_eq!(meter.value(), 1.);
    }
}
