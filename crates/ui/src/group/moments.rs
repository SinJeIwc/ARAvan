//! What happens in the chat and how it looks while it happens.

use aravan_protocol::{ChannelId, EventId};
use gpui_kit::assets::IconName;
use gpui_kit::base::{MotionReveal, TestSupportExt as _};
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, Hsla, SpringConfig, div, linear_color_stop, linear_gradient, relative,
};

use super::cargo::Load;
use super::{GroupScreen, id};
use crate::look::{self, dp};
use crate::motion::{Motion, sprung};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Moment {
    /// A message has come while the person is here.
    Arrived(EventId),
    Deleted(EventId),
    /// There is more to read in that channel.
    Counted(ChannelId),
    /// The camel is at the end of its way.
    Carried(Load),
    /// Somebody has put or taken this reaction.
    Reacted(EventId, u64),
    /// It was the person themselves, and the emojis fly.
    Burst(EventId, u64),
    /// The person has come to this message, and its light goes on.
    Lit(EventId),
    Dimmed(EventId),
    Sent,
    /// Another channel is open.
    Turned,
    PanelOpened,
    /// Another picture is before the eyes.
    Leafed,
}

const ARRIVAL: SpringConfig = SpringConfig::new(300., 24., 1.);
const POP: SpringConfig = SpringConfig::new(260., 12., 1.);
const TURN: SpringConfig = SpringConfig::new(190., 24., 1.);
/// Does not swing: it would open a gap at the edge of the window.
const OPENING: SpringConfig = SpringConfig::new(300., 35., 1.);
const ARROW: SpringConfig = SpringConfig::new(300., 26., 1.);

impl GroupScreen {
    pub fn along(&self, moment: Moment, spring: SpringConfig, cx: &App) -> Option<f32> {
        let seconds = self.moments.since(&moment, cx)?;
        Some(sprung(spring, seconds))
    }

    /// The row makes room for itself and comes from below, and light runs
    /// over it.
    pub fn arriving(&self, row: Div, message: EventId, light: Hsla, cx: &App) -> AnyElement {
        let moment = Moment::Arrived(message);
        let Some(there) = self.along(moment, ARRIVAL, cx) else {
            return row.into_any_element();
        };
        let bright = look::taste(cx).motion.allowed(cx) == Motion::All;
        let seconds = self.moments.since(&moment, cx).filter(|_| bright);
        let row = row.relative().top(dp(18. * (1. - there)));
        let row = row.opacity(come(there));
        let row = div()
            .relative()
            .w_full()
            .child(row)
            .children(seconds.map(|seconds| sweep(message, light, seconds)));
        let id = id("arrival", &message.0);
        MotionReveal::new(id, there, row.into_any_element()).into_any_element()
    }

    /// How much of a message is seen while it or its channel comes.
    pub fn presence(&self, message: EventId, cx: &App) -> f32 {
        let there = self.along(Moment::Arrived(message), ARRIVAL, cx);
        let turned = self.along(Moment::Turned, TURN, cx);
        there.map_or(1., come) * turned.map_or(1., |there| turned_to(aside(there)))
    }

    /// What is left of a deleted message comes in from the side.
    pub fn fading<T: Styled>(&self, words: T, message: EventId, cx: &App) -> T {
        match self.along(Moment::Deleted(message), ARRIVAL, cx) {
            Some(there) => words.left(dp(14. * (there - 1.))).opacity(there.min(1.)),
            None => words,
        }
    }

    /// The feed comes from where its channel is in the list.
    pub fn turning(&self, feed: Div, cx: &App) -> Div {
        let Some(there) = self.along(Moment::Turned, TURN, cx) else {
            return feed;
        };
        let aside = aside(there);
        let feed = feed.relative().left(dp(aside * self.side));
        feed.opacity(turned_to(aside))
    }

    /// The panel comes from behind the edge of the window.
    pub fn panel_opening(&self, panel: Div, cx: &App) -> Div {
        match self.along(Moment::PanelOpened, OPENING, cx) {
            Some(there) => panel.left(dp((super::PANEL + 12.) * (1. - there))),
            None => panel,
        }
    }

    /// Next to its usual size.
    pub fn size_of_count(&self, channel: ChannelId, cx: &App) -> f32 {
        let there = self.along(Moment::Counted(channel), POP, cx);
        there.map_or(1., |there| 0.2 + 0.8 * there)
    }

    /// It flies away with the message, and the next one takes its place.
    pub fn arrow(&self, cx: &App) -> Option<AnyElement> {
        let there = self.along(Moment::Sent, ARROW, cx)?;
        let arrow = |up: f32| {
            let icon = Icon::from(IconName::ArrowUp).size(dp(16.));
            div().absolute().top(dp(-26. * up)).child(icon)
        };
        let window = div()
            .relative()
            .size(dp(16.))
            .child(arrow(there))
            .child(arrow(there - 1.));
        Some(window.into_any_element())
    }
}

fn come(there: f32) -> f32 {
    (there * 1.4).min(1.)
}

/// How far from its place the feed is.
fn aside(there: f32) -> f32 {
    46. * (1. - there)
}

fn turned_to(aside: f32) -> f32 {
    (1. - aside / 60.).clamp(0., 1.)
}

fn sweep(message: EventId, light: Hsla, seconds: f32) -> impl IntoElement {
    const WIDTH: f32 = 0.46;
    let way = (seconds / 0.95).min(1.);
    let light = light.opacity(0.26 * (way * std::f32::consts::PI).sin());
    let half = |from: Hsla, to: Hsla| {
        let light = linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.));
        div().flex_1().h_full().bg(light)
    };
    div()
        .id(id("sweep", &message.0))
        .test_support()
        .absolute()
        .top_0()
        .bottom_0()
        .left(relative(WIDTH * (3.3 * way - 1.)))
        .w(relative(WIDTH))
        .flex()
        .child(half(light.opacity(0.), light))
        .child(half(light, light.opacity(0.)))
}
