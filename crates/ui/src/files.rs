//! Files that a person gives to the window.

use std::path::{Path, PathBuf};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{Context, PathPromptOptions, Task, Window};

use crate::look::face::Unfit;
use crate::words::group as say;

/// Photos are smaller, and a film chosen by mistake would fill the memory.
const LARGEST_PICTURE: u64 = 64 << 20;

enum Wanted {
    File,
    Files,
    Folder,
}

/// Asks for one file. Nothing happens if the person changes their mind.
pub fn choose<V: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, PathBuf, &mut Window, &mut Context<V>) + 'static,
) {
    ask(Wanted::File, window, cx, one(then));
}

pub fn choose_many<V: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<PathBuf>, &mut Window, &mut Context<V>) + 'static,
) {
    ask(Wanted::Files, window, cx, then);
}

pub fn choose_folder<V: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, PathBuf, &mut Window, &mut Context<V>) + 'static,
) {
    ask(Wanted::Folder, window, cx, one(then));
}

fn one<V>(
    then: impl FnOnce(&mut V, PathBuf, &mut Window, &mut Context<V>),
) -> impl FnOnce(&mut V, Vec<PathBuf>, &mut Window, &mut Context<V>) {
    |view, files, window, cx| {
        if let Some(file) = files.into_iter().next() {
            then(view, file, window, cx);
        }
    }
}

fn ask<V: 'static>(
    wanted: Wanted,
    window: &Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<PathBuf>, &mut Window, &mut Context<V>) + 'static,
) {
    let directories = matches!(wanted, Wanted::Folder);
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: !directories,
        directories,
        multiple: matches!(wanted, Wanted::Files),
        prompt: None,
    });
    cx.spawn_in(window, async move |view, cx| {
        if let Ok(Ok(Some(files))) = chosen.await {
            let _ = view.update_in(cx, |view, window, cx| then(view, files, window, cx));
        }
    })
    .detach();
}

/// Makes of a photo what is needed, or tells why it cannot. It takes a second or
/// two, and whoever drops the task does not need the picture any more.
pub fn picture<V: 'static, T: Send + 'static>(
    file: PathBuf,
    prepare: fn(&[u8]) -> Result<T, Unfit>,
    window: &Window,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Option<T>, &mut Window, &mut Context<V>) + 'static,
) -> Task<()> {
    let prepared = cx
        .background_executor()
        .spawn(async move { read(&file, prepare) });
    cx.spawn_in(window, async move |view, cx| {
        let prepared = prepared.await;
        let _ = view.update_in(cx, |view, window, cx| {
            let prepared = prepared.map_err(|why| {
                window.push_notification(Notification::error(why), cx);
            });
            then(view, prepared.ok(), window, cx);
        });
    })
}

pub fn read<T>(file: &Path, prepare: fn(&[u8]) -> Result<T, Unfit>) -> Result<T, &'static str> {
    let size = std::fs::metadata(file).map_err(|_| say::NOT_READ)?.len();
    if size > LARGEST_PICTURE {
        return Err(say::TOO_LARGE);
    }
    let bytes = std::fs::read(file).map_err(|_| say::NOT_READ)?;
    prepare(&bytes).map_err(sorry)
}

pub fn sorry(why: Unfit) -> &'static str {
    match why {
        Unfit::NotAPicture => say::NOT_A_PICTURE,
        Unfit::TooLarge => say::TOO_LARGE,
    }
}
