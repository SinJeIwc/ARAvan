//! One picture over the whole window, and the others of its message beside it.

use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{BlobHash, EventId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Corners, FocusHandle, FontWeight, KeyDownEvent,
    RenderImage, SharedString, SpringConfig, Subscription, Task, Window, canvas, div, px,
};
use jiff::ZonedDateTime;

use super::GroupScreen;
use super::feed::local;
use super::moments::Moment;
use crate::link::{Command, Delivery, File, Then};
use crate::look::face::film;
use crate::look::{self, BAR, dp, gives_way};
use crate::motion::Motion;
use crate::words::{self, files as say};

pub struct Viewer {
    message: EventId,
    /// All pictures and films of the message, and which of them is seen.
    files: Vec<File>,
    at: usize,
    /// The small one from the chat, until the file itself has been read.
    image: Option<Arc<RenderImage>>,
    is_whole: bool,
    /// Where this one has come from: from the right is 1.
    from: f32,
    /// Of a film.
    frame: usize,
    focus: FocusHandle,
    /// Reads the file and then shows one frame after another.
    playing: Option<Task<()>>,
    /// Nobody should type into what the picture hides.
    _keeping: Subscription,
}

/// Around the picture, in points.
const MARGIN: f32 = 28.;
const LINE: f32 = 62.;
/// How far another picture slides, in points.
const SLIDE: f32 = 90.;
const LEAF: SpringConfig = SpringConfig::new(320., 32., 1.);

impl Viewer {
    fn file(&self) -> &File {
        &self.files[self.at]
    }
}

