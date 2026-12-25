//! A sound that can be found again on the other side.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aravan_core::sound::{Choice, Devices, Line, Sound};
use aravan_media::voice::{RATE, SILENCE, Tick, loudness};

/// Beeps for 300 ms every second and writes down when it was, or when it has
/// heard a beep.
#[derive(Clone, Default)]
pub struct Beeper {
    pub beeps: bool,
    pub times: Arc<Mutex<Vec<Instant>>>,
}

struct Stop(Arc<AtomicBool>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

impl Sound for Beeper {
    fn devices(&self) -> Devices {
        Devices::default()
    }

    fn open(&self, _: Choice, mut line: Line) -> Box<dyn Send + Sync> {
        let stop = Stop(Arc::default());
        let (stopped, beeper) = (stop.0.clone(), self.clone());
        std::thread::spawn(move || {
            let start = Instant::now();
            let mut quiet = 100;
            for now in 0.. {
                let due = start + Duration::from_millis(10) * now;
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                if stopped.load(Relaxed) {
                    return;
                }
                let is_beep = beeper.beeps && now % 100 < 30;
                if beeper.beeps && now % 100 == 0 {
                    beeper.times.lock().unwrap().push(Instant::now());
                }
                (line.heard)(&if is_beep { beep() } else { SILENCE });
                let is_loud = loudness(&(line.next)()) > 0.5;
                if !beeper.beeps && is_loud && quiet > 30 {
                    beeper.times.lock().unwrap().push(Instant::now());
                }
                quiet = if is_loud { 0 } else { quiet + 1 };
            }
        });
        Box::new(stop)
    }
}

fn beep() -> Tick {
    let mut tick = SILENCE;
    for (i, pair) in tick.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let time = i as f32 / RATE as f32;
        pair.fill((std::f32::consts::TAU * 400.0 * time).sin() * 0.5);
    }
    tick
}

pub fn forget(mouth: &Beeper, ear: &Beeper) {
    mouth.times.lock().unwrap().clear();
    ear.times.lock().unwrap().clear();
}

/// A beep that is later than this is lost.
const LATEST: Duration = Duration::from_millis(900);

pub fn report(what: &str, said: &Beeper, heard: &Beeper) {
    let mut said = std::mem::take(&mut *said.times.lock().unwrap());
    // The last one may still be on its way.
    said.retain(|said| said.elapsed() > LATEST);
    let heard = std::mem::take(&mut *heard.times.lock().unwrap());
    let delays = said.iter().filter_map(|said| {
        let delays = heard
            .iter()
            .filter_map(|heard| heard.checked_duration_since(*said));
        delays.min().filter(|delay| *delay < LATEST)
    });
    let mut delays: Vec<_> = delays.map(|delay| delay.as_millis()).collect();
    delays.sort_unstable();
    match delays[..] {
        [] => println!("{what}: nothing was heard"),
        [.., longest] => println!(
            "{what}: {} of {} beeps heard, after {} ms, the slowest after {longest} ms",
            delays.len(),
            said.len(),
            delays[delays.len() / 2],
        ),
    }
}
