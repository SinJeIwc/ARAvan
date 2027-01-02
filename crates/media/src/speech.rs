//! Speech into text, for whoever cannot listen to a voice note right now.
//!
//! Nothing here understands speech itself. The work is done by a program that
//! the person puts on their computer on their own, and all we do is hand it a
//! file and read what it printed. That keeps the promise that the recognition
//! happens on this computer and nowhere else, and it costs the project neither
//! a dependency nor a line of `unsafe`: a library for this is a wrapper around
//! C, and whoever does not want the transcripts installs nothing.
//!
//! It takes minutes for a long note, so whoever calls [`Speech::hear`] does it
//! away from anything that has to answer a person, and can ask it to stop.

use std::ffi::OsStr;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use crate::voice::RATE;

/// What the programs want: one channel at 16 kHz, which is what speech
/// recognition has been trained on for years.
const HEARD_RATE: u32 = 16_000;

/// How many of our samples make one of theirs.
const EVERY: usize = RATE / HEARD_RATE as usize;

/// How often a running program is looked at, to see whether it is done or
/// whether the person has changed their mind.
const LOOK: Duration = Duration::from_millis(100);

/// Why there is no text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Deaf {
    /// There is no program on this computer to do it with.
    Nothing,
    /// The person has changed their mind halfway.
    Stopped,
    /// The program ran and found no words at all.
    Silent,
    /// It could not be started, or it gave up. What it said about it stays
    /// out of this: the text of a message must not travel through our
    /// troubles, and a program may print anything into either of its mouths.
    Broke(String),
}

impl fmt::Display for Deaf {
    fn fmt(&self, page: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Deaf::Nothing => page.write_str("there is nothing here to turn speech into text"),
            Deaf::Stopped => page.write_str("it was stopped halfway"),
            Deaf::Silent => page.write_str("no words were heard in it"),
            Deaf::Broke(why) => write!(page, "the program for it did not work: {why}"),
        }
    }
}

impl std::error::Error for Deaf {}

