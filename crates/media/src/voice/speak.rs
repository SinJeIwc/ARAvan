//! From the microphone to frames.

use ropus::{Application, Bitrate, Channels, Encoder, Signal};
use sonora::config::{
    AdaptiveDigital, EchoCanceller, GainController2, HighPassFilter, MaxProcessingRate,
    NoiseSuppression, Pipeline,
};
use sonora::{AudioProcessing, Config, StreamConfig};

use super::gate::Gate;
use super::{Frame, Mixer, RATE, SILENCE, TICK, Tick, loudness, strength};

/// What the microphone is for right now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality {
    Speech,
    /// Left and right are kept apart, and nothing is taken for noise.
    Music,
}

/// How to clean the sound. None of it is done to music.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Settings {
    /// Remove what the speakers play.
    pub echo: bool,
    /// Remove the hum of the computer and the like.
    pub noise: bool,
    /// Make quiet people louder.
    pub gain: bool,
    pub quality: Quality,
    /// How loud to send it, in percent. For music too.
    pub volume: u32,
    /// What is quieter than this is not sent. In percent of [`strength`].
    pub threshold: u32,
}

impl Settings {
    /// For showing a game or a song.
    pub fn music() -> Settings {
        Settings {
            quality: Quality::Music,
            ..Settings::default()
        }
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            echo: true,
            noise: true,
            gain: true,
            quality: Quality::Speech,
            volume: 100,
            threshold: 0,
        }
    }
}

const SPEECH_BITS: u32 = 96_000;
const MUSIC_BITS: u32 = 256_000;

/// Quieter than this, in the units of a sample, there is only the hiss of the
/// microphone.
const HISS: f32 = 0.002;

/// Silence is sent for this many ticks, so that quiet ends of words are heard.
const SILENT_AFTER: u32 = 50;

pub struct Speaker {
    /// `None` if there is nothing to do.
    cleaner: Option<Box<AudioProcessing>>,
    /// Keeps the tops of the waves when the person wants to be louder.
    top: Mixer,
    gate: Gate,
    level: f32,
    encoder: Encoder,
    settings: Settings,
    /// Sound for the next frame.
    waiting: Vec<f32>,
    /// Where the next tick begins, in samples.
    at: u32,
    number: u32,
    silent_ticks: u32,
    /// After the cleaning.
    last: Tick,
    /// A sound of our own to send along with the voice in the next frame.
    along: Tick,
}

