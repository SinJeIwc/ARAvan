//! What friends hear, with a network that loses and delays.

mod common;

use std::collections::VecDeque;

use aravan_media::voice::{
    Frame, Listener, Mixer, Quality, RATE, SILENCE, Settings, Speaker, Tick, loudness, strength,
};
use common::Voice;
use proptest::prelude::*;

const TICKS_PER_SECOND: usize = 100;

/// The same numbers every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn plain() -> Settings {
    Settings {
        echo: false,
        noise: false,
        gain: false,
        ..Settings::default()
    }
}

fn power(sound: &[Tick]) -> f32 {
    let sum: f32 = sound.iter().flatten().map(|sample| sample * sample).sum();
    sum / (sound.len() * SILENCE.len()) as f32
}

fn decibels(sound: &[Tick], than: &[Tick]) -> f32 {
    10.0 * (power(sound) / power(than).max(1e-12)).log10()
}

/// How many ticks later the same sound is heard, by how loud it is.
fn delay(said: &[Tick], heard: &[Tick]) -> usize {
    let shape = |sound: &[Tick]| sound.iter().map(loudness).collect::<Vec<_>>();
    let (said, heard) = (shape(said), shape(heard));
    let differ = |shift: &usize| {
        let pairs = said.iter().zip(&heard[*shift..]);
        let count = said.len().min(heard.len() - shift);
        let sum: f32 = pairs.map(|(a, b)| (a - b).abs()).sum();
        (sum / count as f32 * 1e6) as u64
    };
    (0..60).min_by_key(differ).unwrap()
}

#[test]
fn voice_comes_through() {
    let mut speaker = Speaker::new(plain());
    let mut listener = Listener::new();
    let mut voice = Voice::new(130.0);
    let (mut said, mut heard) = (vec![], vec![]);
    let mut bytes = 0;
    for _ in 0..5 * TICKS_PER_SECOND {
        let tick = voice.tick();
        said.push(tick);
        if let Some(frame) = speaker.say(&tick) {
            bytes += frame.sound.len();
            listener.take(&frame);
        }
        heard.push(listener.hear());
    }
    let late = delay(&said, &heard);
    assert!(late <= 8, "{late} ticks late");
    let change = decibels(&heard[100..], &said[100..]);
    assert!(change.abs() < 2.0, "{change} dB");
    let kilobits = bytes * 8 / 5 / 1000;
    assert!((40..130).contains(&kilobits), "{kilobits} kbit/s");
}

#[test]
fn lost_and_late_frames_leave_no_holes() {
    let mut speaker = Speaker::new(plain());
    let mut listener = Listener::new();
    let mut dice = Dice(3);
    let mut way: VecDeque<(usize, Frame)> = VecDeque::new();
    // One long sound, so that every hole can be heard.
    let mut heard = vec![];
    for now in 0..10 * TICKS_PER_SECOND {
        let mut tick = SILENCE;
        for (i, pair) in tick.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let time = (now * RATE / TICKS_PER_SECOND + i) as f32 / RATE as f32;
            pair.fill((std::f32::consts::TAU * 220.0 * time).sin() * 0.3);
        }
        if let Some(frame) = speaker.say(&tick)
            && dice.roll() > 0.05
        {
            way.push_back((now + 2 + (dice.roll() * 5.0) as usize, frame));
        }
        way.retain(|(when, frame)| {
            if *when <= now {
                listener.take(frame);
            }
            *when > now
        });
        heard.push(listener.hear());
    }
    let holes = heard[200..].iter().filter(|tick| loudness(tick) < 0.5);
    assert!(holes.count() < 8, "too many holes");
}

/// When the network loses much, every frame is sent twice.
#[test]
fn frame_that_comes_again_fills_the_hole() {
    let mut speaker = Speaker::new(plain());
    let (mut once, mut twice) = (Listener::new(), Listener::new());
    let mut dice = Dice(5);
    let mut last: Option<Frame> = None;
    let mut voice = Voice::new(150.0);
    for _ in 0..20 * TICKS_PER_SECOND {
        if let Some(frame) = speaker.say(&voice.tick()) {
            if dice.roll() > 0.3 {
                once.take(&frame);
                twice.take(&frame);
                last.iter().for_each(|last| twice.take(last));
            }
            last = Some(frame);
        }
        once.hear();
        twice.hear();
    }
    let (once, twice) = (once.drawn(), twice.drawn());
    assert!((0.2..0.4).contains(&once), "{once}");
    assert!(twice < once / 2.0, "{twice} of {once}");
}

