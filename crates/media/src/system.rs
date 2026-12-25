//! The microphone and the speakers that the operating system gives us.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, Device, Error, ErrorKind, Host, Stream, StreamConfig};

use crate::sound::{Choice, Devices, Line, Sound, Trouble};
use crate::voice::{RATE, SILENCE, Tick};

pub struct System;

/// How often to look for a device that is not there. Headphones are often
/// switched on after the call has begun.
const LOOK_AGAIN: Duration = Duration::from_secs(2);

impl Sound for System {
    fn devices(&self) -> Devices {
        let host = cpal::default_host();
        Devices {
            microphones: host.input_devices().map(names).unwrap_or_default(),
            speakers: host.output_devices().map(names).unwrap_or_default(),
        }
    }

    fn open(&self, choice: Choice, line: Line) -> Box<dyn Send + Sync> {
        let (wake, wakes) = channel();
        let from_devices = wake.clone();
        let thread = std::thread::spawn(move || run(&choice, line, &from_devices, &wakes));
        Box::new(Running {
            wake: Mutex::new(wake),
            thread: Some(thread),
        })
    }

    #[cfg(windows)]
    fn overhear(&self, heard: Box<dyn FnMut(&Tick) + Send>) -> Option<Box<dyn Send + Sync>> {
        Some(Box::new(crate::overhear::open(heard)?))
    }
}

fn names(devices: impl Iterator<Item = Device>) -> Vec<String> {
    devices.filter_map(|device| name(&device)).collect()
}

fn name(device: &Device) -> Option<String> {
    Some(device.description().ok()?.name().to_string())
}

/// The streams of some systems must stay on the thread that has opened them,
/// so there is one that does nothing else.
struct Running {
    wake: Mutex<Sender<Wake>>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wake {
    Microphone,
    Speakers,
    Stop,
}

impl Drop for Running {
    fn drop(&mut self) {
        let wake = self.wake.get_mut().unwrap_or_else(|e| e.into_inner());
        let _ = wake.send(Wake::Stop);
        // After this nobody uses the devices or calls us.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(choice: &Choice, line: Line, wake: &Sender<Wake>, wakes: &Receiver<Wake>) {
    let host = cpal::default_host();
    // A device that is opened again goes on where the last one has stopped.
    let cutter = Arc::new(Mutex::new(Cutter::new(line.heard)));
    let filler = Arc::new(Mutex::new(Filler::new(line.next)));
    let mut microphone = Slot::default();
    let mut speakers = Slot::default();
    loop {
        microphone.fill(
            find_microphone(&host, choice),
            |device| {
                let channels = device.default_input_config()?.channels();
                listen(device, channels, &cutter, wake)
            },
            |error| (line.trouble)(Trouble::Microphone(error)),
        );
        speakers.fill(
            find_speakers(&host, choice),
            |device| play(device, &filler, wake),
            |error| (line.trouble)(Trouble::Speakers(error)),
        );
        let woken = match microphone.is_settled() && speakers.is_settled() {
            true => wakes.recv().ok(),
            false => wakes.recv_timeout(LOOK_AGAIN).ok(),
        };
        match woken {
            Some(Wake::Stop) => return,
            Some(Wake::Microphone) => microphone.open = None,
            Some(Wake::Speakers) => speakers.open = None,
            None => {}
        }
    }
}

/// A device, and whether it is the one that the person wants. If theirs is
/// not there, another one is better than none.
type Found = Option<(Device, bool)>;

fn find_microphone(host: &Host, choice: &Choice) -> Found {
    let default = || host.default_input_device();
    match &choice.microphone {
        Some(chosen) => {
            find(host.input_devices().ok(), chosen).or_else(|| Some((default()?, false)))
        }
        None => Some((default()?, true)),
    }
}

fn find_speakers(host: &Host, choice: &Choice) -> Found {
    let default = || host.default_output_device();
    match &choice.speakers {
        Some(chosen) => {
            find(host.output_devices().ok(), chosen).or_else(|| Some((default()?, false)))
        }
        None => Some((default()?, true)),
    }
}

fn find(devices: Option<impl Iterator<Item = Device>>, chosen: &str) -> Found {
    let device = devices?.find(|device| name(device).as_deref() == Some(chosen))?;
    Some((device, true))
}

struct Slot<S = Stream> {
    /// With whether it is the wanted one.
    open: Option<(S, bool)>,
    /// Said once, not every two seconds.
    told: Option<String>,
}

impl<S> Default for Slot<S> {
    fn default() -> Slot<S> {
        Slot {
            open: None,
            told: None,
        }
    }
}

impl<S> Slot<S> {
    fn is_settled(&self) -> bool {
        matches!(self.open, Some((_, true)))
    }

