//! The soundboard is a folder. Whatever WAVE files the person puts there
//! become the buttons, so there is nothing to set up and nothing to forget.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use aravan_core::board::Sample;

/// Inside the folder where everything else of ours lives.
const FOLDER: &str = "sounds";
/// More than this would not fit under the room, and a soundboard that long
/// is a folder anyway.
const MOST: usize = 24;

/// Every WAVE file in the folder, by name and by where it lies. The name is
/// what the person sees; the path is how we find it again. A folder that is
/// not there yet is simply empty.
fn waves(data: &Path) -> Vec<(String, PathBuf)> {
    let Ok(folder) = std::fs::read_dir(data.join(FOLDER)) else {
        return Vec::new();
    };
    let named = |file: std::fs::DirEntry| {
        let path = file.path();
        let wave = path.extension()?.eq_ignore_ascii_case("wav");
        let name = path.file_stem()?.to_str()?.to_owned();
        (wave && path.is_file()).then_some((name, path))
    };
    let mut found: Vec<(String, PathBuf)> = folder.flatten().filter_map(named).collect();
    found.sort();
    found.truncate(MOST);
    found
}

/// What lies in the folder, without the `.wav` and in the order they are
/// shown.
pub fn look(data: &Path) -> Vec<String> {
    waves(data).into_iter().map(|(name, _)| name).collect()
}

/// Reads one of them, ready to play. We look the name up in the folder
/// rather than build a path out of it: the file may be `Drum.WAV`, and on
/// Linux and macOS no `Drum.wav` would be found. That also leaves no way for
/// a name to become a path out of the folder.
///
/// Whatever we cannot read is not played and nothing is said about it: the
/// person put that file there themselves and can see it.
pub fn read(data: &Path, name: &str) -> Option<Arc<Sample>> {
    let (_, path) = waves(data).into_iter().find(|(known, _)| known == name)?;
    let bytes = std::fs::read(path).ok()?;
    Sample::read(&bytes).ok().map(Arc::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with these files in it, and nothing else.
    fn folder(files: &[&str]) -> tempfile::TempDir {
        let data = tempfile::tempdir().expect("a folder to play in");
        let sounds = data.path().join(FOLDER);
        std::fs::create_dir_all(&sounds).unwrap();
        for file in files {
            std::fs::write(sounds.join(file), b"not a sound, but a file").unwrap();
        }
        data
    }

    #[test]
    fn a_folder_that_is_not_there_is_empty() {
        let nowhere = tempfile::tempdir().unwrap();
        assert!(look(nowhere.path()).is_empty());
    }

    #[test]
    fn only_waves_are_shown_and_in_order() {
        let data = folder(&["horn.wav", "note.txt", "Drum.WAV", "clap.wav"]);
        assert_eq!(look(data.path()), ["Drum", "clap", "horn"]);
    }

    #[test]
    fn there_is_an_end_to_how_many_are_shown() {
        let many: Vec<String> = (0..MOST + 5).map(|n| format!("sound {n:02}.wav")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let data = folder(&many);
        assert_eq!(look(data.path()).len(), MOST);
    }

    #[test]
    fn a_file_that_is_not_a_sound_is_not_played() {
        let data = folder(&["horn.wav"]);
        assert!(read(data.path(), "horn").is_none(), "it is only text");
    }

    /// Windows does not care how the `.wav` is written, and Linux and macOS
    /// do. Whatever is shown must be playable on all three.
    #[test]
    fn a_name_is_found_however_the_wav_is_written() {
        let data = folder(&["Drum.WAV"]);
        assert_eq!(look(data.path()), ["Drum"]);
        // Only the reading of the file fails, and it got that far.
        assert!(read(data.path(), "Drum").is_none(), "it is only text");
        assert!(read(data.path(), "drum").is_none(), "a name is not a guess");
    }

    #[test]
    fn a_name_that_is_not_there_is_not_played() {
        let data = folder(&["horn.wav"]);
        assert!(read(data.path(), "drum").is_none());
    }

    /// A name is a name, never a way out of the folder.
    #[test]
    fn a_name_with_a_path_in_it_is_refused() {
        let data = folder(&["horn.wav"]);
        for name in ["", "..", "../horn", "..\\horn", "sounds/horn", "a/../../b"] {
            assert!(read(data.path(), name).is_none(), "{name}");
        }
    }
}
