//! What the computer plays, without what we play ourselves.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;
use std::time::Duration;

use wasapi::{
    AudioCaptureClient, AudioClient, Direction, Handle, SampleType, StreamMode, WasapiError,
    WaveFormat,
};

use crate::system::Cutter;
use crate::voice::{RATE, Tick};

/// `None` if Windows is too old for it.
pub(crate) fn open(heard: Box<dyn FnMut(&Tick) + Send>) -> Option<Overhearing> {
    let stop = Arc::new(AtomicBool::new(false));
    let (tell, opened) = sync_channel(1);
    let stopped = stop.clone();
    // The parts of the system that we use stay on one thread.
    let thread = std::thread::spawn(move || {
        if wasapi::initialize_mta().is_err() {
            return;
        }
        let first = Ear::open();
        let _ = tell.send(first.is_ok());
        if let Ok(ear) = first {
            listen(ear, &stopped, Cutter::new(heard));
        }
    });
    let mut overhearing = Overhearing {
        stop,
        thread: Some(thread),
    };
    if opened.recv() != Ok(true) {
        overhearing.stop();
        return None;
    }
    Some(overhearing)
}

fn listen(first: Ear, stop: &AtomicBool, mut cutter: Cutter) {
    let mut ear = Ok(first);
    let mut sound = VecDeque::new();
    while !stop.load(Relaxed) {
        let heard = match &ear {
            Ok(ear) => ear.hear(&mut sound),
            Err(_) => {
                std::thread::sleep(PAUSE);
                ear = Ear::open();
                continue;
            }
        };
        if let Err(e) = heard {
            ear = Err(e);
        }
        // Always whole samples, so nothing is left.
        let samples = sound.make_contiguous().as_chunks::<4>().0;
        let samples: Vec<f32> = samples.iter().map(|b| f32::from_le_bytes(*b)).collect();
        cutter.feed(&samples, 2);
        sound.clear();
    }
}

/// How long the end may take, and how often to try again if the system has
/// taken the sound away.
const PAUSE: Duration = Duration::from_millis(200);

struct Ear {
    client: AudioClient,
    sound: AudioCaptureClient,
    ready: Handle,
}

impl Ear {
    fn open() -> Result<Ear, WasapiError> {
        // All programs except for the one with this number.
        let mut client = AudioClient::new_application_loopback_client(std::process::id(), false)?;
        let format = WaveFormat::new(32, 32, SampleType::Float, RATE, 2, None);
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: 0,
        };
        client.initialize_client(&format, Direction::Capture, mode, None)?;
        let ready = client.set_get_eventhandle()?;
        let sound = client.get_audiocaptureclient()?;
        client.start_stream()?;
        Ok(Ear {
            client,
            sound,
            ready,
        })
    }

    fn hear(&self, sound: &mut VecDeque<u8>) -> Result<(), WasapiError> {
        // Silence is no mistake.
        let _ = self.ready.wait_for_event(PAUSE.as_millis() as u32);
        while self.sound.get_next_packet_size()?.unwrap_or(0) > 0 {
            self.sound.read_from_device_to_deque(sound)?;
        }
        Ok(())
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        let _ = self.client.stop_stream();
    }
}

/// Goes on until it is dropped.
pub(crate) struct Overhearing {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Overhearing {
    fn stop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Overhearing {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::sync::Mutex;

    use super::*;
    use crate::sound::Choice;
    use crate::system::testing::play_for_a_test;
    use crate::voice::SILENCE;

    /// So quiet that nobody hears it.
    const QUIET: f32 = 3e-4;

    fn tone(pitch: f32, sample: usize) -> f32 {
        (sample as f32 / RATE as f32 * pitch * TAU).sin() * QUIET
    }

    /// How much of this pitch there is in a sound.
    fn share(sound: &[f32], pitch: f32) -> f32 {
        let turn = |(n, sample): (usize, &f32)| {
            let angle = n as f32 / RATE as f32 * pitch * TAU;
            (sample * angle.sin(), sample * angle.cos())
        };
        let turns = sound.iter().enumerate().map(turn);
        let (sin, cos) = turns.fold((0.0, 0.0), |sum, turn| (sum.0 + turn.0, sum.1 + turn.1));
        2.0 * f32::hypot(sin, cos) / sound.len() as f32
    }

    /// A program of its own plays three seconds of a tone.
    fn play_elsewhere(pitch: f32, file: &std::path::Path) {
        let samples = (0..RATE * 3).map(|n| (tone(pitch, n) * 32768.0) as i16);
        let sound: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
        let (len, rate) = (sound.len() as u32, RATE as u32);
        let mut wav = std::fs::File::create(file).unwrap();
        for part in [
            &b"RIFF"[..],
            &(len + 36).to_le_bytes(),
            b"WAVEfmt \x10\0\0\0\x01\0\x01\0",
            &rate.to_le_bytes(),
            &(rate * 2).to_le_bytes(),
            b"\x02\0\x10\0data",
            &len.to_le_bytes(),
            &sound,
        ] {
            wav.write_all(part).unwrap();
        }
        const NO_WINDOW: u32 = 0x0800_0000;
        let play = format!(
            "(New-Object Media.SoundPlayer '{}').PlaySync()",
            file.display()
        );
        // What we start ourselves counts as a part of us, unless whoever has
        // started it is gone.
        let start = Command::new("cmd")
            .args(["/c", "start", "/b", "powershell", "-NoProfile"])
            .args(["-Command", &play])
            .creation_flags(NO_WINDOW)
            .status();
        assert!(start.unwrap().success());
    }

    #[test]
    #[ignore = "needs speakers"]
    fn others_are_heard_and_we_are_not() {
        let (own, other) = (700.0, 500.0);
        let ticks = Arc::new(Mutex::new(vec![]));
        let hear = ticks.clone();
        let hear = move |tick: &Tick| hear.lock().unwrap().push(*tick);
        let mut now = 0;
        let next = move || {
            let mut tick = SILENCE;
            for pair in tick.as_chunks_mut::<2>().0 {
                pair.fill(tone(own, now));
                now += 1;
            }
            tick
        };
        let _speakers = play_for_a_test(&Choice::default(), Box::new(next));
        let overhearing = open(Box::new(hear)).expect("Windows is too old");
        let file = std::env::temp_dir().join(format!("aravan-{}.wav", std::process::id()));
        play_elsewhere(other, &file);
        std::thread::sleep(Duration::from_secs(3));
        drop(overhearing);
        let ticks = std::mem::take(&mut *ticks.lock().unwrap());
        // Until it is played to the end.
        std::thread::sleep(Duration::from_secs(2));
        std::fs::remove_file(file).unwrap();
        // Goes on also when nothing is played.
        assert!((270..=315).contains(&ticks.len()), "{}", ticks.len());
        let left = ticks.iter().flat_map(|tick| tick.as_chunks::<2>().0);
        let left: Vec<f32> = left.map(|pair| pair[0]).collect();
        let last = &left[left.len() - RATE..];
        let (own, other) = (share(last, own), share(last, other));
        assert!(other > QUIET * 0.5, "{other}");
        assert!(own < QUIET * 0.05, "{own}");
    }
}