/// A way to say that the text is not needed any more. Whoever does the work
/// looks at it now and then and stops as soon as it is asked.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn new() -> Stop {
        Stop::default()
    }

    pub fn ask(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_asked(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Turning what was said into words. Which one of these is used is the
/// person's choice, and a test puts its own in their place.
pub trait Speech: Send + Sync {
    /// Whether there is anything here to do it with at all. When there is
    /// not, the window has something honest to say before it makes anybody
    /// wait.
    fn is_here(&self) -> bool;

    /// The sound is one channel at [`RATE`], as a note gives it. Takes as
    /// long as it takes, which is minutes for a long note.
    fn hear(&self, sound: &[f32], stop: &Stop) -> Result<String, Deaf>;
}

/// No program, no text. This is what a computer without one gets.
pub struct Deafness;

impl Speech for Deafness {
    fn is_here(&self) -> bool {
        false
    }

    fn hear(&self, _: &[f32], _: &Stop) -> Result<String, Deaf> {
        Err(Deaf::Nothing)
    }
}

/// A program outside of ARAvan, started with the recording and read from its
/// standard output.
///
/// `{file}` in the arguments becomes the path of the recording, and
/// `{folder}` the folder it lies in, which some of these programs want for
/// the files they write beside their answer.
pub struct Program {
    path: PathBuf,
    arguments: Vec<String>,
}

/// The names looked for in the path, and what to ask them. Only programs that
/// need no model file of their own are here: one that we find and then cannot
/// run would be worse than one we never found.
const KNOWN: &[(&str, &[&str])] = &[(
    "whisper",
    &[
        "--language",
        "ru",
        "--output_format",
        "txt",
        "--output_dir",
        "{folder}",
        "{file}",
    ],
)];

impl Program {
    pub fn new(path: PathBuf, arguments: Vec<String>) -> Program {
        Program { path, arguments }
    }

    /// What the person wrote in the settings: the program and its arguments,
    /// separated by spaces, with quotes around whatever has a space in it.
    /// `None` when there is nothing there.
    pub fn said(line: &str) -> Option<Program> {
        let mut words = words(line).into_iter();
        let path = words.next()?;
        Some(Program::new(PathBuf::from(path), words.collect()))
    }

    /// Looks for a program we know in the folders of the given path, which is
    /// what `PATH` holds.
    pub fn found_in(path: &OsStr) -> Option<Program> {
        for (name, arguments) in KNOWN {
            for folder in std::env::split_paths(path) {
                if let Some(found) = try_names(&folder, name) {
                    let arguments = arguments.iter().map(|it| (*it).to_owned());
                    return Some(Program::new(found, arguments.collect()));
                }
            }
        }
        None
    }

    /// The same in the path of this computer.
    pub fn found() -> Option<Program> {
        Program::found_in(&std::env::var_os("PATH")?)
    }
}

impl Speech for Program {
    fn is_here(&self) -> bool {
        true
    }

    fn hear(&self, sound: &[f32], stop: &Stop) -> Result<String, Deaf> {
        if stop.is_asked() {
            return Err(Deaf::Stopped);
        }
        let folder = Folder::new().map_err(broke)?;
        let file = folder.path.join("note.wav");
        let said = folder.path.join("said.txt");
        std::fs::write(&file, wave(sound)).map_err(broke)?;
        let written = std::fs::File::create(&said).map_err(broke)?;
        let fill = |it: &String| {
            let it = it.replace("{file}", &file.to_string_lossy());
            it.replace("{folder}", &folder.path.to_string_lossy())
        };
        let mut running = Command::new(&self.path);
        running
            .args(self.arguments.iter().map(fill))
            .current_dir(&folder.path)
            .stdin(Stdio::null())
            .stdout(Stdio::from(written))
            // Whatever it grumbles about is not ours to pass on.
            .stderr(Stdio::null())
            // Russian words come out as nonsense when the program writes
            // them in whatever the system calls its own letters, and into a
            // file it always writes rather than to a screen. So we say which
            // letters we want before it starts.
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUTF8", "1");
        // Ours is a window program, and a child of it would otherwise flash
        // a black console over the game for as long as it runs.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;

            const NO_WINDOW: u32 = 0x0800_0000;
            running.creation_flags(NO_WINDOW);
        }
        let mut running = running.spawn().map_err(broke)?;
        loop {
            if stop.is_asked() {
                // It may have finished in the meantime, and then this is a
                // child that is already gone.
                let _ = running.kill();
                let _ = running.wait();
                return Err(Deaf::Stopped);
            }
            match running.try_wait().map_err(broke)? {
                Some(how) if how.success() => break,
                Some(how) => return Err(Deaf::Broke(format!("it ended with {how}"))),
                None => std::thread::sleep(LOOK),
            }
        }
        // Whatever it wrote is words, not bytes we can check: a program may
        // print in any letters its system uses, and a strange one in the
        // middle is not worth throwing away a whole transcript for.
        let printed = std::fs::read(&said).map_err(broke)?;
        let heard = clean(&String::from_utf8_lossy(&printed));
        match heard.is_empty() {
            true => Err(Deaf::Silent),
            false => Ok(heard),
        }
    }
}

fn broke(e: io::Error) -> Deaf {
    Deaf::Broke(e.kind().to_string())
}

/// A folder of its own for every run, so that two of them cannot take each
/// other's file. It goes away with what is in it.
struct Folder {
    path: PathBuf,
}

impl Folder {
    fn new() -> io::Result<Folder> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("aravan-speech-{}-{n}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path)?;
        Ok(Folder { path })
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Our sound as a plain wave file at [`HEARD_RATE`]: that is all these
/// programs take, and the header of it is forty-four bytes.
fn wave(sound: &[f32]) -> Vec<u8> {
    let quieter = quieter(sound);
    let bytes = 2 * quieter.len() as u32;
    let mut file = Vec::with_capacity(44 + bytes as usize);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + bytes).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    // Plain samples, one channel.
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&HEARD_RATE.to_le_bytes());
    file.extend_from_slice(&(HEARD_RATE * 2).to_le_bytes());
    file.extend_from_slice(&2u16.to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&bytes.to_le_bytes());
    for sample in quieter {
        let loud = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        file.extend_from_slice(&loud.to_le_bytes());
    }
    file
}

/// Three of our samples make one of theirs. They are averaged rather than
/// dropped: the average alone already silences everything around 16 kHz, and
/// speech has almost nothing left that high anyway.
fn quieter(sound: &[f32]) -> Vec<f32> {
    let every = sound.as_chunks::<EVERY>().0;
    every
        .iter()
        .map(|some| some.iter().sum::<f32>() / EVERY as f32)
        .collect()
}

/// What the program printed, as words. These programs put the time of every
/// piece before it, and that is not part of what somebody said.
fn clean(printed: &str) -> String {
    let mut said = String::new();
    for line in printed.lines() {
        let line = line.trim_start_matches('\u{feff}').trim();
        let line = match line.strip_prefix('[') {
            Some(rest) => match rest.split_once(']') {
                Some((time, rest)) if is_time(time) => rest.trim(),
                _ => line,
            },
            None => line,
        };
        if line.is_empty() {
            continue;
        }
        if !said.is_empty() {
            said.push(' ');
        }
        said.push_str(line);
    }
    said
}

/// Whether what stood in the brackets was a time and not the beginning of
/// somebody's sentence.
fn is_time(inside: &str) -> bool {
    let is_clock = |part: &str| {
        let part = part.trim();
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_digit() || ":.,".contains(c))
    };
    match inside.split_once("-->") {
        Some((from, to)) => is_clock(from) && is_clock(to),
        None => is_clock(inside),
    }
}

