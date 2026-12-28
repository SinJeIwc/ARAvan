//! Files that will go with the next message.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use aravan_protocol::{ChannelId, MAX_ATTACHMENTS};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, App, ClipboardEntry, ClipboardItem, Context, DispatchPhase, Div, ExternalPaths,
    FontWeight, MouseMoveEvent, ObjectFit, PlatformInput, RenderImage, SharedString, Window,
    canvas, div, img,
};
use jiff::ZonedDateTime;

use super::GroupScreen;
use crate::files;
use crate::guise::{Finery, Layer};
use crate::hint::alarm;
use crate::link::{Command, Enclosure};
use crate::look::face::{small, snapshot};
use crate::look::{Look, dp, gives_way};
use crate::words::files as say;

#[derive(Clone)]
pub struct Attachment {
    what: What,
    name: SharedString,
    /// For those pictures that are not too large to look into.
    picture: Option<Arc<RenderImage>>,
    /// What it is, if it is not what the name says.
    disguise: Option<&'static str>,
}

#[derive(Clone)]
enum What {
    Ready(Enclosure),
    /// A picture of this number, which is still being made.
    Coming(u64),
}

impl Attachment {
    fn file(path: PathBuf) -> Attachment {
        let name = path.file_name().unwrap_or(path.as_os_str());
        Attachment {
            name: name.to_string_lossy().into_owned().into(),
            what: What::Ready(Enclosure::File(path)),
            picture: None,
            disguise: None,
        }
    }

    pub fn unmask(&mut self, path: &Path, danger: &'static str) {
        if self.path() == Some(path) {
            self.disguise = Some(danger);
        }
    }

    fn path(&self) -> Option<&Path> {
        match &self.what {
            What::Ready(Enclosure::File(path)) => Some(path),
            _ => None,
        }
    }

    pub fn ready(&self) -> Option<Enclosure> {
        match &self.what {
            What::Ready(what) => Some(what.clone()),
            What::Coming(_) => None,
        }
    }

    pub fn is_coming(&self, picture: u64) -> bool {
        matches!(self.what, What::Coming(number) if number == picture)
    }
}

