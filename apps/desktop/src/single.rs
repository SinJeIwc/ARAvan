//! One program per folder: when it is started again, the first one shows its
//! window. They find each other through a door with a name made of the folder.

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::timeout;

use self::door::Door;

/// What is said at the door. Silence means nothing is needed.
const SHOW: u8 = b'!';
const LEAVE: u8 = b'.';
const PATIENCE: Duration = Duration::from_secs(1);

pub enum Claim {
    /// Gets a call every time somebody wants something from us.
    First(UnboundedReceiver<Call>),
    Second,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Call {
    /// Show the window.
    Show,
    /// End the program.
    Leave,
}

/// If the program is running already, `show` asks it for its window.
pub fn claim(folder: &Path, show: bool) -> io::Result<Claim> {
    std::fs::create_dir_all(folder)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let word = show.then_some(SHOW);
    let Some(door) = runtime.block_on(Door::open(folder, word))? else {
        return Ok(Claim::Second);
    };
    let (calls, inbox) = unbounded_channel();
    std::thread::Builder::new()
        .name("door".into())
        .spawn(move || runtime.block_on(door.answer(calls)))?;
    Ok(Claim::First(inbox))
}

/// The same, but the other program is about to end, so it is worth waiting.
pub fn wait(folder: &Path, patience: Duration) -> io::Result<Claim> {
    let end = Instant::now() + patience;
    loop {
        match claim(folder, false) {
            // On its way out it may already not answer.
            Ok(Claim::Second) | Err(_) if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(200));
            }
            claimed => return claimed,
        }
    }
}