#[test]
fn silence_is_free() {
    let mut speaker = Speaker::new(plain());
    let mut listener = Listener::new();
    let mut voice = Voice::new(200.0);
    for _ in 0..TICKS_PER_SECOND {
        speaker
            .say(&voice.tick())
            .iter()
            .for_each(|frame| listener.take(frame));
        listener.hear();
    }
    let mut bytes = 0;
    for second in 0..5 {
        for _ in 0..TICKS_PER_SECOND {
            if let Some(frame) = speaker.say(&SILENCE) {
                listener.take(&frame);
                bytes += if second > 0 { frame.sound.len() } else { 0 };
            }
            let heard = listener.hear();
            assert!(second == 0 || loudness(&heard) < 0.1);
        }
    }
    assert_eq!(bytes, 0);
    // The first word after it is not lost.
    let mut first = None;
    let mut voice = Voice::new(200.0);
    for now in 0..TICKS_PER_SECOND {
        speaker
            .say(&voice.tick())
            .iter()
            .for_each(|frame| listener.take(frame));
        if loudness(&listener.hear()) > 0.5 {
            first = first.or(Some(now));
        }
    }
    assert!(first.unwrap() < 12, "{first:?} ticks late");
}

/// The microphone hears the friend from the speakers, 60 ms later.
#[test]
fn friend_does_not_hear_himself() {
    let mut speaker = Speaker::new(Settings {
        noise: false,
        gain: false,
        ..Settings::default()
    });
    let mut friend = Voice::new(210.0);
    let mut own = Voice::new(110.0);
    let mut room: VecDeque<Tick> = vec![SILENCE; 6].into();
    let mut listener = Listener::new();
    let (mut echo, mut left, mut said, mut heard) = (vec![], vec![], vec![], vec![]);
    for now in 0..20 * TICKS_PER_SECOND {
        let played = friend.tick();
        speaker.played(&played);
        room.push_back(played);
        let mut mic = room.pop_front().unwrap().map(|sample| sample * 0.4);
        if now >= 12 * TICKS_PER_SECOND {
            let tick = own.tick();
            said.push(tick);
            mic.iter_mut().zip(tick).for_each(|(mic, own)| *mic += own);
        }
        let echoed = mic;
        speaker
            .say(&mic)
            .iter()
            .for_each(|frame| listener.take(frame));
        let tick = listener.hear();
        match now / TICKS_PER_SECOND {
            6..=11 => {
                echo.push(echoed);
                left.push(tick);
            }
            13.. => heard.push(tick),
            _ => {}
        }
    }
    let removed = decibels(&left, &echo);
    assert!(removed < -25.0, "the echo is only {removed} dB quieter");
    let own = decibels(&heard, &said);
    assert!(own > -8.0, "the voice is {own} dB quieter");
}

#[test]
fn noise_becomes_quieter_and_the_voice_does_not() {
    let clean = Settings {
        echo: false,
        gain: false,
        ..Settings::default()
    };
    let mut speaker = Speaker::new(clean);
    let mut listener = Listener::new();
    let mut dice = Dice(1);
    let mut voice = Voice::new(150.0);
    let (mut noise, mut left, mut said, mut heard) = (vec![], vec![], vec![], vec![]);
    for now in 0..10 * TICKS_PER_SECOND {
        let mut tick = SILENCE;
        for pair in tick.as_chunks_mut::<2>().0 {
            pair.fill((dice.roll() - 0.5) * 0.02);
        }
        let hum = tick;
        if now >= 6 * TICKS_PER_SECOND {
            let own = voice.tick();
            tick.iter_mut().zip(own).for_each(|(all, own)| *all += own);
            said.push(own);
        }
        speaker
            .say(&tick)
            .iter()
            .for_each(|frame| listener.take(frame));
        let out = listener.hear();
        match now / TICKS_PER_SECOND {
            3..=5 => {
                noise.push(hum);
                left.push(out);
            }
            6.. => heard.push(out),
            _ => {}
        }
    }
    let removed = decibels(&left, &noise);
    assert!(removed < -10.0, "the noise is only {removed} dB quieter");
    let own = decibels(&heard, &said);
    assert!(own > -4.0, "the voice is {own} dB quieter");
}

