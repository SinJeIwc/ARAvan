//! What a call costs the computer: everything a tick needs, with several
//! friends talking at once. No sound is played.

use std::time::{Duration, Instant};

use aravan_media::voice::{Listener, Mixer, Quality, RATE, SILENCE, Settings, Speaker, Tick};

const TICKS: usize = 3_000;

fn main() {
    for quality in [Quality::Speech, Quality::Music] {
        for friends in [1, 2, 4, 9] {
            measure(quality, friends);
        }
    }
}

fn measure(quality: Quality, friends: usize) {
    let settings = Settings {
        quality,
        ..Settings::default()
    };
    let mut speaker = Speaker::new(settings);
    let mut listeners: Vec<_> = (0..friends).map(|_| Listener::new()).collect();
    let mut mixer = Mixer::default();
    let (mut speaking, mut listening, mut worst) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let mut bytes = 0;
    for now in 0..TICKS {
        let tick = voice(now);
        let start = Instant::now();
        let frame = speaker.say(&tick);
        let spoken = start.elapsed();
        let start = Instant::now();
        let mut sum = SILENCE;
        for listener in &mut listeners {
            if let Some(frame) = &frame {
                listener.take(frame);
            }
            let heard = listener.hear();
            sum.iter_mut().zip(heard).for_each(|(sum, own)| *sum += own);
        }
        mixer.finish(&mut sum);
        listening += start.elapsed();
        let start = Instant::now();
        speaker.played(&sum);
        speaking += spoken + start.elapsed();
        worst = worst.max(spoken + start.elapsed());
        bytes += frame.map_or(0, |frame| frame.sound.len());
    }
    let share = |time: Duration| time.as_secs_f64() * 100.0 / (TICKS as f64 / 100.0);
    println!(
        "{quality:?}, {friends} friends: speaking {:.2} % of one processor, listening {:.2} %, \
         slowest tick {:.2} ms, {} kbit/s to each",
        share(speaking),
        share(listening),
        worst.as_secs_f64() * 1e3,
        bytes * 8 / (TICKS / 100) / 1000,
    );
}

fn voice(now: usize) -> Tick {
    let mut tick = SILENCE;
    for (i, pair) in tick.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let time = (now * TICK + i) as f32 / RATE as f32;
        let turn = std::f32::consts::TAU;
        let overtones = (1..20).map(|n| (turn * 140.0 * time * n as f32).sin() / n as f32);
        pair.fill(overtones.sum::<f32>() * 0.1 * (1.0 + (turn * 3.0 * time).sin()));
    }
    tick
}

const TICK: usize = RATE / 100;
