//! How long a sound goes from the mouth of one friend to the ear of another,
//! without the microphone, the speakers and the internet between them. The
//! numbers go to `docs/measurements.md`.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aravan_core::files::{Choice as FileChoice, FileState};
use aravan_core::identity::MemoryKeyStore;
use aravan_core::net::{NetConfig, Network};
use aravan_core::room::VoiceSettings;
use aravan_core::sound::{Choice, Devices, Line, Sound};
use aravan_core::{Config, Core};
use aravan_media::voice::{RATE, SILENCE, Tick, loudness};
use aravan_protocol::ChannelKind;

type Failure = Box<dyn std::error::Error>;

/// Beeps for 300 ms every second and writes down when it was, or when it has
/// heard a beep.
#[derive(Clone, Default)]
struct Beeper {
    beeps: bool,
    times: Arc<Mutex<Vec<Instant>>>,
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

fn config(folder: std::path::PathBuf, sound: &Beeper, known: &[&Core]) -> Config {
    Config {
        data_dir: folder,
        keys: Arc::new(MemoryKeyStore::default()),
        sound: Arc::new(sound.clone()),
        net: NetConfig {
            network: Network::Local,
            known: known.iter().map(|core| core.node().addr()).collect(),
            ..NetConfig::default()
        },
    }
}

fn forget(mouth: &Beeper, ear: &Beeper) {
    mouth.times.lock().unwrap().clear();
    ear.times.lock().unwrap().clear();
}

fn report(what: &str, said: &Beeper, heard: &Beeper) {
    let said = std::mem::take(&mut *said.times.lock().unwrap());
    let heard = std::mem::take(&mut *heard.times.lock().unwrap());
    let delays = said.iter().filter_map(|said| {
        let delays = heard
            .iter()
            .filter_map(|heard| heard.checked_duration_since(*said));
        delays
            .min()
            .filter(|delay| *delay < Duration::from_millis(900))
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

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Failure> {
    let dir = tempfile::tempdir()?;
    let mouth = Beeper {
        beeps: true,
        ..Beeper::default()
    };
    let ear = Beeper::default();
    let anya = config(dir.path().join("a"), &mouth, &[]);
    let anya = Core::create(anya, "Друзья", "Аня").await?;
    let link = anya.invite().await?;
    let borya = config(dir.path().join("b"), &ear, &[&anya]);
    let borya = Core::join(borya, &link, "Боря").await?;
    let text = anya.channels().await?[0].id;
    let room = anya.add_channel("болталка", ChannelKind::Voice).await?;
    while !borya
        .channels()
        .await?
        .iter()
        .any(|channel| channel.id == room)
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    anya.join_room(room).await?;
    borya.join_room(room).await?;
    let settle = Duration::from_secs(2);

    for music in [false, true] {
        let settings = VoiceSettings {
            music,
            ..VoiceSettings::default()
        };
        anya.set_voice_settings(settings).await?;
        tokio::time::sleep(settle).await;
        forget(&mouth, &ear);
        tokio::time::sleep(Duration::from_secs(15)).await;
        report(if music { "music" } else { "speech" }, &mouth, &ear);
    }

    let path = dir.path().join("film.mkv");
    std::fs::write(&path, vec![7; 1 << 30])?;
    anya.send_files(text, "", None, vec![path]).await?;
    let file = loop {
        if let Some(message) = borya.messages(text, None, 1).await?.first() {
            break message.files[0].hash;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    forget(&mouth, &ear);
    borya.choose_file(file, FileChoice::Keep).await?;
    while borya.file(file) != FileState::Here {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    report("music while a file of 1 GiB comes", &mouth, &ear);
    borya.stop().await;
    anya.stop().await;
    Ok(())
}