/// A key pressed every 150 ms: a short crack that is gone before the usual
/// noise removal has learnt it.
struct Keys {
    dice: Dice,
    now: usize,
}

/// Samples in one crack.
const CRACK: usize = RATE * 3 / 1000;

impl Keys {
    fn new() -> Keys {
        Keys {
            dice: Dice(7),
            now: 0,
        }
    }

    fn tick(&mut self) -> Tick {
        let mut tick = SILENCE;
        if self.now.is_multiple_of(15) {
            for (i, pair) in tick
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .take(CRACK)
                .enumerate()
            {
                let dying = 1.0 - i as f32 / CRACK as f32;
                pair.fill((self.dice.roll() - 0.5) * dying);
            }
        }
        self.now += 1;
        tick
    }
}

/// A key is over before the noise removal has learnt it, so going deeper
/// hardly helps against keys: about a decibel, where a hum gives seven. What
/// matters is that it does not make them worse and does not eat the voice that
/// goes on between them. `docs/architecture/media.md` says what would help.
#[test]
fn keys_are_no_worse_and_the_voice_between_them_stays() {
    let settings = |strong| Settings {
        echo: false,
        gain: false,
        strong,
        ..Settings::default()
    };
    let run = |strong| {
        let mut speaker = Speaker::new(settings(strong));
        let mut keys = Keys::new();
        let mut voice = Voice::new(150.0);
        let (mut cracks, mut left, mut said, mut heard) = (vec![], vec![], vec![], vec![]);
        for now in 0..10 * TICKS_PER_SECOND {
            let mut tick = keys.tick();
            let crack = tick;
            if now >= 6 * TICKS_PER_SECOND {
                let own = voice.tick();
                tick.iter_mut().zip(own).for_each(|(all, own)| *all += own);
                said.push(own);
            }
            speaker.say(&tick);
            match now / TICKS_PER_SECOND {
                3..=5 => {
                    cracks.push(crack);
                    left.push(*speaker.said());
                }
                6.. => heard.push(*speaker.said()),
                _ => {}
            }
        }
        (decibels(&left, &cracks), decibels(&heard, &said))
    };
    let (usual, _) = run(false);
    let (strong, voice) = run(true);
    assert!(strong <= usual, "the keys: {strong} dB against {usual} dB");
    assert!(voice > -4.0, "the voice is {voice} dB quieter");
}

/// In a quiet room it has nothing to remove, and a quiet voice is the first
/// thing such a thing eats.
#[test]
fn strong_noise_removal_keeps_a_quiet_voice() {
    let settings = |strong| Settings {
        echo: false,
        gain: false,
        strong,
        ..Settings::default()
    };
    let said = |strong| {
        let mut speaker = Speaker::new(settings(strong));
        let mut voice = Voice::new(130.0);
        let ticks = (0..3 * TICKS_PER_SECOND).map(|_| {
            speaker.say(&voice.tick().map(|sample| sample * WHISPER));
            *speaker.said()
        });
        ticks.collect::<Vec<_>>()
    };
    let (usual, strong) = (said(false), said(true));
    let eaten = decibels(&strong[TICKS_PER_SECOND..], &usual[TICKS_PER_SECOND..]);
    assert!(eaten > -3.0, "the whisper is {eaten} dB quieter");
}

/// Out of silence it must not make a sound of its own.
#[test]
fn strong_noise_removal_invents_no_sound() {
    let mut speaker = Speaker::new(Settings {
        echo: false,
        gain: false,
        strong: true,
        ..Settings::default()
    });
    for _ in 0..3 * TICKS_PER_SECOND {
        speaker.say(&SILENCE);
    }
    for _ in 0..TICKS_PER_SECOND {
        speaker.say(&SILENCE);
        let loudest = speaker
            .said()
            .iter()
            .fold(0.0f32, |most, sample| most.max(sample.abs()));
        assert!(loudest < 1e-4, "{loudest} came out of silence");
    }
}