/// A command line as a person writes it. Quotes hold a name with spaces in it
/// together.
fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for letter in line.chars() {
        match letter {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// A program on Windows is a name with an ending, and the person writing the
/// settings does not think about that.
fn try_names(folder: &Path, name: &str) -> Option<PathBuf> {
    let endings: &[&str] = match cfg!(windows) {
        true => &["exe", "cmd", "bat", ""],
        false => &[""],
    };
    for ending in endings {
        let path = match *ending {
            "" => folder.join(name),
            ending => folder.join(format!("{name}.{ending}")),
        };
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that every computer has, with a line for it to print.
    fn echoes(what: &str) -> Program {
        match cfg!(windows) {
            true => Program::new("cmd".into(), vec!["/c".into(), format!("echo {what}")]),
            false => Program::new(
                "/bin/sh".into(),
                vec!["-c".into(), format!("echo '{what}'")],
            ),
        }
    }

    fn hum(seconds: f32) -> Vec<f32> {
        let count = (seconds * RATE as f32) as usize;
        (0..count)
            .map(|at| {
                let turn = at as f32 / RATE as f32 * 440.0 * std::f32::consts::TAU;
                turn.sin() * 0.5
            })
            .collect()
    }

    #[test]
    fn a_computer_without_a_program_says_so_instead_of_making_anybody_wait() {
        assert!(!Deafness.is_here());
        let said = Deafness.hear(&hum(1.0), &Stop::new());
        assert_eq!(said, Err(Deaf::Nothing));
    }

    /// Plain letters, because `cmd` prints in the letters of the system and
    /// not in ours. What a real program says in Russian goes through
    /// [`clean`], which has its own test.
    #[test]
    fn what_a_program_prints_is_what_was_said() {
        let said = echoes("hello there").hear(&hum(0.1), &Stop::new());
        assert_eq!(said.as_deref(), Ok("hello there"));
    }

    #[test]
    fn a_program_that_prints_nothing_heard_nothing() {
        let quiet = match cfg!(windows) {
            true => Program::new("cmd".into(), vec!["/c".into(), "type nul".into()]),
            false => Program::new("/bin/sh".into(), vec!["-c".into(), "true".into()]),
        };
        assert_eq!(quiet.hear(&hum(0.1), &Stop::new()), Err(Deaf::Silent));
    }

    #[test]
    fn a_program_that_is_not_there_is_not_a_reason_to_fall() {
        let missing = Program::new("no-such-program-anywhere".into(), vec![]);
        let said = missing.hear(&hum(0.1), &Stop::new());
        assert!(matches!(said, Err(Deaf::Broke(_))), "{said:?}");
    }

    #[test]
    fn whoever_has_changed_their_mind_gets_no_text() {
        let stop = Stop::new();
        stop.ask();
        let said = echoes("привет").hear(&hum(0.1), &stop);
        assert_eq!(said, Err(Deaf::Stopped));
    }

    /// The programs say when every piece of it was spoken. That is not part
    /// of the message.
    #[test]
    fn the_time_before_a_piece_is_not_part_of_it() {
        let printed = "\
[00:00.000 --> 00:02.000]  Привет, как дела?

[00:02.000 --> 00:04.500]  Я тебе потом напишу.
";
        assert_eq!(clean(printed), "Привет, как дела? Я тебе потом напишу.");
    }

    /// A sentence of somebody's that begins with a bracket is not a time.
    #[test]
    fn a_bracket_that_is_not_a_time_stays() {
        assert_eq!(clean("[смеётся] да"), "[смеётся] да");
        assert_eq!(clean("[00:01.000] вот"), "вот");
    }

    #[test]
    fn a_wave_says_what_is_in_it() {
        let file = wave(&hum(1.0));
        assert!(file.starts_with(b"RIFF"));
        assert_eq!(&file[8..12], b"WAVE");
        let rate = u32::from_le_bytes(file[24..28].try_into().unwrap());
        assert_eq!(rate, HEARD_RATE, "that is the only rate they take");
        let channels = u16::from_le_bytes(file[22..24].try_into().unwrap());
        assert_eq!(channels, 1);
        let bits = u16::from_le_bytes(file[34..36].try_into().unwrap());
        assert_eq!(bits, 16);
        let bytes = u32::from_le_bytes(file[40..44].try_into().unwrap());
        assert_eq!(bytes as usize, HEARD_RATE as usize * 2, "a second of it");
        assert_eq!(file.len(), 44 + bytes as usize);
    }

    #[test]
    fn a_loud_voice_does_not_turn_into_a_crackle() {
        let too_loud: Vec<f32> = (0..RATE).map(|at| 4.0 * (at % 2) as f32 - 2.0).collect();
        let file = wave(&too_loud);
        let samples = file[44..].as_chunks::<2>().0;
        let samples = samples.iter().map(|two| i16::from_le_bytes(*two));
        assert!(samples.into_iter().all(|it| it.abs() < i16::MAX));
    }

    #[test]
    fn a_line_from_the_settings_becomes_a_program() {
        let said = Program::said("  whisper-cli -m \"C:/models/my model.bin\" -f {file}  ");
        let said = said.expect("there is a program in it");
        assert_eq!(said.path, PathBuf::from("whisper-cli"));
        assert_eq!(
            said.arguments,
            ["-m", "C:/models/my model.bin", "-f", "{file}"]
        );
        assert!(Program::said("   ").is_none(), "nothing is nothing");
    }

    #[test]
    fn a_program_is_found_in_the_path_and_nowhere_else() {
        let folder = Folder::new().expect("a folder of our own");
        let empty = std::env::join_paths([&folder.path]).expect("a path");
        assert!(Program::found_in(&empty).is_none());
        let name = match cfg!(windows) {
            true => "whisper.exe",
            false => "whisper",
        };
        std::fs::write(folder.path.join(name), b"not really").expect("a file");
        let found = Program::found_in(&empty).expect("it lies right there");
        assert_eq!(found.path, folder.path.join(name));
        assert!(
            found.arguments.iter().any(|it| it.contains("{file}")),
            "it is told which file to listen to"
        );
    }
}
