//! The same picture that Explorer shows.

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use image::DynamicImage;
use windows::Storage::FileProperties::{ThumbnailMode, ThumbnailOptions, ThumbnailType};
use windows::Storage::StorageFile;
use windows::Storage::Streams::DataReader;
use windows::core::{HSTRING, Result};

use super::{PATIENCE, SIDE};

const MAX_BYTES: u64 = 64 * 1024 * 1024;

pub fn cover(film: PathBuf) -> Option<DynamicImage> {
    let (tell, told) = mpsc::channel();
    // If the system never answers, only this thread waits for it.
    let ask = move || drop(tell.send(picture(&HSTRING::from(film.as_path()))));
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
