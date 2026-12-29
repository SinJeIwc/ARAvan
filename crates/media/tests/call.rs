//! A whole call with devices that are moved by hand.

#[path = "common/bench.rs"]
mod bench;
mod common;

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use aravan_media::call::Call;
use aravan_media::sound::{Choice, Trouble};
use aravan_media::voice::{Frame, SILENCE, Settings, loudness};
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

struct Person {
    bench: Bench,
    call: Call<&'static str>,
    said: Receiver<Frame>,
}

impl Person {
    fn new() -> Person {
        let bench = Bench::default();
        let (say, said) = channel();
        let out = move |frame| say.send(frame).unwrap();
        let call = Call::start(&bench, Choice::default(), plain(), out, |_| {});
        call.open_microphone();
        Person { bench, call, said }
    }

    /// Says 200 ms and waits for the frames.
    fn say(&self, voice: &mut Voice) -> Vec<Frame> {
        (0..20).for_each(|_| self.bench.hear(&voice.tick()));
        let next = || self.said.recv_timeout(Duration::from_millis(300)).ok();
        (0..10).map_while(|_| next()).collect()
    }

    fn listen(&self) -> f32 {
        let ticks = (0..20).map(|_| loudness(&self.bench.play()));
        ticks.fold(0.0, f32::max)
    }
}

#[test]
fn friends_hear_each_other_until_one_leaves() {
    let (anya, borya) = (Person::new(), Person::new());
    let mut voice = Voice::new(150.0);
    let mut heard: f32 = 0.0;
    for _ in 0..5 {
        for frame in anya.say(&mut voice) {
            borya.call.take(&"anya", 1, &frame);
        }
        heard = heard.max(borya.listen());
    }
    assert!(heard > 0.5, "{heard}");
    assert!(borya.call.loudness_of()[0].1 > 0.0);
    borya.call.forget(&"anya");
    assert_eq!(borya.listen(), 0.0);
    assert_eq!(borya.call.loudness_of(), []);
    drop(borya.call);
    assert!(!borya.bench.is_open());
}

/// Numbers begin again when a person comes back into the room.
#[test]
fn friend_who_comes_again_is_heard_at_once() {
    let borya = Person::new();
    for take in [5, 9] {
        let anya = Person::new();
        let mut voice = Voice::new(150.0);
        let mut heard: f32 = 0.0;
        for _ in 0..3 {
            for frame in anya.say(&mut voice) {
                borya.call.take(&"anya", take, &frame);
            }
            heard = heard.max(borya.listen());
        }
        assert!(heard > 0.5, "take {take}: {heard}");
    }
}

#[test]
fn closed_microphone_says_nothing() {
    let anya = Person::new();
    let mut voice = Voice::new(150.0);
    assert_eq!(anya.say(&mut voice).len(), 10);
    anya.call.close_microphone();
    // A little silence still goes out.
    for _ in 0..5 {
        anya.say(&mut voice);
    }
    assert_eq!(anya.say(&mut voice), []);
    assert_eq!(anya.call.loudness(), 0.0);
    anya.call.open_microphone();
    assert_eq!(anya.say(&mut voice).len(), 10);
}

/// With a key held to talk, people let it go a little too early.
#[test]
fn end_of_a_word_is_not_cut_off() {
    let (anya, borya) = (Person::new(), Person::new());
    let mut voice = Voice::new(150.0);
    let mut hear = |open: bool| {
        match open {
            true => anya.call.open_microphone(),
            false => anya.call.release_microphone(),
        }
        for frame in anya.say(&mut voice) {
            borya.call.take(&"anya", 1, &frame);
        }
        borya.listen()
    };
    assert!(hear(true) > 0.5);
    assert!(hear(false) > 0.5);
    hear(false);
    hear(false);
    assert!(hear(false) < 0.2);
}

