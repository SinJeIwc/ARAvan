//! The shared album. Every event is a stop on the road of the caravan, so it
//! lies right on the landscape.

use std::sync::Arc;

use aravan_protocol::{ChannelId, Right};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, Entity, FontWeight, Pixels, Subscription, Window,
    canvas, div, px,
};

use crate::link::{Album, Group};
use crate::look::{self, dp, gives_way, solid};
use crate::scene::{Garland, Landscape};
use crate::words::stories as say;

pub struct Stories {
    landscape: Entity<Landscape>,
    group: Group,
    album: Option<Arc<Album>>,
    /// They are in the middle of the window, unless the settings lie there.
    is_open: bool,
    /// Something is drawn that moves together with the landscape.
    lively: bool,
    _watching: Subscription,
}

impl Stories {
    pub fn new(group: Group, landscape: Entity<Landscape>, cx: &mut Context<Self>) -> Stories {
        let watching = cx.observe(&landscape, |this: &mut Self, _, cx| {
            if this.lively {
                cx.notify();
            }
        });
        Stories {
            landscape,
            group,
            album: None,
            is_open: false,
            lively: false,
            _watching: watching,
        }
    }

    pub fn regroup(&mut self, group: Group, cx: &mut Context<Self>) {
        self.group = group;
        cx.notify();
    }

    pub fn tell(&mut self, album: Option<Arc<Album>>, cx: &mut Context<Self>) {
        self.album = album;
        if self.album.is_none() {
            self.close(cx);
        }
        cx.notify();
    }

    pub fn album(&self) -> Option<&Arc<Album>> {
        self.album.as_ref()
    }

    /// The channel of the album, if this is it.
    pub fn is_here(&self, channel: ChannelId) -> bool {
        self.album.as_ref().map(|album| album.channel) == Some(channel)
    }

    /// The channel that is being read, if they are open.
    pub fn shown(&self) -> Option<ChannelId> {
        let album = self.album.as_ref().filter(|_| self.is_open)?;
        Some(album.channel)
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.is_open = self.album.is_some();
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.is_open = false;
        self.lively = false;
        self.landscape
            .update(cx, |landscape, cx| landscape.title(None, cx));
        cx.notify();
    }

    fn may_make(&self) -> bool {
        self.group.is_heard() && self.group.may(Right::MakeStories)
    }

    /// Words lie right on the landscape, and it has to know where.
    fn measure(&self) -> impl IntoElement + use<> {
        let landscape = self.landscape.clone();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            // While the window is being drawn, nothing can ask to be redrawn.
            cx.defer(move |cx| {
                landscape.update(cx, |landscape, cx| landscape.title(Some(bounds), cx));
            });
        };
        canvas(measure, |_, _, _, _| ()).absolute().inset(px(0.))
    }

    fn new_story(&self, cx: &App) -> Option<Button> {
        let air = look::air(cx);
        let paint = air.button(cx).color(air.hover).foreground(air.text);
        let button = Button::new("new-story")
            .active(gives_way)
            .custom(paint)
            .bg(air.hover)
            .icon(IconName::Plus)
            .label(say::EVENT)
            .h(dp(38.))
            .px(dp(16.));
        self.may_make().then_some(button)
    }

    fn add(&self, cx: &App) -> Option<Button> {
        let air = look::air(cx);
        let button = solid("add-photos", (air.accent, air.on_accent), cx)
            .icon(IconName::ImagePlus)
            .label(say::ADD)
            .h(dp(38.))
            .px(dp(16.));
        self.group.is_heard().then_some(button)
    }

    fn head(&self, album: &Album, cx: &App) -> Div {
        let air = look::air(cx);
        let films = album.photos.iter().filter(|photo| photo.file.plays());
        let films = films.count();
        let all = album.photos.len();
        let title = div()
            .flex_none()
            .text_size(dp(24.))
            .line_height(dp(32.))
            .font_weight(FontWeight::BOLD)
            .child(say::STORIES);
        let count = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_color(air.muted)
            .children((all > 0).then(|| say::count(all - films, films)));
        let buttons = h_flex()
            .flex_none()
            .gap(dp(8.))
            .children(self.new_story(cx))
            .children(self.add(cx));
        h_flex()
            .relative()
            .flex_none()
            .h(dp(62.))
            .px(dp(16.))
            .gap(dp(16.))
            .child(self.measure())
            .child(title)
            .child(count)
            .children((all > 0).then_some(buttons))
    }

    /// Nobody has put anything here yet.
    fn invitation(&self, cx: &App) -> AnyElement {
        let landscape = self.landscape.read(cx);
        let garland = div()
            .w_full()
            .h(dp(120.))
            .child(Garland::new(landscape.time() as f32));
        let words = v_flex()
            .w(dp(460.))
            .max_w_full()
            .items_center()
            .gap(dp(8.))
            .p(dp(26.))
            .rounded(dp(24.))
            .bg(look::plate())
            .text_center()
            .child(
                div()
                    .text_size(dp(21.))
                    .line_height(dp(28.))
                    .font_weight(FontWeight::BOLD)
                    .child(say::EMPTY),
            )
            .child(
                div()
                    .line_height(dp(22.))
                    .text_color(look::air(cx).muted)
                    .child(say::EMPTY_ABOUT),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_center()
                    .pt(dp(10.))
                    .gap(dp(8.))
                    .children(self.new_story(cx))
                    .children(self.add(cx)),
            );
        v_flex()
            .id("album-empty")
            .test_support()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .items_center()
            .child(garland)
            .child(div().flex_1())
            .child(words.flex_none())
            .child(div().flex_1())
            .child(div().flex_1())
            .into_any_element()
    }
}

impl Render for Stories {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(album) = self.album.clone() else {
            return div();
        };
        let is_empty = album.stories.is_empty() && album.photos.is_empty();
        self.lively = is_empty;
        let inside = is_empty.then(|| self.invitation(cx));
        div().size_full().child(
            v_flex()
                .id("album")
                .test_support()
                .aria_label(say::STORIES)
                .size_full()
                .text_color(look::air(cx).text)
                .child(self.head(&album, cx))
                .children(inside),
        )
    }
}