/// The hum of a room is what it is for in the first place.
#[test]
fn strong_noise_removal_presses_the_hum_deeper() {
    let removed = |strong| {
        let mut speaker = Speaker::new(Settings {
            echo: false,
            gain: false,
            strong,
            ..Settings::default()
        });
        let mut dice = Dice(1);
        let (mut hums, mut left) = (vec![], vec![]);
        for now in 0..5 * TICKS_PER_SECOND {
            let mut tick = SILENCE;
            for pair in tick.as_chunks_mut::<2>().0 {
                pair.fill((dice.roll() - 0.5) * 0.02);
            }
            speaker.say(&tick);
            if now >= 2 * TICKS_PER_SECOND {
                hums.push(tick);
                left.push(*speaker.said());
            }
        }
        decibels(&left, &hums)
    };
    let (usual, strong) = (removed(false), removed(true));
    assert!(usual < -10.0, "the hum is only {usual} dB quieter");
    assert!(
        strong < usual - 5.0,
        "the hum: {strong} dB against {usual} dB"
    );
}

/// Turning it on and off must not be a switch that does nothing.
#[test]
fn strong_noise_removal_does_nothing_when_noise_removal_is_off() {
    let settings = |strong| Settings {
        echo: false,
        noise: false,
        gain: false,
        strong,
        ..Settings::default()
    };
    let said = |strong| {
        let mut speaker = Speaker::new(settings(strong));
        let mut voice = Voice::new(130.0);
        let ticks = (0..TICKS_PER_SECOND).map(|_| {
            speaker.say(&voice.tick());
            *speaker.said()
        });
        ticks.collect::<Vec<_>>()
    };
    assert!(said(true) == said(false));
}

/// Of the usual voice.
const WHISPER: f32 = 0.12;

/// A second of a voice, as loud as asked for.
fn say(speaker: &mut Speaker, voice: &mut Voice, volume: f32) -> Vec<Tick> {
    let ticks = (0..TICKS_PER_SECOND).map(|_| {
        speaker.say(&voice.tick().map(|sample| sample * volume));
        *speaker.said()
    });
    ticks.collect()
}

#[test]
fn microphone_can_be_louder_and_quieter() {
    let said = |volume| {
        let settings = Settings { volume, ..plain() };
        say(&mut Speaker::new(settings), &mut Voice::new(130.0), 0.3)
    };
    let usual = said(100);
    let (louder, quieter) = (said(200), said(50));
    let (more, less) = (decibels(&louder, &usual), decibels(&quieter, &usual));
    assert!((more - 6.0).abs() < 0.1, "{more}");
    assert!((less + 6.0).abs() < 0.1, "{less}");
}

#[test]
fn loud_microphone_does_not_crackle() {
    let settings = Settings {
        volume: 200,
        ..Settings::music()
    };
    let said = say(&mut Speaker::new(settings), &mut Voice::new(130.0), 2.0);
    let samples = || said.iter().flatten();
    assert!(samples().any(|sample| sample.abs() > 0.9), "it is loud");
    let cut = samples().filter(|sample| sample.abs() > 0.99).count();
    assert_eq!(cut, 0, "the tops of the waves are cut off");
}

#[test]
fn quieter_than_the_threshold_is_not_heard() {
    let settings = Settings {
        threshold: 40,
        ..plain()
    };
    let mut speaker = Speaker::new(settings);
    let mut voice = Voice::new(130.0);
    let whisper = say(&mut speaker, &mut voice, WHISPER);
    let level = whisper.iter().map(|tick| strength(loudness(tick)));
    assert!(level.fold(0.0, f32::max) < 0.01);
    // The person has to see how far it is from being heard.
    let mut most: f32 = 0.0;
    for _ in 0..TICKS_PER_SECOND {
        speaker.say(&voice.tick().map(|sample| sample * WHISPER));
        most = most.max(speaker.level());
    }
    assert!(most > 0.05 && most < 0.4, "{most}");
}

/// Its end is quieter than its middle.
#[test]
fn word_is_heard_to_its_end() {
    let settings = Settings {
        threshold: 60,
        ..plain()
    };
    let said = |settings| say(&mut Speaker::new(settings), &mut Voice::new(130.0), 1.0);
    let (through, whole) = (said(settings), said(plain()));
    let is_loud = |tick: &Tick| strength(loudness(tick)) >= 0.6;
    let begins = whole.iter().position(is_loud).unwrap();
    let word = begins + 1..TICKS_PER_SECOND / 3;
    let mut rest = whole[word.clone()].iter();
    assert!(rest.any(|tick| !is_loud(tick)), "it has no quiet end");
    assert!(through[word.clone()] == whole[word]);
}