/// Lies over the talk while files are being held above it.
pub fn drop_here(finery: &Finery, cx: &App) -> impl IntoElement + use<> {
    let accent = cx.theme().primary;
    let sign = v_flex()
        .absolute()
        .inset_0()
        .p(dp(14.))
        .invisible()
        // Only what may be under the mouse is told about the files, and a
        // group may.
        .group("sign")
        .group_drag_over::<ExternalPaths>("chat", |style| style.visible())
        .child(finery.cover(Layer::Group))
        .child(
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(dp(12.))
                .rounded(cx.theme().radius_lg)
                .border_2()
                .border_dashed()
                .border_color(accent)
                .bg(cx.theme().popover.opacity(0.94))
                .text_size(dp(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    Icon::new(IconName::Paperclip)
                        .size(dp(30.))
                        .text_color(accent),
                )
                .child(say::DROP),
        );
    div()
        .absolute()
        .inset_0()
        .child(canvas(|_, _, _| (), |_, (), window, _| wake_the_mouse(window)).size_0())
        .child(sign)
}

/// While a person types, GPUI takes the mouse for asleep, and a file dragged
/// from another window does not wake it: it would fall through.
fn wake_the_mouse(window: &mut Window) {
    window.on_mouse_event(|event: &MouseMoveEvent, phase, window, cx| {
        let sleeps = window.last_input_was_keyboard() && cx.has_active_drag();
        if phase == DispatchPhase::Capture && sleeps {
            let moved = PlatformInput::MouseMove(event.clone());
            window.defer(cx, move |window, cx| {
                window.dispatch_event(moved, cx);
            });
        }
    });
}

fn is_picture(path: &Path) -> bool {
    let kind = path.extension().and_then(|kind| kind.to_str());
    let kinds = ["png", "jpg", "jpeg", "webp", "gif"];
    kind.is_some_and(|kind| kinds.contains(&&*kind.to_lowercase()))
}

impl GroupScreen {
    pub fn ask_for_files(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(channel) = self.channel else { return };
        files::choose_many(window, cx, move |this, files, window, cx| {
            this.attach_files(channel, files, window, cx);
        });
    }

    pub fn attach_files(
        &mut self,
        channel: ChannelId,
        files: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pictures: Vec<_> = files
            .iter()
            .filter(|file| is_picture(file))
            .cloned()
            .collect();
        let files = files.into_iter().map(Attachment::file).collect();
        self.attach(channel, files, window, cx);
        // One after another, because a photo takes a lot of memory.
        cx.spawn(async move |screen, cx| {
            for path in pictures {
                let file = path.clone();
                let reading = cx
                    .background_executor()
                    .spawn(async move { files::read(&file, small).ok() });
                let Some(picture) = reading.await else {
                    continue;
                };
                let told = screen.update(cx, |screen, cx| {
                    for file in screen.composer.all_files().flatten() {
                        if file.path() == Some(&path) {
                            file.picture = Some(picture.clone());
                        }
                    }
                    cx.notify();
                });
                if told.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn attach(
        &mut self,
        channel: ChannelId,
        mut new: Vec<Attachment>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_open = self.channel == Some(channel);
        if is_open && self.composer.is_editing() {
            window.push_notification(Notification::warning(say::FINISH_FIRST), cx);
            return;
        }
        let files = match is_open {
            true => &mut self.composer.files,
            false => self.composer.files_of(channel),
        };
        let room = MAX_ATTACHMENTS.saturating_sub(files.len());
        let too_many = new.len() > room;
        new.truncate(room);
        let paths = new.iter().filter_map(Attachment::path);
        let paths: Vec<_> = paths.map(Path::to_path_buf).collect();
        files.append(&mut new);
        if too_many {
            window.push_notification(Notification::warning(say::TOO_MANY), cx);
        }
        if is_open {
            let field = self.composer.field().clone();
            field.update(cx, |field, cx| field.focus(window, cx));
        }
        for path in paths {
            self.send(Command::LookInside(path));
        }
        cx.notify();
    }

    /// Whether it was something to attach. Words are for the field.
    pub fn paste(
        &mut self,
        what: &ClipboardItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(channel) = self.channel else {
            return false;
        };
        let entries = what.entries();
        let files = entries.iter().find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
            _ => None,
        });
        if let Some(files) = files.filter(|files| !files.is_empty()) {
            self.attach_files(channel, files, window, cx);
            return true;
        }
        // Programs for tables and texts put a picture there as well.
        if what.text().is_some_and(|text| !text.trim().is_empty()) {
            return false;
        }
        let image = entries.iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(image.bytes().to_vec()),
            _ => None,
        });
        let Some(image) = image else { return false };
        let number = self.composer.number();
        let coming = Attachment {
            what: What::Coming(number),
            name: say::snapshot(&ZonedDateTime::now()).into(),
            picture: None,
            disguise: None,
        };
        // It may be sent before it is ready.
        self.attach(channel, vec![coming], window, cx);
        let reading = cx
            .background_executor()
            .spawn(async move { snapshot(&image) });
        cx.spawn_in(window, async move |screen, cx| {
            let read = reading.await;
            let _ = screen.update_in(cx, |screen, window, cx| match read {
                Ok((png, picture)) => screen.snapshot_is_ready(number, &png.into(), &picture, cx),
                Err(why) => screen.lose_snapshot(number, files::sorry(why), window, cx),
            });
        })
        .detach();
        true
    }

    fn snapshot_is_ready(
        &mut self,
        number: u64,
        png: &Arc<[u8]>,
        picture: &Arc<RenderImage>,
        cx: &mut Context<Self>,
    ) {
        let waiting = self.composer.waits_for(number);
        for file in self.composer.all_files().flatten() {
            if file.is_coming(number) {
                file.what = What::Ready(Enclosure::Snapshot {
                    name: file.name.to_string(),
                    png: png.clone(),
                });
                file.picture = Some(picture.clone());
            }
        }
        if let Some(draft) = waiting {
            self.send_when_ready(draft);
        }
        cx.notify();
    }

    fn lose_snapshot(
        &mut self,
        number: u64,
        why: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let waiting = self.composer.waits_for(number);
        for files in self.composer.all_files() {
            files.retain(|file| !file.is_coming(number));
        }
        match waiting {
            Some(draft) => self.not_sent(draft, why.into(), window, cx),
            None => window.push_notification(Notification::error(why), cx),
        }
        cx.notify();
    }

    /// What is attached already, over the field.
    pub fn attached(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.composer.files.is_empty() || self.composer.is_editing() {
            return None;
        }
        let files = self.composer.files.iter().enumerate().map(|(at, file)| {
            let picture = match &file.picture {
                Some(picture) => div()
                    .id(("attached-picture", at))
                    .test_support()
                    .size_full()
                    .child(
                        img(picture.clone())
                            .size_full()
                            .rounded(dp(8.))
                            .object_fit(ObjectFit::Cover),
                    )
                    .into_any_element(),
                None => Icon::new(IconName::File)
                    .size(dp(18.))
                    .text_color(cx.theme().muted_foreground)
                    .into_any_element(),
            };
            let disguise = file.disguise.map(say::disguised);
            let label = match &disguise {
                Some(disguise) => format!("{}, {disguise}", file.name),
                None => file.name.to_string(),
            };
            let alarm = disguise.is_some().then(|| {
                let id = ("disguised", at).into();
                alarm(id, say::DISGUISE, say::DISGUISE_OWN, cx).anchor(Anchor::BottomCenter)
            });
            let disguise = disguise.map(|disguise| {
                div()
                    .truncate()
                    .text_size(dp(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(disguise)
            });
            h_flex()
                .id(("attached", at))
                .test_support()
                .aria_label(label)
                .flex_none()
                .max_w(dp(if alarm.is_some() { 330. } else { 230. }))
                .gap(dp(9.))
                .p(dp(5.))
                .rounded(cx.theme().radius)
                .bg(cx.theme().muted)
                .child(
                    div()
                        .size(dp(34.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(dp(8.))
                        .bg(cx.theme().faint().opacity(0.12))
                        .child(picture),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_size(dp(13.))
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(file.name.clone()),
                        )
                        .children(disguise),
                )
                .children(alarm)
                .child(
                    Button::new(("detach", at))
                        .active(gives_way)
                        .ghost()
                        .icon(IconName::X)
                        .size(dp(24.))
                        .tooltip(say::DETACH)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if at < this.composer.files.len() {
                                this.composer.files.remove(at);
                            }
                            cx.notify();
                        })),
                )
        });
        let files = h_flex()
            .w_full()
            .flex_wrap()
            .gap(dp(8.))
            .px(dp(10.))
            .pt(dp(10.))
            .children(files);
        Some(files)
    }
}
