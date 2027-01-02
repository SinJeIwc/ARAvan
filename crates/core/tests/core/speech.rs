//! Reading a voice note instead of listening to it.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use aravan_core::speech::{Deaf, Deafness, Speech, Stop};
use aravan_media::note::Recording;
use aravan_media::voice::{RATE, SILENCE, Tick};

use super::files::{send, write};
use super::*;

/// A stand-in for the program that a person would have installed. It says
/// what it was told to say, counts how often it was asked, and a patient one
/// waits long enough for somebody to change their mind halfway.
struct Fake {
    says: String,
    asked: AtomicUsize,
    patient: bool,
    /// How long the sound was that it was given, in samples.
    sizes: Mutex<Vec<usize>>,
}

impl Fake {
    fn saying(says: &str) -> Arc<Fake> {
        Fake::new(says, false)
    }

    /// One that does not answer until it is stopped.
    fn slow() -> Arc<Fake> {
        Fake::new("this is never seen", true)
    }

    fn new(says: &str, patient: bool) -> Arc<Fake> {
        Arc::new(Fake {
            says: says.into(),
            asked: AtomicUsize::new(0),
            patient,
            sizes: Mutex::default(),
        })
    }

    fn asked(&self) -> usize {
        self.asked.load(SeqCst)
    }

    fn sizes(&self) -> Vec<usize> {
        self.sizes.lock().unwrap().clone()
    }
}

impl Speech for Fake {
    fn is_here(&self) -> bool {
        true
    }

    fn hear(&self, sound: &[f32], stop: &Stop) -> Result<String, Deaf> {
        self.asked.fetch_add(1, SeqCst);
        self.sizes.lock().unwrap().push(sound.len());
        while self.patient && !stop.is_asked() {
            std::thread::sleep(Duration::from_millis(10));
        }
        match stop.is_asked() {
            true => Err(Deaf::Stopped),
            false => Ok(self.says.clone()),
        }
    }
}

/// A second of humming, as the microphone would hand it over.
fn humming(ticks: usize) -> Vec<Tick> {
    // Both ears of a tick say the same thing, so it holds twice its samples.
    let of_a_tick = SILENCE.len() / 2;
    (0..ticks)
        .map(|n| {
            let mut tick = SILENCE;
            for (at, sample) in tick.iter_mut().enumerate() {
                let at = (n * of_a_tick + at / 2) as f32;
                let turn = at / RATE as f32 * 440.0 * std::f32::consts::TAU;
                *sample = turn.sin() * 0.3;
            }
            tick
        })
        .collect()
}

/// A voice note of about a second, as a file on the disk.
fn note(dir: &Path) -> PathBuf {
    let mut recording = Recording::new();
    for tick in humming(100) {
        recording.hear(&tick);
    }
    write(dir, "голосовое 1с.ogg", &recording.finish().unwrap())
}

/// Somebody with a voice note in their chat and whatever they read it with.
struct Chat {
    home: Home,
    core: Core,
    note: BlobHash,
    _dir: tempfile::TempDir,
}

async fn chat(speech: Arc<dyn Speech>) -> Chat {
    let home = Home::new();
    let mut config = home.config(&[]);
    config.speech = speech;
    let core = Core::create(config, "Друзья", "Аня").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    send(&core, vec![note(dir.path())]).await;
    let note = messages(&core).await.pop().unwrap().files.remove(0).hash;
    Chat {
        home,
        core,
        note,
        _dir: dir,
    }
}

impl Chat {
    /// The same computer again, with another program for the notes.
    async fn again(self, speech: Arc<dyn Speech>) -> Chat {
        let mut config = self.home.config(&[]);
        config.speech = speech;
        self.core.stop().await;
        let core = Core::open(config).await.unwrap().unwrap();
        Chat { core, ..self }
    }
}

/// Pressing a button that cannot work has to end in words, not in waiting.
#[tokio::test(flavor = "multi_thread")]
async fn a_computer_with_nothing_to_listen_with_says_so() {
    let chat = chat(Arc::new(Deafness)).await;
    assert_eq!(chat.core.heard(chat.note), None);
    let said = chat.core.hear_out(chat.note, Stop::new()).await;
    assert_eq!(said, Err(Deaf::Nothing));
    assert_eq!(chat.core.heard(chat.note), None, "nothing was written down");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_said_is_listened_to_once_and_written_down() {
    let fake = Fake::saying("привет, я сегодня опоздаю");
    let chat = chat(fake.clone()).await;
    let said = chat.core.hear_out(chat.note, Stop::new()).await;
    assert_eq!(said.as_deref(), Ok("привет, я сегодня опоздаю"));
    assert_eq!(fake.asked(), 1);
    let heard = fake.sizes()[0] as f32 / RATE as f32;
    assert!((0.9..=1.01).contains(&heard), "a second of it, not {heard}");

    // From now on everybody reads what lies beside the note.
    let written = chat.core.heard(chat.note);
    assert_eq!(written.as_deref(), Some("привет, я сегодня опоздаю"));
    let again = chat.core.hear_out(chat.note, Stop::new()).await;
    assert_eq!(again.as_deref(), Ok("привет, я сегодня опоздаю"));
    assert_eq!(fake.asked(), 1, "nobody listened to it a second time");

    // And a new start does not begin it anew either.
    let slow = Fake::slow();
    let chat = chat.again(slow.clone()).await;
    let after = chat.core.hear_out(chat.note, Stop::new()).await;
    assert_eq!(after.as_deref(), Ok("привет, я сегодня опоздаю"));
    assert_eq!(slow.asked(), 0);
}

/// Minutes are long enough for somebody to stop wanting it.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_changes_their_mind_halfway_is_not_made_to_wait() {
    let slow = Fake::slow();
    let chat = chat(slow.clone()).await;
    let stop = Stop::new();
    let listening = chat.core.hear_out(chat.note, stop.clone());
    let changing_their_mind = async {
        eventually("it has begun", || async { slow.asked() == 1 }).await;
        stop.ask();
    };
    let (said, ()) = tokio::join!(listening, changing_their_mind);
    assert_eq!(said, Err(Deaf::Stopped));
    assert_eq!(chat.core.heard(chat.note), None, "half a text is nothing");

    // Asking again afterwards is not held against anybody.
    let fake = Fake::saying("а теперь дослушали");
    let chat = chat.again(fake.clone()).await;
    let said = chat.core.hear_out(chat.note, Stop::new()).await;
    assert_eq!(said.as_deref(), Ok("а теперь дослушали"));
    let written = chat.core.heard(chat.note);
    assert_eq!(written.as_deref(), Some("а теперь дослушали"));
}