#[test]
fn deaf_person_hears_nobody_and_a_loud_friend_can_be_quieter() {
    let (anya, borya) = (Person::new(), Person::new());
    let mut voice = Voice::new(150.0);
    let mut hear = || {
        let mut heard: f32 = 0.0;
        for _ in 0..4 {
            for frame in anya.say(&mut voice) {
                borya.call.take(&"anya", 1, &frame);
            }
            heard = heard.max(borya.listen());
        }
        heard
    };
    borya.call.set_volume(&"anya", 1.0);
    let usual = hear();
    borya.call.set_volume(&"anya", 0.1);
    let quiet = hear();
    // 20 decibels of 60.
    assert!((usual - quiet - 1.0 / 3.0).abs() < 0.1, "{usual} {quiet}");
    borya.call.set_deaf(true);
    assert_eq!(hear(), 0.0);
    borya.call.set_deaf(false);
    borya.call.set_volume(&"anya", 1.0);
    assert!(hear() > 0.5);
}

/// Between two songs, for example.
#[test]
fn settings_change_without_a_new_call() {
    let (anya, borya) = (Person::new(), Person::new());
    let mut voice = Voice::new(150.0);
    let mut last = None;
    for settings in [Settings::default(), Settings::music(), Settings::default()] {
        anya.call.change(settings);
        let mut heard: f32 = 0.0;
        for _ in 0..4 {
            let mut frames = anya.say(&mut voice);
            frames.extend(anya.said.try_iter());
            for frame in frames {
                assert_ne!(last.replace(frame.number), Some(frame.number));
                borya.call.take(&"anya", 1, &frame);
            }
            heard = heard.max(borya.listen());
        }
        assert!(heard > 0.4, "{heard}");
    }
}

/// The person looks at the bar while they choose the threshold.
#[test]
fn level_shows_what_the_threshold_keeps_back() {
    let (anya, borya) = (Person::new(), Person::new());
    anya.call.change(Settings {
        threshold: 100,
        ..plain()
    });
    let mut voice = Voice::new(150.0);
    let mut most: f32 = 0.0;
    // It stops in the middle of a word.
    for _ in 0..7 {
        for tick in 0..20 {
            anya.bench.hear(&voice.tick().map(|sample| sample * 0.3));
            if tick % 5 == 0 {
                std::thread::sleep(Duration::from_millis(5));
                most = most.max(anya.call.level());
            }
        }
        for frame in anya.said.try_iter() {
            borya.call.take(&"anya", 1, &frame);
        }
        assert!(borya.listen() < 0.1);
    }
    assert!(most > 0.3 && most < 1.0, "{most}");
    assert!(anya.call.level() > 0.0);
    anya.call.close_microphone();
    anya.say(&mut voice);
    assert_eq!(anya.call.level(), 0.0, "nobody hears them now");
}

#[test]
fn trouble_with_a_device_is_told() {
    let bench = Bench::default();
    let (tell, told) = channel();
    let tell = Mutex::new(tell);
    let call: Call<u8> = Call::start(
        &bench,
        Choice::default(),
        Settings::default(),
        |_| {},
        move |trouble| tell.lock().unwrap().send(trouble).unwrap(),
    );
    let trouble = Trouble::Microphone("нет микрофона".into());
    bench.trouble(trouble.clone());
    assert_eq!(told.recv(), Ok(trouble));
    assert_eq!(call.loudness(), 0.0);
    assert_eq!(bench.play(), SILENCE);
}

/// The person may be muted, and nobody can take back what was heard.
#[test]
fn microphone_is_closed_until_somebody_opens_it() {
    let (anya, borya) = (Bench::default(), Person::new());
    let (say, said) = channel();
    let out = move |frame| say.send(frame).unwrap();
    let settings = Settings::default();
    let call: Call<u8> = Call::start(&anya, Choice::default(), settings, out, |_| {});
    let mut voice = Voice::new(150.0);
    for _ in 0..5 {
        (0..20).for_each(|_| anya.hear(&voice.tick()));
        // There is no last word to finish either.
        call.release_microphone();
        while let Ok(frame) = said.recv_timeout(Duration::from_millis(100)) {
            borya.call.take(&"anya", 1, &frame);
        }
        assert_eq!(call.loudness(), 0.0);
        assert!(borya.listen() < 0.1);
    }
}
