//! What the program has been doing lately. It is kept in memory and goes to the
//! disk only if the person wants it or if the program breaks.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};

use tracing_subscriber::EnvFilter;

/// Enough for a day of an ordinary life.
const MOST: usize = 512 * 1024;
const CRASH: &str = "crash.txt";
const LAST_CRASH: &str = "last-crash.txt";

/// All copies write into the same diary.
#[derive(Clone, Default)]
pub struct Diary(Arc<Mutex<VecDeque<u8>>>);

impl Diary {
    /// Everything that the program tells about itself goes there from now on.
    pub fn begin() -> Diary {
        let diary = Diary::default();
        let writer = diary.clone();
        let _ = tracing_subscriber::fmt()
            .with_env_filter(EnvFilter::new("info,aravan_core=debug,aravan_media=debug"))
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .try_init();
        tracing::info!("ARAvan {} has started", env!("CARGO_PKG_VERSION"));
        diary
    }

    pub fn text(&self) -> String {
        let lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        told(&lines)
    }

    /// If the program breaks, it says why the next time it starts.
    pub fn expect_the_worst(&self, folder: PathBuf) {
        let (diary, usual) = (self.clone(), panic::take_hook());
        panic::set_hook(Box::new(move |panic| {
            diary.crash(&folder, &without_texts(&panic.to_string()));
            usual(panic);
        }));
    }

    fn crash(&self, folder: &Path, what: &str) {
        // Whoever writes into the diary now may be the one that has panicked.
        let lines = match self.0.try_lock() {
            Ok(lines) => told(&lines),
            Err(TryLockError::Poisoned(lines)) => told(&lines.into_inner()),
            Err(TryLockError::WouldBlock) => String::new(),
        };
        let version = env!("CARGO_PKG_VERSION");
        let _ = fs::write(
            folder.join(CRASH),
            format!("ARAvan {version}\n{what}\n\n{lines}"),
        );
    }
}

impl Write for Diary {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        let mut lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let extra = (lines.len() + line.len()).saturating_sub(MOST);
        if extra > 0 {
            let mut old = lines.iter().skip(extra - 1);
            let torn = old.position(|byte| *byte == b'\n');
            let gone = torn.map_or(lines.len(), |torn| extra + torn);
            lines.drain(..gone);
        }
        if line.len() <= MOST {
            lines.extend(line);
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn told(lines: &VecDeque<u8>) -> String {
    let (first, second) = lines.as_slices();
    String::from_utf8_lossy(&[first, second].concat()).into_owned()
}

/// Rust quotes the text that it could not cut, and that may be a message.
fn without_texts(panic: &str) -> String {
    panic[..panic.find(" of `").unwrap_or(panic.len())].into()
}

/// Whether the program broke the last time. Says so only once, but the story
/// stays for [`last_crash`].
pub fn has_crashed(folder: &Path) -> bool {
    fs::rename(folder.join(CRASH), folder.join(LAST_CRASH)).is_ok()
}

pub fn last_crash(folder: &Path) -> Option<String> {
    fs::read_to_string(folder.join(LAST_CRASH)).ok()
}

/// It is in a log now, and the next one will be about something else.
pub fn forget_the_crash(folder: &Path) {
    let _ = fs::remove_file(folder.join(LAST_CRASH));
}

/// Next to those that have been saved before.
pub fn save(folder: &Path, text: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let names = (1..).map(|number| match number {
        1 => "aravan-log.txt".into(),
        number => format!("aravan-log ({number}).txt"),
    });
    for path in names.map(|name| folder.join(name)) {
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            file => file?,
        };
        file.write_all(text.as_bytes())?;
        return Ok(path);
    }
    unreachable!("there are more numbers than files")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diary_forgets_the_oldest() {
        let mut diary = Diary::default();
        let line = |number: usize| format!("{number:>7} {}\n", "я".repeat(60));
        for number in 0..10_000 {
            diary.write_all(line(number).as_bytes()).unwrap();
        }
        let text = diary.text();
        assert!(text.len() <= MOST && text.len() > MOST - 200);
        assert!(text.ends_with(&line(9_999)));
        let first: usize = text.split_whitespace().next().unwrap().parse().unwrap();
        assert!(text.starts_with(&line(first)), "no torn lines");
        assert_eq!(text.lines().count(), 10_000 - first);

        diary.write_all(&vec![b'x'; 2 * MOST]).unwrap();
        assert!(diary.text().len() <= MOST);
    }

    #[test]
    fn crash_is_remembered_once() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        assert!(!has_crashed(folder) && last_crash(folder).is_none());
        let mut diary = Diary::default();
        diary.write_all("связь с другом\n".as_bytes()).unwrap();
        diary.crash(folder, "panicked at src/a.rs:1");
        assert!(has_crashed(folder));
        let crash = last_crash(folder).unwrap();
        assert!(crash.contains("src/a.rs:1") && crash.contains("связь с другом"));
        assert!(crash.contains(env!("CARGO_PKG_VERSION")));
        assert!(!has_crashed(folder), "the person knows about it");
        assert!(last_crash(folder).is_some());
    }

    #[test]
    fn crash_tells_no_texts() {
        let message = "встретимся у фонтана";
        let cuts: [fn(&str) -> &str; 2] = [|text| &text[..1], |text| &text[..500]];
        for cut in cuts {
            let panic = panic::catch_unwind(|| cut(message)).unwrap_err();
            let panic: &String = panic.downcast_ref().unwrap();
            let told = without_texts(panic);
            assert!(told.contains("byte") && !told.contains("фонтан"), "{told}");
        }
    }

    /// The panic may have come out of the diary itself.
    #[test]
    fn crash_does_not_wait_for_the_diary() {
        let folder = tempfile::tempdir().unwrap();
        let diary = Diary::default();
        let _writing = diary.0.lock().unwrap();
        diary.crash(folder.path(), "panicked");
        assert!(has_crashed(folder.path()));
        assert!(last_crash(folder.path()).unwrap().contains("panicked"));
    }

    #[test]
    fn older_logs_are_not_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("загрузки");
        let paths = ["один", "два", "три"].map(|text| save(&folder, text).unwrap());
        let names = paths.each_ref().map(|path| path.file_name().unwrap());
        assert_eq!(
            names,
            ["aravan-log.txt", "aravan-log (2).txt", "aravan-log (3).txt"]
        );
        assert_eq!(fs::read_to_string(&paths[1]).unwrap(), "два");
    }
}
