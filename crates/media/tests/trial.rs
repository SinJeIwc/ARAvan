//! A person listens to themselves.

#[path = "common/bench.rs"]
mod bench;
mod common;

use std::time::{Duration, Instant};

use aravan_media::sound::Choice;
use aravan_media::trial::{Stage, Trial};
use aravan_media::voice::{SILENCE, Settings, Tick, loudness, strength};
use bench::Bench;
use common::Voice;

fn plain() -> Settings {
    Settings {
        echo: false,
        noise: false,
        gain: false,
        ..Settings::default()
    }
}

fn begin(settings: Settings) -> (Bench, Trial) {
    let bench = Bench::default();
    let trial = Trial::start(&bench, Choice::default(), settings, |_| {});
    (bench, trial)
}

/// Until everything that the microphone has heard is taken.
fn wait(trial: &Trial, is: impl Fn(Stage) -> bool) {
    let start = Instant::now();
    while !is(trial.stage()) {
        assert!(start.elapsed() < Duration::from_secs(10), "it does not end");
        std::thread::sleep(Duration::from_millis(1));
    }
}

const WHOLE: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(10);

/// `before` is how much the microphone has heard until now.
fn hear(bench: &Bench, trial: &Trial, before: u32, ticks: u32, mut next: impl FnMut() -> Tick) {
    for tick in 1..=ticks {
        bench.hear(&next());
        // Devices are not that fast, and the queue is short.
        if tick % 20 == 0 || tick == ticks {
            let left = WHOLE - TICK * (before + tick);
            wait(trial, |stage| match stage {
                Stage::Speak { left: now } => now <= left,
                Stage::Waking => false,
                Stage::Listen | Stage::Over { .. } => true,
            });
        }
    }
}

/// Plays to the end. How loud every tick is.
fn listen(bench: &Bench, trial: &Trial) -> Vec<f32> {
    let mut heard = vec![];
    while trial.stage() == Stage::Listen {
        heard.push(loudness(&bench.play()));
        assert!(heard.len() < 1_000, "it does not end");
    }
    heard
}

#[test]
fn person_hears_how_they_sound() {
    let (bench, trial) = begin(plain());
    assert_eq!(trial.stage(), Stage::Waking);
    let mut voice = Voice::new(150.0);
    hear(&bench, &trial, 0, 100, || voice.tick());
    assert_eq!(bench.play(), SILENCE, "it would be heard again");
    let left = Duration::from_secs(4);
    assert_eq!(trial.stage(), Stage::Speak { left });
    hear(&bench, &trial, 100, 400, || voice.tick());
    assert_eq!(trial.stage(), Stage::Listen);
    let heard = listen(&bench, &trial);
    let loud = heard.iter().filter(|loud| **loud > 0.5).count();
    assert!((200..400).contains(&loud), "{loud} of {}", heard.len());
    assert_eq!(trial.stage(), Stage::Over { heard: true });
    assert_eq!(trial.level(), 0.0);
}

#[test]
fn level_follows_the_voice() {
    let (bench, trial) = begin(plain());
    let mut voice = Voice::new(150.0);
    let mut most: f32 = 0.0;
    for before in 0..30 {
        hear(&bench, &trial, before, 1, || voice.tick());
        most = most.max(trial.level());
    }
    assert!(most > 0.5, "{most}");
}

#[test]
fn whoever_has_said_enough_does_not_wait() {
    let (bench, trial) = begin(plain());
    // Nobody wants to hear how they thought of what to say.
    hear(&bench, &trial, 0, 200, || SILENCE);
    let mut voice = Voice::new(150.0);
    hear(&bench, &trial, 200, 60, || voice.tick());
    trial.listen();
    let heard = listen(&bench, &trial);
    let first = heard.iter().position(|loud| *loud > 0.5);
    assert!(first.is_some_and(|first| first < 40), "{first:?}");
    assert!(heard.len() < 130, "{}", heard.len());
}

#[test]
fn silence_is_not_played() {
    let (bench, trial) = begin(plain());
    hear(&bench, &trial, 0, 500, || SILENCE);
    assert_eq!(trial.stage(), Stage::Over { heard: false });
}

/// It is what friends would hear, not what the microphone does.
#[test]
fn settings_are_tried_too() {
    let (bench, trial) = begin(plain());
    let mut voice = Voice::new(150.0);
    let quiet = |threshold| Settings {
        threshold,
        ..plain()
    };
    hear(&bench, &trial, 0, 20, || SILENCE);
    trial.change(quiet(100));
    // Until the end of a word everything is let through.
    hear(&bench, &trial, 20, 40, || SILENCE);
    let mut whisper = || voice.tick().map(|sample| sample * 0.3);
    hear(&bench, &trial, 60, 100, &mut whisper);
    trial.listen();
    assert_eq!(trial.stage(), Stage::Over { heard: false });

    let loudest = |volume| {
        let (bench, trial) = begin(Settings { volume, ..plain() });
        let mut voice = Voice::new(150.0);
        hear(&bench, &trial, 0, 100, || voice.tick().map(|it| it * 0.2));
        trial.listen();
        let heard = listen(&bench, &trial).into_iter();
        strength(heard.fold(0.0, f32::max))
    };
    let (usual, louder) = (loudest(100), loudest(200));
    assert!(louder > usual + 0.15, "{louder} and {usual}");
}

#[test]
fn devices_are_closed_with_it() {
    let (bench, trial) = begin(plain());
    assert!(bench.is_open());
    drop(trial);
    assert!(!bench.is_open());
}
