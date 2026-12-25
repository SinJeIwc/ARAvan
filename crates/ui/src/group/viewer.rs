//! One picture over the whole window.

use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::BlobHash;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Bounds, ClickEvent, Context, Corners, FocusHandle, FontWeight, KeyDownEvent,
    RenderImage, Subscription, Task, Window, canvas, div, px,
};

use super::GroupScreen;
use crate::link::{Command, Delivery, File, Then};
use crate::look::face::film;
use crate::look::{self, BAR, dp, gives_way};
use crate::motion::Motion;
use crate::words::files as say;

pub struct Viewer {
    file: File,
    /// The small one from the chat, until the file itself has been read.
    image: Arc<RenderImage>,
    is_whole: bool,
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
const LINE: f32 = 56.;

impl GroupScreen {
    pub fn view(&mut self, file: &File, window: &mut Window, cx: &mut Context<Self>) {
        let Some(image) = self.image_of(file) else {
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
            file: file.clone(),
            image,
            is_whole: false,
            frame: 0,
            focus,
            playing: None,
            _keeping: keeping,
        });
        // The answer comes when the file is here, even if that is much later.
        self.send(Command::See(file.hash));
        cx.notify();
    }

    pub fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = self.viewer.take() else {
            return;
        };
        if viewer.is_whole {
            // Otherwise it would stay in the memory of the video card.
            let _ = window.drop_image(viewer.image);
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
        let Some(viewer) = viewer.filter(|viewer| viewer.file.hash == file && !viewer.is_whole)
        else {
            return;
        };
        let reading = cx.background_executor().spawn(async move { film(&bytes) });
        viewer.playing = Some(cx.spawn_in(window, async move |screen, cx| {
            let Some(film) = reading.await else { return };
            let begun = screen.update(cx, |screen, cx| {
                if let Some(viewer) = &mut screen.viewer {
                    (viewer.image, viewer.is_whole) = (film.clone(), true);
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
        let air = look::air(cx);
        let icon = |id: &'static str, icon, what| {
            Button::new(id)
                .active(gives_way)
                .custom(air.button(cx))
                .icon(icon)
                .size(dp(36.))
                .tooltip(what)
        };
        let (shown, saved, wanted) = (viewer.file.clone(), viewer.file.clone(), viewer.file.hash);
        let what = match self.delivery(&viewer.file) {
            Delivery::Coming(come) => say::come(come, viewer.file.size),
            _ => say::size(viewer.file.size),
        };
        let deeds = match self.delivery(&viewer.file) {
            Delivery::Here => vec![
                icon("viewer-show", IconName::FolderOpen, say::SHOW)
                    .on_click(cx.listener(move |this, _, _, _| this.save(&shown, Then::Show))),
                icon("viewer-save", IconName::FolderDown, say::SAVE).on_click(
                    cx.listener(move |this, _, window, cx| this.save_somewhere(&saved, window, cx)),
                ),
            ],
            Delivery::Absent => vec![
                icon("viewer-fetch", IconName::Download, say::FETCH)
                    .on_click(cx.listener(move |this, _, _, _| this.send(Command::Fetch(wanted)))),
            ],
            _ => vec![],
        };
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
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(viewer.file.name.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(dp(13.))
                    .text_color(air.muted)
                    .child(what),
            )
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
        let pixels = match (viewer.is_whole, viewer.file.picture) {
            (false, Some(shape)) => shape.pixels,
            _ => {
                let size = image.size(0);
                let [width, height] = [size.width, size.height].map(|side| i32::from(side) as u32);
                (width, height)
            }
        };
        let [width, height] = [pixels.0, pixels.1].map(|side| side.max(1) as f32);
        let part = (wide / width).min(high / height).min(1.);
        let picture = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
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
        let viewed = div()
            .id("viewed")
            .test_support()
            .flex_none()
            .w(px((width * part).max(1.)))
            .h(px((height * part).max(1.)))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(picture);
        let viewer = v_flex()
            .id("viewer")
            .test_support()
            .aria_label(say::picture(&viewer.file.name))
            .track_focus(&viewer.focus)
            .on_key_down(cx.listener(|this, key: &KeyDownEvent, window, cx| {
                if key.keystroke.key == "escape" {
                    this.close_viewer(window, cx);
                    cx.stop_propagation();
                }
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
                    .flex_1()
                    .min_h_0()
                    .pb(margin)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(viewed),
            );
        Some(viewer.into_any_element())
    }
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
