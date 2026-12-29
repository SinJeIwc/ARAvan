//! The same picture that Explorer shows.

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use image::DynamicImage;
use windows::Storage::FileProperties::{ThumbnailMode, ThumbnailOptions, ThumbnailType};
use windows::Storage::StorageFile;
use windows::Storage::Streams::DataReader;
use windows::core::{HRESULT, HSTRING, Result};

use super::{PATIENCE, SIDE};

const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// About a film that it cannot open the system says so at once. Whoever got no
/// cover after so much time has asked a busy computer.
const LONG: Duration = Duration::from_secs(1);
const PAUSE: Duration = Duration::from_millis(300);
/// `E_PENDING`, another word for being busy.
const PENDING: HRESULT = HRESULT(0x8000_000A_u32.cast_signed());

pub fn cover(film: PathBuf) -> Option<DynamicImage> {
    let (tell, told) = mpsc::channel();
    let film = HSTRING::from(film.as_path());
    // If the system never answers, only this thread waits for it.
    let ask = move || drop(tell.send(insist(LONG, || picture(&film))));
    thread::Builder::new().spawn(ask).ok()?;
    let picture = match told.recv_timeout(PATIENCE) {
        Ok(Ok(picture)) => picture?,
        Ok(Err(e)) => {
            tracing::warn!("the system has not made a cover: {e}");
            return None;
        }
        Err(_) => {
            tracing::warn!("the system thinks too long about a cover");
            return None;
        }
    };
    // A new one is a bitmap, and one that Explorer has shown before is a JPEG.
    image::load_from_memory(&picture).ok()
}

/// A busy system shows a player instead of the film, as if it could not open
/// it, and has the cover a little later.
fn insist(
    long: Duration,
    mut ask: impl FnMut() -> Result<Option<Vec<u8>>>,
) -> Result<Option<Vec<u8>>> {
    let end = Instant::now() + PATIENCE;
    loop {
        let begin = Instant::now();
        let answer = ask();
        let is_busy = match &answer {
            Ok(Some(_)) => false,
            Ok(None) => begin.elapsed() > long,
            Err(e) => e.code() == PENDING,
        };
        if !is_busy || Instant::now() > end {
            return answer;
        }
        thread::sleep(PAUSE);
    }
}

fn picture(film: &HSTRING) -> Result<Option<Vec<u8>>> {
    let film = StorageFile::GetFileFromPathAsync(film)?.join()?;
    let how = ThumbnailOptions::ResizeThumbnail;
    let cover = film.GetThumbnailAsync(ThumbnailMode::SingleItem, SIDE, how)?;
    let cover = cover.join()?;
    let size = cover.Size()?;
    // For what it cannot open the system has a picture of a player.
    if cover.Type()? != ThumbnailType::Image || size > MAX_BYTES {
        return Ok(None);
    }
    let reader = DataReader::CreateDataReader(&cover.GetInputStreamAt(0)?)?;
    let come = reader.LoadAsync(size as u32)?.join()?;
    let mut bytes = vec![0; come as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_millis(50);

    /// What a person gets if the system thinks so long before it answers so.
    fn told(answers: Vec<(Duration, Result<Option<Vec<u8>>>)>) -> (Option<Vec<u8>>, usize) {
        let (mut answers, mut asked) = (answers.into_iter(), 0);
        let told = insist(LONG, || {
            asked += 1;
            let (time, answer) = answers.next().expect("asked too often");
            thread::sleep(time);
            answer
        });
        (told.ok().flatten(), asked)
    }

    #[test]
    fn busy_system_is_asked_again() {
        let cover = || (Duration::ZERO, Ok(Some(vec![7])));
        assert_eq!(told(vec![cover()]), (Some(vec![7]), 1));
        assert_eq!(
            told(vec![(LONG * 2, Ok(None)), cover()]),
            (Some(vec![7]), 2)
        );
        let pending = || (Duration::ZERO, Err(PENDING.into()));
        assert_eq!(
            told(vec![pending(), pending(), cover()]),
            (Some(vec![7]), 3)
        );
    }

    #[test]
    fn honest_answer_is_believed_at_once() {
        assert_eq!(told(vec![(Duration::ZERO, Ok(None))]), (None, 1));
        let lost = HRESULT(0x8007_0002_u32.cast_signed());
        assert_eq!(told(vec![(LONG * 2, Err(lost.into()))]), (None, 1));
    }
}