    fn fill<D>(
        &mut self,
        found: Option<(D, bool)>,
        open: impl FnOnce(&D) -> Result<S, Error>,
        tell: impl FnOnce(String),
    ) {
        let has_better = matches!((&self.open, &found), (Some((_, false)), Some((_, true))));
        if self.open.is_some() && !has_better {
            return;
        }
        let missing = || Error::new(ErrorKind::DeviceNotAvailable);
        let opened = found.ok_or_else(missing).and_then(|(device, is_wanted)| {
            // Some systems do not let two streams use one device.
            self.open = None;
            Ok((open(&device)?, is_wanted))
        });
        match opened {
            Ok(opened) => {
                self.open = Some(opened);
                self.told = None;
            }
            Err(error) => {
                let error = error.to_string();
                if self.told.as_ref() != Some(&error) {
                    tell(error.clone());
                    self.told = Some(error);
                }
            }
        }
    }
}

fn listen(
    device: &Device,
    channels: u16,
    cutter: &Arc<Mutex<Cutter>>,
    wake: &Sender<Wake>,
) -> Result<Stream, Error> {
    let cutter = cutter.clone();
    let stream = device.build_input_stream(
        config(channels),
        move |sound: &[f32], _| {
            let mut cutter = cutter.lock().unwrap_or_else(|e| e.into_inner());
            cutter.feed(sound, channels.into());
        },
        tell_if_over(wake, Wake::Microphone),
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

fn play(
    device: &Device,
    filler: &Arc<Mutex<Filler>>,
    wake: &Sender<Wake>,
) -> Result<Stream, Error> {
    let channels = device.default_output_config()?.channels();
    let filler = filler.clone();
    let stream = device.build_output_stream(
        config(channels),
        move |sound: &mut [f32], _| {
            let mut filler = filler.lock().unwrap_or_else(|e| e.into_inner());
            filler.fill(sound, channels.into());
        },
        tell_if_over(wake, Wake::Speakers),
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

fn config(channels: u16) -> StreamConfig {
    StreamConfig {
        channels,
        sample_rate: RATE as u32,
        buffer_size: BufferSize::Default,
    }
}

/// A click in the sound is not the end of a device, and neither is a system
/// that has moved the sound to another device by itself.
fn tell_if_over(wake: &Sender<Wake>, which: Wake) -> impl FnMut(Error) + Send + 'static {
    let wake = wake.clone();
    move |error| match error.kind() {
        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
        _ => {
            let _ = wake.send(which);
        }
    }
}

/// Cuts what a microphone gives into ticks.
pub(crate) struct Cutter {
    heard: Box<dyn FnMut(&Tick) + Send>,
    tick: Tick,
    filled: usize,
}

impl Cutter {
    pub fn new(heard: Box<dyn FnMut(&Tick) + Send>) -> Cutter {
        Cutter {
            heard,
            tick: SILENCE,
            filled: 0,
        }
    }

    pub fn feed(&mut self, sound: &[f32], channels: usize) {
        for sample in sound.chunks_exact(channels.max(1)) {
            // A microphone with one channel is heard on both sides.
            let right = sample.get(1).unwrap_or(&sample[0]);
            self.tick[self.filled] = sample[0];
            self.tick[self.filled + 1] = *right;
            self.filled += 2;
            if self.filled == self.tick.len() {
                (self.heard)(&self.tick);
                self.filled = 0;
            }
        }
    }
}

/// Gives ticks to speakers that take as much as they want.
struct Filler {
    next: Box<dyn FnMut() -> Tick + Send>,
    tick: Tick,
    played: usize,
}

impl Filler {
    fn new(next: Box<dyn FnMut() -> Tick + Send>) -> Filler {
        Filler {
            next,
            tick: SILENCE,
            played: SILENCE.len(),
        }
    }

    fn fill(&mut self, sound: &mut [f32], channels: usize) {
        for sample in sound.chunks_exact_mut(channels.max(1)) {
            if self.played == self.tick.len() {
                self.tick = (self.next)();
                self.played = 0;
            }
            let (left, right) = (self.tick[self.played], self.tick[self.played + 1]);
            self.played += 2;
            match sample {
                [only] => *only = (left + right) / 2.0,
                // The speakers behind the back stay quiet.
                [first, second, others @ ..] => {
                    (*first, *second) = (left, right);
                    others.fill(0.0);
                }
                [] => {}
            }
        }
    }
}

#[cfg(all(test, windows))]
pub(crate) mod testing {
    use super::*;

    /// Without the microphone.
    pub fn play_for_a_test(choice: &Choice, next: Box<dyn FnMut() -> Tick + Send>) -> Stream {
        let (device, _) = find_speakers(&cpal::default_host(), choice).unwrap();
        play(
            &device,
            &Arc::new(Mutex::new(Filler::new(next))),
            &channel().0,
        )
        .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every device wants another number of samples at a time.
    const PIECES: [usize; 5] = [1, 479, 480, 481, 1000];

    #[test]
    fn microphone_is_cut_into_ticks() {
        for (channels, expected) in [(1, [1.0, 1.0]), (2, [1.0, 2.0]), (6, [1.0, 2.0])] {
            let ticks = Arc::new(Mutex::new(vec![]));
            let heard = ticks.clone();
            let mut cutter = Cutter::new(Box::new(move |tick| heard.lock().unwrap().push(*tick)));
            for piece in PIECES {
                let sample: Vec<f32> = (1..=channels).map(|n| n as f32).collect();
                cutter.feed(&sample.repeat(piece), channels);
            }
            let ticks = ticks.lock().unwrap();
            assert_eq!(ticks.len(), PIECES.iter().sum::<usize>() / 480);
            let samples = ticks.iter().flat_map(|tick| tick.as_chunks::<2>().0);
            assert!(samples.into_iter().all(|sample| *sample == expected));
        }
    }

    #[test]
    fn speakers_get_everything_in_order() {
        for channels in [1, 2, 6] {
            let mut number = 0.0;
            let next = move || {
                let mut tick = SILENCE;
                for pair in tick.as_chunks_mut::<2>().0 {
                    *pair = [number, number + 2.0];
                    number += 1.0;
                }
                tick
            };
            let mut filler = Filler::new(Box::new(next));
            let mut expected = 0.0;
            for piece in PIECES {
                let mut sound = vec![9.0; piece * channels];
                filler.fill(&mut sound, channels);
                for sample in sound.chunks_exact(channels) {
                    match channels {
                        1 => assert_eq!(sample, [expected + 1.0]),
                        _ => {
                            assert_eq!(sample[..2], [expected, expected + 2.0]);
                            assert!(sample[2..].iter().all(|other| *other == 0.0));
                        }
                    }
                    expected += 1.0;
                }
            }
        }
    }

    #[test]
    fn wanted_device_is_taken_when_it_appears() {
        let mut slot = Slot::<&str>::default();
        let mut told = vec![];
        let mut fill = |slot: &mut Slot<&'static str>, found: Option<(&'static str, bool)>| {
            let open = |device: &&'static str| match *device {
                "broken" => Err(Error::new(ErrorKind::DeviceBusy)),
                device => Ok(device),
            };
            slot.fill(found, open, |error| told.push(error));
            slot.open.map(|(device, _)| device)
        };
        assert_eq!(fill(&mut slot, None), None);
        assert_eq!(fill(&mut slot, None), None);
        assert_eq!(fill(&mut slot, Some(("built in", false))), Some("built in"));
        // It works, so it is not opened again and again.
        assert_eq!(fill(&mut slot, Some(("other", false))), Some("built in"));
        assert!(!slot.is_settled());
        let headphones = Some(("headphones", true));
        assert_eq!(fill(&mut slot, headphones), Some("headphones"));
        assert!(slot.is_settled());
        // They were pulled out, and what is left does not work.
        slot.open = None;
        assert_eq!(fill(&mut slot, Some(("broken", true))), None);
        assert_eq!(fill(&mut slot, Some(("broken", true))), None);
        assert_eq!(told.len(), 2, "{told:?}");
    }

    /// Plays silence and listens to what the speakers play, so nobody hears it
    /// and the microphone stays closed.
    #[test]
    #[ignore = "needs speakers"]
    fn real_devices_give_and_take_100_ticks_in_a_second() {
        let (played, heard) = (Arc::new(Mutex::new(0)), Arc::new(Mutex::new(0)));
        let (plays, hears) = (played.clone(), heard.clone());
        let next = move || {
            *plays.lock().unwrap() += 1;
            SILENCE
        };
        let hear = move |_: &Tick| *hears.lock().unwrap() += 1;
        let filler = Arc::new(Mutex::new(Filler::new(Box::new(next))));
        let cutter = Arc::new(Mutex::new(Cutter::new(Box::new(hear))));
        let (wake, wakes) = channel();
        let host = cpal::default_host();
        let (device, _) = find_speakers(&host, &Choice::default()).unwrap();
        let speakers = play(&device, &filler, &wake).unwrap();
        let channels = device.default_output_config().unwrap().channels();
        let echo = listen(&device, channels, &cutter, &wake).unwrap();
        std::thread::sleep(Duration::from_secs(3));
        drop((speakers, echo));
        assert!(wakes.try_recv().is_err());
        for count in [played, heard] {
            let count = *count.lock().unwrap();
            assert!((285..=315).contains(&count), "{count}");
        }
        assert!(!System.devices().speakers.is_empty());
    }
}