/// Asks the program of this folder to end. Returns false if it is still there
/// when the patience is over.
pub fn leave(folder: &Path, patience: Duration) -> io::Result<bool> {
    if !folder.exists() {
        return Ok(true);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let end = Instant::now() + patience;
    loop {
        // The door is free when nobody is behind it any more.
        if let Ok(Some(_)) = runtime.block_on(Door::open(folder, Some(LEAVE))) {
            return Ok(true);
        }
        if Instant::now() >= end {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Returns false when nobody needs the calls any more.
async fn listen(mut visitor: impl AsyncRead + Unpin, calls: &UnboundedSender<Call>) -> bool {
    // A visitor who comes and says nothing must not hold the door.
    match timeout(PATIENCE, visitor.read_u8()).await {
        Ok(Ok(SHOW)) => calls.send(Call::Show).is_ok(),
        Ok(Ok(LEAVE)) => calls.send(Call::Leave).is_ok(),
        _ => !calls.is_closed(),
    }
}

#[cfg(windows)]
mod door {
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};

    use super::*;

    const BUSY: i32 = 231;

    pub struct Door {
        name: String,
        next: NamedPipeServer,
    }

    impl Door {
        /// `None` when somebody else is behind this door. They hear the word.
        pub async fn open(folder: &Path, word: Option<u8>) -> io::Result<Option<Door>> {
            let name = name(folder)?;
            let mut options = ServerOptions::new();
            match options.first_pipe_instance(true).create(&name) {
                Ok(next) => Ok(Some(Door { name, next })),
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    knock(&name, word).await?;
                    Ok(None)
                }
                Err(e) => Err(e),
            }
        }

        pub async fn answer(mut self, calls: UnboundedSender<Call>) {
            while self.next.connect().await.is_ok() {
                let Ok(next) = ServerOptions::new().create(&self.name) else {
                    return;
                };
                let visitor = std::mem::replace(&mut self.next, next);
                if !listen(visitor, &calls).await {
                    return;
                }
            }
        }
    }

    async fn knock(name: &str, word: Option<u8>) -> io::Result<()> {
        let mut tries = 20;
        let mut visitor = loop {
            match ClientOptions::new().read(false).open(name) {
                Err(e) if e.raw_os_error() == Some(BUSY) && tries > 0 => {
                    tries -= 1;
                    tokio::time::sleep(PATIENCE / 20).await;
                }
                other => break other?,
            }
        };
        if let Some(word) = word {
            visitor.write_u8(word).await?;
            visitor.flush().await?;
        }
        Ok(())
    }

    fn name(folder: &Path) -> io::Result<String> {
        let folder = folder.canonicalize()?.to_string_lossy().to_lowercase();
        let letters: Vec<char> = folder.chars().collect();
        // The end of a path says more than its beginning.
        let end = &letters[letters.len().saturating_sub(200)..];
        let plain = end
            .iter()
            .map(|&c| if c.is_alphanumeric() { c } else { '-' });
        Ok(format!(r"\\.\pipe\aravan-{}", plain.collect::<String>()))
    }
}

#[cfg(unix)]
mod door {
    use tokio::net::{UnixListener, UnixStream};

    use super::*;

    pub struct Door(UnixListener);

    impl Door {
        /// `None` when somebody else is behind this door. They hear the word.
        pub async fn open(folder: &Path, word: Option<u8>) -> io::Result<Option<Door>> {
            let path = folder.join("door");
            match UnixListener::bind(&path) {
                Err(e) if e.kind() == io::ErrorKind::AddrInUse => {}
                opened => return opened.map(|listener| Some(Door(listener))),
            }
            match UnixStream::connect(&path).await {
                Ok(mut visitor) => {
                    if let Some(word) = word {
                        visitor.write_u8(word).await?;
                    }
                    Ok(None)
                }
                // Left by a program that was killed.
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                    std::fs::remove_file(&path)?;
                    UnixListener::bind(&path).map(|listener| Some(Door(listener)))
                }
                Err(e) => Err(e),
            }
        }

        pub async fn answer(self, calls: UnboundedSender<Call>) {
            while let Ok((visitor, _)) = self.0.accept().await {
                if !listen(visitor, &calls).await {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(claim: io::Result<Claim>) -> UnboundedReceiver<Call> {
        match claim.unwrap() {
            Claim::First(calls) => calls,
            Claim::Second => panic!("nobody else is here"),
        }
    }

    /// A busy computer may take its time.
    async fn is_called(calls: &mut UnboundedReceiver<Call>) -> bool {
        timeout(PATIENCE * 20, calls.recv()).await == Ok(Some(Call::Show))
    }

    #[tokio::test]
    async fn second_start_calls_the_first() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().to_path_buf();
        let start = |place: std::path::PathBuf, show| {
            // As in another program, away from the clock of this test.
            tokio::task::spawn_blocking(move || claim(&place, show))
        };
        let mut calls = first(start(place.clone(), true).await.unwrap());
        for _ in 0..3 {
            let second = start(place.clone(), true).await.unwrap();
            assert!(matches!(second.unwrap(), Claim::Second));
            assert!(is_called(&mut calls).await);
        }
        // Started by the computer while it is already running.
        let quiet = start(place, false).await.unwrap();
        assert!(matches!(quiet.unwrap(), Claim::Second));
        assert!(timeout(PATIENCE / 2, calls.recv()).await.is_err());
    }

    #[test]
    fn whoever_waits_gets_the_door() {
        let folder = tempfile::tempdir().unwrap();
        let old = tokio::runtime::Runtime::new().unwrap();
        let door = old.block_on(Door::open(folder.path(), None)).unwrap();
        assert!(door.is_some());
        let place = folder.path().to_path_buf();
        let new = std::thread::spawn(move || wait(&place, Duration::from_secs(20)));
        // A program that is ending keeps the door for a while, and does not
        // answer.
        std::thread::sleep(Duration::from_millis(500));
        assert!(!new.is_finished());
        drop(door);
        drop(old);
        let _held = first(new.join().unwrap());
        // If it never ends, the new one gives up.
        let given_up = wait(folder.path(), Duration::from_millis(300)).unwrap();
        assert!(matches!(given_up, Claim::Second));
    }

    /// Whoever removes the program from the computer has to end it first.
    #[test]
    fn program_can_be_asked_to_leave() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().to_path_buf();
        assert!(leave(&place, PATIENCE).unwrap(), "nobody is here");
        assert!(leave(&place.join("nobody"), PATIENCE).unwrap());
        let mut calls = first(claim(&place, true));
        let asking = std::thread::spawn({
            let place = place.clone();
            move || leave(&place, Duration::from_secs(20))
        });
        assert_eq!(calls.blocking_recv(), Some(Call::Leave));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!asking.is_finished(), "it is still here");
        // Nobody listens any more, and the door goes.
        drop(calls);
        assert!(asking.join().unwrap().unwrap());

        let _deaf = first(claim(&place, false));
        assert!(!leave(&place, Duration::from_millis(300)).unwrap());
    }

    #[test]
    fn other_folders_have_their_own_program() {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let _one = first(claim(one.path(), true));
        let _two = first(claim(&two.path().join("новая папка"), true));
    }

    #[cfg(unix)]
    #[test]
    fn stale_socket_does_not_block_the_start() {
        let folder = tempfile::tempdir().unwrap();
        drop(std::os::unix::net::UnixListener::bind(folder.path().join("door")).unwrap());
        assert!(folder.path().join("door").exists());
        first(claim(folder.path(), true));
    }
}
