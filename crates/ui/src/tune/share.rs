//! A look in a file: to keep it, or to give it to a friend.

use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window};

use super::Tune;
use crate::files;
use crate::look::{self, Taste, dp, gives_way};
use crate::words::look as say;

const EXTENSION: &str = "aravan-look";
/// Ours takes less than a page.
const LARGEST: u64 = 64 << 10;

impl Tune {
    pub(super) fn share(&self, cx: &mut Context<Self>) -> AnyElement {
        let button = |id: &'static str, icon, label: &'static str| {
            Button::new(id)
                .active(gives_way)
                .icon(icon)
                .label(label)
                .h(dp(40.))
                .flex_1()
        };
        let save = button("save-look", IconName::Download, say::SAVE)
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        let open = button("open-look", IconName::FolderOpen, say::OPEN)
            .on_click(cx.listener(|_, _, window, cx| files::choose(window, cx, Self::wear)));
        h_flex()
            .gap(dp(8.))
            .child(save)
            .child(open)
            .into_any_element()
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = look::taste(cx).to_json();
        let name = format!("{}.{EXTENSION}", say::FILE);
        let folder = std::env::home_dir().unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn_in(window, async move |tune, cx| {
            let Ok(Ok(Some(file))) = chosen.await else {
                return;
            };
            let written = cx.background_executor();
            let written = written.spawn(async move { std::fs::write(named(file), text) });
            if written.await.is_err() {
                let _ = tune.update_in(cx, |_, window, cx| {
                    window.push_notification(Notification::error(say::NOT_SAVED), cx);
                });
            }
        })
        .detach();
    }

    /// A file that has been dropped here: a look or a picture.
    pub(super) fn take(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        match is_look(&file) {
            true => self.wear(file, window, cx),
            false => self.take_picture(file, window, cx),
        }
    }

    fn wear(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let read = cx.background_executor().spawn(async move { read(file) });
        cx.spawn_in(window, async move |tune, cx| {
            let read = read.await;
            let _ = tune.update_in(cx, |tune, window, cx| match read {
                Some(new) => {
                    tune.preparing = None;
                    look::change(cx, |taste| {
                        *taste = Taste {
                            // It has stayed with the friend.
                            picture: false,
                            // Not everybody can bear as much as the friend.
                            motion: taste.motion,
                            ..new
                        };
                    });
                    tune.follow(window, cx);
                }
                None => window.push_notification(Notification::error(say::NOT_A_LOOK), cx),
            });
        })
        .detach();
    }
}

/// The file may be from anybody and have anything in it.
fn read(file: PathBuf) -> Option<Taste> {
    let mut text = vec![];
    let mut file = File::open(file).ok()?.take(LARGEST + 1);
    file.read_to_end(&mut text).ok()?;
    if text.len() as u64 > LARGEST {
        return None;
    }
    Taste::shared(std::str::from_utf8(&text).ok()?)
}

fn is_look(file: &Path) -> bool {
    let extension = file.extension().unwrap_or_default().to_ascii_lowercase();
    extension == EXTENSION || extension == "json"
}

/// With our extension, if the person has not typed it. The system has not asked
/// whether that file may be replaced, so it has to be a new one.
fn named(file: PathBuf) -> PathBuf {
    if is_look(&file) {
        return file;
    }
    let numbered = |number: u32| {
        let mut name = file.file_name().unwrap_or_default().to_os_string();
        if number > 1 {
            name.push(format!(" {number}"));
        }
        name.push(format!(".{EXTENSION}"));
        file.with_file_name(name)
    };
    let mut names = (1..).map(numbered);
    names.find(|name| !name.exists()).unwrap_or(file)
}