#[test]
fn threshold_leaves_music_alone() {
    let settings = Settings {
        threshold: 100,
        ..Settings::music()
    };
    let said = say(&mut Speaker::new(settings), &mut Voice::new(130.0), WHISPER);
    assert!(said.iter().map(loudness).fold(0.0, f32::max) > 0.3);
}

/// The person moves the slider while they talk.
#[test]
fn slider_does_not_interrupt_the_voice() {
    let mut speaker = Speaker::new(Settings::default());
    let mut voice = Voice::new(130.0);
    let mut frames = 0;
    for volume in 0..TICKS_PER_SECOND as u32 {
        speaker.change(Settings {
            volume: 50 + volume,
            threshold: volume / 10,
            ..Settings::default()
        });
        frames += usize::from(speaker.say(&voice.tick()).is_some());
    }
    assert!(frames >= TICKS_PER_SECOND / 2 - 1, "{frames}");
}

#[test]
fn noise_of_a_room_is_not_a_voice() {
    assert_eq!(strength(0.0), 0.0);
    assert_eq!(strength(0.3), 0.0);
    assert!(strength(0.5) > 0.3 && strength(0.5) < 0.4);
    assert_eq!(strength(1.0), 1.0);
}

#[test]
fn music_keeps_left_and_right() {
    let mut speaker = Speaker::new(Settings {
        quality: Quality::Music,
        ..Settings::default()
    });
    let mut listener = Listener::new();
    let mut left = Voice::new(300.0);
    let mut heard = vec![];
    for _ in 0..3 * TICKS_PER_SECOND {
        let mut tick = left.tick();
        for pair in tick.as_chunks_mut::<2>().0 {
            pair[1] = 0.0;
        }
        if let Some(frame) = speaker.say(&tick) {
            // Has to fit into one datagram.
            assert!(frame.sound.len() < 1_000);
            listener.take(&frame);
        }
        heard.push(listener.hear());
    }
    let side = |n: usize| {
        let samples = heard[100..].iter().flatten().skip(n).step_by(2);
        samples.map(|sample| sample * sample).sum::<f32>()
    };
    assert!(side(0) > side(1) * 100.0);
}

#[test]
fn many_loud_friends_do_not_crackle() {
    let mut mixer = Mixer::default();
    let mut voices: Vec<Voice> = (0..8)
        .map(|n| Voice::new(100.0 + n as f32 * 17.0))
        .collect();
    let mut mixed = vec![];
    for _ in 0..3 * TICKS_PER_SECOND {
        let mut sum = SILENCE;
        for voice in &mut voices {
            let tick = voice.tick();
            sum.iter_mut()
                .zip(tick)
                .for_each(|(sum, own)| *sum += own * 2.0);
        }
        mixer.finish(&mut sum);
        assert!(sum.iter().all(|sample| sample.abs() <= 1.0));
        // Cut tops of the waves are what crackles.
        let cut = sum.iter().filter(|sample| sample.abs() >= 1.0).count();
        assert!(cut < 24, "{cut} samples are cut");
        mixed.push(sum);
    }
    assert!(loudness(&mixed[150]) > 0.5);
    let mut quiet = [0.1; SILENCE.len()];
    for _ in 0..3 * TICKS_PER_SECOND {
        quiet = [0.1; SILENCE.len()];
        mixer.finish(&mut quiet);
    }
    assert!(quiet.iter().all(|sample| (sample - 0.1).abs() < 0.001));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Friends may send anything.
    #[test]
    fn garbage_is_not_a_panic(
        frames in prop::collection::vec(
            (any::<u32>(), any::<u32>(), prop::collection::vec(any::<u8>(), 0..1400)),
            1..40,
        ),
    ) {
        let mut listener = Listener::new();
        for (number, at, sound) in frames {
            listener.take(&Frame { number, at, sound });
            for _ in 0..3 {
                let heard = listener.hear();
                prop_assert!(heard.iter().all(|sample| sample.is_finite()));
            }
        }
    }
}