impl GroupScreen {
    pub fn view(
        &mut self,
        message: EventId,
        file: BlobHash,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files = self.pictures_of(message, cx);
        let Some(at) = files.iter().position(|it| it.hash == file) else {
            return;
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let keeping = cx.on_focus_out(&focus, window, |this, _, window, cx| {
            if let Some(viewer) = &this.viewer
                && !viewer.focus.contains_focused(window, cx)
            {
                window.focus(&viewer.focus, cx);
            }
        });
        self.viewer = Some(Viewer {
            message,
            files,
            at,
            image: None,
            is_whole: false,
            from: 0.,
            frame: 0,
            focus,
            playing: None,
            _keeping: keeping,
        });
        self.look_at(at, window, cx);
    }

    fn pictures_of(&self, message: EventId, cx: &App) -> Vec<File> {
        let files = self.feed.get(message).map(|message| &message.files[..]);
        let files = files.unwrap_or_default().iter().cloned();
        files.filter(|file| self.is_picture(file, cx)).collect()
    }

    fn look_at(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let old = viewer.image.take().filter(|_| viewer.is_whole);
        (viewer.at, viewer.frame) = (at, 0);
        (viewer.is_whole, viewer.playing) = (false, None);
        let file = viewer.file().clone();
        if let Some(old) = old {
            // Otherwise it would stay in the memory of the video card.
            let _ = window.drop_image(old);
        }
        let small = self.image_of(&file, cx);
        if let Some(viewer) = &mut self.viewer {
            viewer.image = small;
        }
        if !file.plays() {
            // The answer comes when the file is here, even if that is much
            // later.
            self.send(Command::See(file.hash));
        }
        cx.notify();
    }

    fn leaf(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let at = match forward {
            true => (viewer.at + 1).min(viewer.files.len() - 1),
            false => viewer.at.saturating_sub(1),
        };
        if at != viewer.at {
            viewer.from = if forward { 1. } else { -1. };
            self.moments.begin(Moment::Leafed, cx);
            self.look_at(at, window, cx);
        }
    }

    /// Something is known about the files now that was not known before.
    pub fn look_again(&mut self, message: EventId, window: &mut Window, cx: &mut Context<Self>) {
        let files = self.pictures_of(message, cx);
        let viewer = self.viewer.as_mut();
        let Some(viewer) = viewer.filter(|viewer| viewer.message == message) else {
            return;
        };
        let seen = viewer.file().hash;
        match files.iter().position(|file| file.hash == seen) {
            Some(at) => (viewer.files, viewer.at) = (files, at),
            // It is no picture at all, or it is gone.
            None => self.close_viewer(window, cx),
        }
    }

    pub fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = self.viewer.take() else {
            return;
        };
        if let Some(image) = viewer.image.filter(|_| viewer.is_whole) {
            let _ = window.drop_image(image);
        }
        self.composer
            .field()
            .update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    /// The file itself is here.
    pub fn view_whole(
        &mut self,
        file: BlobHash,
        bytes: Arc<[u8]>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let viewer = self.viewer.as_mut();
        let Some(viewer) = viewer.filter(|viewer| viewer.file().hash == file && !viewer.is_whole)
        else {
            return;
        };
        let reading = cx.background_executor().spawn(async move { film(&bytes) });
        viewer.playing = Some(cx.spawn_in(window, async move |screen, cx| {
            let Some(film) = reading.await else { return };
            let begun = screen.update(cx, |screen, cx| {
                if let Some(viewer) = &mut screen.viewer {
                    (viewer.image, viewer.is_whole) = (Some(film.clone()), true);
                    cx.notify();
                }
                look::taste(cx).motion.allowed(cx) != Motion::Still
            });
            if film.frame_count() < 2 || !begun.unwrap_or(false) {
                return;
            }
            let mut frame = 0;
            loop {
                cx.background_executor().timer(lasts(&film, frame)).await;
                let shown = screen.update_in(cx, |screen, window, cx| {
                    if let Some(viewer) = &mut screen.viewer
                        && window.is_window_active()
                    {
                        frame = (frame + 1) % film.frame_count();
                        viewer.frame = frame;
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
        }));
    }

    pub fn viewer(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let viewer = self.viewer.as_ref()?;
        let file = viewer.file();
        let plays = file.plays();
        let air = look::air(cx);
        let icon = |id: &'static str, icon, what| {
            Button::new(id)
                .active(gives_way)
                .custom(air.button(cx))
                .icon(icon)
                .size(dp(36.))
                .tooltip(what)
        };
        let words = |id: &'static str, icon, what| {
            Button::new(id)
                .active(gives_way)
                .custom(air.button(cx).color(air.hover).foreground(air.text))
                .icon(icon)
                .label(what)
                .h(dp(36.))
                .px(dp(14.))
        };
        let (shown, saved, wanted) = (file.clone(), file.clone(), file.hash);
        let deeds = match self.delivery(file) {
            Delivery::Here => vec![
                icon("viewer-show", IconName::FolderOpen, say::SHOW)
                    .on_click(cx.listener(move |this, _, _, _| this.save(&shown, Then::Show))),
                words("viewer-save", IconName::Download, say::KEEP)
                    .on_click(cx.listener(move |this, _, _, _| this.save(&saved, Then::Stay))),
            ],
            Delivery::Absent => vec![
                words("viewer-fetch", IconName::Download, say::FETCH)
                    .on_click(cx.listener(move |this, _, _, _| this.send(Command::Fetch(wanted)))),
            ],
            _ => vec![],
        };
        let small = |words: SharedString| {
            div()
                .flex_none()
                .text_size(dp(13.))
                .text_color(air.muted)
                .child(words)
        };
        let where_is = (viewer.files.len() > 1).then(|| {
            let place: SharedString = say::place(viewer.at, viewer.files.len()).into();
            small(place.clone())
                .id("viewer-where")
                .test_support()
                .aria_label(place)
        });
        let come = match self.delivery(file) {
            Delivery::Coming(come) => Some(say::come(come, file.size)),
            Delivery::Waiting => Some(say::WAITS.into()),
            Delivery::Absent => Some(say::size(file.size)),
            Delivery::Here => None,
        };
        let said = self.feed.get(viewer.message);
        let author = said.map_or_else(SharedString::default, |said| self.name_of(said.author));
        let when = said.map(|said| {
            let today = ZonedDateTime::now().date();
            small(words::moment(&local(said.at.ms), today).into())
        });
        let about = v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(author),
            )
            .child(
                h_flex()
                    .gap(dp(12.))
                    .children(when)
                    .children(where_is)
                    .children(come.map(|come| small(come.into()))),
            );
        let line = h_flex()
            .id("viewer-line")
            .flex_none()
            .w_full()
            .h(dp(LINE))
            .px(dp(20.))
            .gap(dp(12.))
            .text_color(air.text)
            // A click beside a button is a mistake.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(about)
            .children(deeds)
            .child(
                icon("close-viewer", IconName::X, say::CLOSE)
                    .on_click(cx.listener(|this, _, window, cx| this.close_viewer(window, cx))),
            );
        let (image, frame) = (viewer.image.clone(), viewer.frame);
        let rem = window.rem_size();
        let room = window.viewport_size();
        let margin = dp(MARGIN).to_pixels(rem);
        let wide = f32::from(room.width - margin * 2.);
        let high = f32::from(room.height - (BAR.to_pixels(rem) + dp(LINE).to_pixels(rem) + margin));
        // The small one stands where the whole one will be.
        let told = file.picture.and_then(|shape| shape.pixels);
        let pixels = match (&image, told) {
            // There is nothing to see in it, only something to press.
            (None, _) if plays => (720, 405),
            (Some(image), None) => of_image(image),
            (Some(image), _) if viewer.is_whole => of_image(image),
            (_, Some(told)) => told,
            (None, None) => (1280, 720),
        };
        let [width, height] = [pixels.0, pixels.1].map(|side| side.max(1) as f32);
        let part = (wide / width).min(high / height).min(1.);
        let play = (plays && self.delivery(file) == Delivery::Here).then(|| {
            let played = file.clone();
            words("viewer-play", IconName::Play, say::PLAY)
                .on_click(cx.listener(move |this, _, _, _| this.save(&played, Then::Open)))
        });
        // There may be anything on its cover.
        let play = play.map(|play| match image.is_some() {
            true => play.bg(look::plate()),
            false => play,
        });
        let covered = image.is_some();
        let empty = (!covered).then(|| {
            let icon = if plays {
                IconName::Film
            } else {
                IconName::Image
            };
            let icon = Icon::from(icon).size(dp(54.)).text_color(air.faint);
            let name = div().max_w_full().truncate().child(file.name.clone());
            v_flex()
                .max_w_full()
                .items_center()
                .gap(dp(14.))
                .child(icon)
                .child(name)
        });
        let over = (plays || !covered).then(|| {
            v_flex()
                .absolute()
                .inset_0()
                .items_center()
                .justify_center()
                .gap(dp(14.))
                .p(dp(14.))
                .rounded(dp(14.))
                .when(!covered, |it| it.bg(look::darkness()))
                .text_color(air.muted)
                .children(empty)
                .children(play)
        });
        let picture = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let Some(image) = image else { return };
                // If the sender has lied about the size, it is seen whole all
                // the same.
                let size = image.size(frame).map(|side| i32::from(side) as f32);
                let part = (f32::from(bounds.size.width) / size.width)
                    .min(f32::from(bounds.size.height) / size.height);
                let place = Bounds::centered_at(bounds.center(), size.map(|side| px(side * part)));
                let _ = window.paint_image(place, place, Corners::default(), image, frame, false);
            },
        )
        .size_full();
        let there = self.along(Moment::Leafed, LEAF, cx).unwrap_or(1.);
        let viewed = div()
            .id("viewed")
            .test_support()
            .relative()
            .flex_none()
            .left(dp(SLIDE * viewer.from * (1. - there)))
            .opacity(there.clamp(0., 1.))
            .w(px((width * part).max(1.)))
            .h(px((height * part).max(1.)))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(div().absolute().inset_0().child(picture))
            .children(over);
        let arrow = |forward: bool| {
            let (id, icon, what) = match forward {
                true => ("viewer-next", IconName::ChevronRight, say::NEXT),
                false => ("viewer-back", IconName::ChevronLeft, say::BACK),
            };
            let paint = air.button(cx).color(look::plate()).foreground(air.text);
            let button = Button::new(id)
                .active(gives_way)
                .custom(paint)
                .bg(look::plate())
                .icon(icon)
                .size(dp(46.))
                .rounded_full()
                .tooltip(what)
                .on_click(cx.listener(move |this, _, window, cx| {
                    // Behind it a click closes the viewer.
                    cx.stop_propagation();
                    this.leaf(forward, window, cx);
                }));
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .map(|place| match forward {
                    true => place.right(dp(16.)),
                    false => place.left(dp(16.)),
                })
                .child(button)
        };
        let back = (viewer.at > 0).then(|| arrow(false));
        let next = (viewer.at + 1 < viewer.files.len()).then(|| arrow(true));
        let viewer = v_flex()
            .id("viewer")
            .test_support()
            .aria_label(say::picture(&file.name, plays))
            .track_focus(&viewer.focus)
            .on_key_down(cx.listener(|this, key: &KeyDownEvent, window, cx| {
                match &*key.keystroke.key {
                    "escape" => this.close_viewer(window, cx),
                    "left" => this.leaf(false, window, cx),
                    "right" => this.leaf(true, window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .occlude()
            .absolute()
            .inset_0()
            .bg(look::curtain())
            .on_click(cx.listener(|this, click: &ClickEvent, window, cx| {
                // The second one of those that have opened the picture.
                if click.click_count() < 2 {
                    this.close_viewer(window, cx);
                }
            }))
            .child(line)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .pb(margin)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(viewed)
                    .children(back)
                    .children(next),
            );
        Some(viewer.into_any_element())
    }
}

fn of_image(image: &RenderImage) -> (u32, u32) {
    let size = image.size(0);
    let [width, height] = [size.width, size.height].map(|side| i32::from(side) as u32);
    (width, height)
}

/// Some films ask to be shown faster than anybody can see, and browsers do not
/// believe them either.
fn lasts(film: &RenderImage, frame: usize) -> Duration {
    let asked = Duration::from(film.delay(frame));
    match asked <= Duration::from_millis(10) {
        true => Duration::from_millis(100),
        false => asked.min(Duration::from_secs(60)),
    }
}
