//! Files that a person gives to the window.

use std::path::{Path, PathBuf};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{Context, PathPromptOptions, Window};

use crate::look::face::Unfit;
use crate::words::group as say;

/// Photos are smaller, and a film chosen by mistake would fill the memory.
const LARGEST_PICTURE: u64 = 64 << 20;

/// Asks for one file. Nothing happens if the person changes their mind.
pub fn choose<V: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, PathBuf, &mut Window, &mut Context<V>) + 'static,
) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    cx.spawn_in(window, async move |view, cx| {
        if let Ok(Ok(Some(files))) = chosen.await
            && let Some(file) = files.into_iter().next()
        {
            let _ = view.update_in(cx, |view, window, cx| then(view, file, window, cx));
        }
    })
    .detach();
}

/// Makes of a photo what is needed, or tells why it cannot.
pub fn picture<V: 'static>(
    file: PathBuf,
    prepare: fn(&[u8]) -> Result<Vec<u8>, Unfit>,
    window: &Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<u8>, &mut Context<V>) + 'static,
) {
    let prepared = cx
        .background_executor()
        .spawn(async move { read(&file, prepare) });
    cx.spawn_in(window, async move |view, cx| {
        let prepared = prepared.await;
        let _ = view.update_in(cx, |view, window, cx| match prepared {
            Ok(picture) => then(view, picture, cx),
            Err(why) => window.push_notification(Notification::error(why), cx),
        });
    })
    .detach();
}

fn read(
    file: &Path,
    prepare: fn(&[u8]) -> Result<Vec<u8>, Unfit>,
) -> Result<Vec<u8>, &'static str> {
    let size = std::fs::metadata(file).map_err(|_| say::NOT_READ)?.len();
    if size > LARGEST_PICTURE {
        return Err(say::TOO_LARGE);
    }
    let bytes = std::fs::read(file).map_err(|_| say::NOT_READ)?;
    prepare(&bytes).map_err(|why| match why {
        Unfit::NotAPicture => say::NOT_A_PICTURE,
        Unfit::TooLarge => say::TOO_LARGE,
    })
}