impl Speaker {
    pub fn new(settings: Settings) -> Speaker {
        Speaker {
            cleaner: cleaner(&settings).map(Box::new),
            top: Mixer::default(),
            gate: Gate::default(),
            level: 0.0,
            encoder: encoder(settings.quality),
            settings,
            waiting: vec![],
            at: 0,
            number: 0,
            silent_ticks: 0,
            last: SILENCE,
            along: SILENCE,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// For the listeners it is still the same voice.
    pub fn change(&mut self, settings: Settings) {
        // A new cleaner has to get used to the room again.
        let is_same = settings.cleaning() == self.settings.cleaning();
        if !is_same || settings.quality != self.settings.quality {
            self.cleaner = cleaner(&settings).map(Box::new);
        }
        if settings.quality != self.settings.quality {
            self.waiting.clear();
            self.encoder = encoder(settings.quality);
        }
        self.settings = settings;
    }

    /// What the speakers of this computer are going to play. Without it the
    /// echo cannot be told from the voice.
    pub fn played(&mut self, tick: &Tick) {
        if let Some(cleaner) = &mut self.cleaner {
            let sound = to_mono(tick);
            let mut unused = [0.0; TICK];
            let done = cleaner.process_render_f32(&[&sound], &mut [&mut unused]);
            debug_assert!(done.is_ok(), "{done:?}");
        }
    }

    /// Takes a tick from the microphone. Not every tick makes a frame, and
    /// silence makes none.
    pub fn say(&mut self, tick: &Tick) -> Option<Frame> {
        self.clean(tick);
        self.weigh();
        self.send()
    }

    /// The same when nobody should hear it. The echo is still followed.
    pub fn say_nothing(&mut self, tick: &Tick) -> Option<Frame> {
        self.clean(tick);
        self.last = SILENCE;
        self.level = 0.0;
        self.send()
    }

    /// A sound to put on top of the voice in the next frame, already as the
    /// friends should hear it. It is added after the cleaning, because the
    /// cleaner takes music for noise and throws it away.
    pub fn play_along(&mut self, along: Tick) {
        self.along = along;
    }

    fn send(&mut self) -> Option<Frame> {
        let along = std::mem::replace(&mut self.along, SILENCE);
        for (last, along) in self.last.iter_mut().zip(along) {
            *last = (*last + along).clamp(-1.0, 1.0);
        }
        let begin = self.at.wrapping_sub(self.waiting_ticks() * TICK as u32);
        self.at = self.at.wrapping_add(TICK as u32);
        let is_silent = self.last.iter().all(|sample| sample.abs() < HISS);
        self.silent_ticks = if is_silent {
            self.silent_ticks.saturating_add(1)
        } else {
            0
        };
        match self.settings.quality {
            Quality::Speech => {
                let pairs = self.last.as_chunks::<2>().0.iter();
                self.waiting.extend(pairs.map(|pair| pair[0]));
                if self.waiting_ticks() < 2 {
                    return None;
                }
            }
            // Longer ones would not fit into a datagram.
            Quality::Music => self.waiting.extend(self.last),
        }
        // Opus can find silence itself, but it takes whistling and music for
        // noise and throws them away.
        if self.silent_ticks > SILENT_AFTER {
            self.waiting.clear();
            return None;
        }
        let mut sound = vec![0; MAX_FRAME_BYTES];
        let len = self.encoder.encode_float(&self.waiting, &mut sound);
        self.waiting.clear();
        // There is nothing to say to the person about one bad frame.
        sound.truncate(len.ok()?);
        self.number = self.number.wrapping_add(1);
        Some(Frame {
            number: self.number,
            at: begin,
            sound,
        })
    }

    /// How strong the voice is, also when it is too quiet to be sent.
    pub fn level(&self) -> f32 {
        self.level
    }

    /// The last tick, the way friends hear it.
    pub fn said(&self) -> &Tick {
        &self.last
    }

    fn waiting_ticks(&self) -> u32 {
        match self.settings.quality {
            Quality::Speech => (self.waiting.len() / TICK) as u32,
            Quality::Music => 0,
        }
    }

    /// Makes it as loud as the person wants, and silent if it is no voice.
    fn weigh(&mut self) {
        // After the cleaning, or that would make it as loud as before.
        if self.settings.volume != 100 {
            let volume = self.settings.volume as f32 / 100.0;
            self.last = self.last.map(|sample| sample * volume);
            self.top.finish(&mut self.last);
        }
        self.level = strength(loudness(&self.last));
        if self.settings.quality == Quality::Speech {
            let is_loud = self.level * 100.0 >= self.settings.threshold as f32;
            self.gate.pass(&mut self.last, is_loud);
        }
    }

    fn clean(&mut self, tick: &Tick) {
        if self.settings.quality == Quality::Music {
            self.last = *tick;
            return;
        }
        let sound = to_mono(tick);
        let mut clean = sound;
        if let Some(cleaner) = &mut self.cleaner {
            let done = cleaner.process_capture_f32(&[&sound], &mut [&mut clean]);
            debug_assert!(done.is_ok(), "{done:?}");
        }
        let pairs = self.last.as_chunks_mut::<2>().0.iter_mut();
        pairs
            .zip(clean)
            .for_each(|(pair, sample)| pair.fill(sample));
    }
}

impl Settings {
    fn cleaning(&self) -> [bool; 3] {
        [self.echo, self.noise, self.gain]
    }
}

/// Opus never makes a longer frame.
const MAX_FRAME_BYTES: usize = 1275;

fn encoder(quality: Quality) -> Encoder {
    let (channels, application, signal, bits) = match quality {
        Quality::Speech => (
            Channels::Mono,
            Application::Voip,
            Signal::Voice,
            SPEECH_BITS,
        ),
        Quality::Music => (
            Channels::Stereo,
            Application::Audio,
            Signal::Auto,
            MUSIC_BITS,
        ),
    };
    let encoder = Encoder::builder(RATE as u32, channels, application)
        .signal(signal)
        .bitrate(Bitrate::Bits(bits))
        .build();
    encoder.expect("these settings are good on every computer")
}

fn cleaner(settings: &Settings) -> Option<AudioProcessing> {
    let Settings {
        echo, noise, gain, ..
    } = *settings;
    if settings.quality == Quality::Music || !(echo || noise || gain) {
        return None;
    }
    let config = Config {
        pipeline: Pipeline {
            maximum_internal_processing_rate: MaxProcessingRate::Rate48kHz,
            ..Pipeline::default()
        },
        high_pass_filter: Some(HighPassFilter::default()),
        echo_canceller: echo.then(EchoCanceller::default),
        noise_suppression: noise.then(NoiseSuppression::default),
        gain_controller2: gain.then(|| GainController2 {
            adaptive_digital: Some(AdaptiveDigital::default()),
            ..GainController2::default()
        }),
        ..Config::default()
    };
    let sound = StreamConfig::new(RATE as u32, 1);
    let builder = AudioProcessing::builder().config(config);
    Some(builder.capture_config(sound).render_config(sound).build())
}

/// Many microphones only speak on one side.
fn to_mono(tick: &Tick) -> [f32; TICK] {
    let pairs = tick.as_chunks::<2>().0;
    std::array::from_fn(|i| (pairs[i][0] + pairs[i][1]) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Music is not cleaned at all, so what goes in is what comes out and the
    /// tests have nothing to guess.
    fn speaker() -> Speaker {
        Speaker::new(Settings::music())
    }

    fn tick(loud: f32) -> Tick {
        let mut tick = SILENCE;
        tick[0] = loud;
        tick
    }

    #[test]
    fn a_sound_played_along_goes_out_with_a_shut_microphone() {
        let mut speaker = speaker();
        speaker.play_along(tick(0.5));
        speaker.say_nothing(&SILENCE);
        assert_eq!(speaker.said()[0], 0.5, "pressing the button is saying it");
    }

    #[test]
    fn it_is_sent_once_and_the_next_tick_is_its_own() {
        let mut speaker = speaker();
        speaker.play_along(tick(0.5));
        speaker.say_nothing(&SILENCE);
        speaker.say_nothing(&SILENCE);
        assert_eq!(speaker.said()[0], 0.0);
    }

    #[test]
    fn a_sound_is_added_on_top_of_the_voice() {
        let mut speaker = speaker();
        speaker.play_along(tick(0.25));
        speaker.say(&tick(0.25));
        assert_eq!(speaker.said()[0], 0.5);
    }

    #[test]
    fn a_loud_sound_over_a_loud_voice_does_not_tear() {
        let mut speaker = speaker();
        speaker.play_along(tick(0.9));
        speaker.say(&tick(0.9));
        assert_eq!(speaker.said()[0], 1.0, "as loud as it goes, and no louder");
    }

    #[test]
    fn a_sound_is_not_taken_for_silence_and_thrown_away() {
        let mut speaker = speaker();
        for _ in 0..SILENT_AFTER + 10 {
            speaker.say_nothing(&SILENCE);
        }
        speaker.play_along(tick(0.5));
        assert!(
            speaker.say_nothing(&SILENCE).is_some(),
            "after a long silence a sound still gets out"
        );
    }
}
