//! The way to an old message and back to the new ones.

use std::time::Duration;

use aravan_protocol::{ChannelId, EventId};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::*;
use gpui_kit::{Context, ListOffset, SpringConfig, Task, Window, div, px};

use super::feed::Change;
use super::moments::Moment;
use super::{Event, GroupScreen};
use crate::link::{Command, Message, Part};
use crate::look::{dp, gives_way};
use crate::words::group as say;

/// How long the message that the person was looking for is lit up.
const LIGHT: Duration = Duration::from_secs(4);
const DAWN: SpringConfig = SpringConfig::new(190., 28., 1.);

#[derive(Default)]
pub struct Way {
    /// Where the person goes. The page is still on its way.
    goal: Option<Goal>,
    lit: Option<EventId>,
    light: Option<Task<()>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Goal {
    Message(EventId),
    /// The end of the channel.
    News,
}

impl GroupScreen {
    pub fn go_to(
        &mut self,
        channel: ChannelId,
        message: EventId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut channels = self.group.channels.iter();
        if !channels.any(|known| known.id == channel) {
            return;
        }
        cx.emit(Event::Talk);
        let around = Command::Around { channel, message };
        if self.channel != Some(channel) {
            self.turn(channel, around, window, cx);
            self.way.goal = Some(Goal::Message(message));
        } else if self.feed.position(message).is_some() {
            self.way.goal = None;
            self.stop_at(message, cx);
        } else {
            self.way.goal = Some(Goal::Message(message));
            self.send(around);
        }
    }

    pub fn go_to_the_news(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channel else { return };
        self.way.goal = None;
        if self.feed.has_end() {
            return self.rows.update(cx, |rows, cx| rows.scroll_to_end(cx));
        }
        self.way.goal = Some(Goal::News);
        self.send(Command::Load { channel, count: 0 });
    }

    /// The person has turned to another channel.
    pub fn stop_going(&mut self) {
        self.way = Way::default();
    }

    /// Asks again for what is before the eyes.
    pub fn reload(&self, cx: &Context<Self>) {
        let Some(channel) = self.channel else { return };
        let messages = self.feed.messages();
        let count = messages.len();
        let top = self.rows.read(cx).logical_scroll_top().item_ix;
        let old = messages.get(top).or(messages.last());
        let old = old.filter(|_| !self.feed.has_end());
        self.send(match (self.way.goal, old) {
            (Some(Goal::Message(message)), _) => Command::Around { channel, message },
            (Some(Goal::News), _) => Command::Load { channel, count: 0 },
            (None, Some(old)) => Command::Around {
                channel,
                message: old.id,
            },
            (None, None) => Command::Load { channel, count },
        });
    }

    /// Puts a page of the open channel where it belongs.
    pub fn turn_page(
        &mut self,
        messages: Vec<Message>,
        whole: bool,
        part: Part,
        cx: &mut Context<Self>,
    ) {
        match part {
            Part::Last => {
                for change in self.feed.load(messages, whole) {
                    self.apply(change, cx);
                }
                if self.way.goal == Some(Goal::News) {
                    self.way.goal = None;
                    self.rows.update(cx, |rows, cx| rows.scroll_to_end(cx));
                }
            }
            Part::Older { before } => {
                let change = self.feed.load_older(before, messages, whole);
                self.apply(change, cx);
            }
            Part::Newer { after, last } => {
                let change = self.feed.load_newer(after, messages, last);
                self.apply(change, cx);
            }
            Part::Around { message, last } if self.way.goal == Some(Goal::Message(message)) => {
                self.way.goal = None;
                let change = self.feed.turn_to(messages, whole, last);
                self.apply(change, cx);
                self.stop_at(message, cx);
            }
            Part::Around { last, .. } => self.renew(messages, whole, last, cx),
        }
    }

    /// The same old page once more. The person does not lose their place.
    fn renew(&mut self, messages: Vec<Message>, whole: bool, last: bool, cx: &mut Context<Self>) {
        // Otherwise the person is not there any more.
        if self.way.goal.is_some() || !self.feed.loaded || self.feed.has_end() {
            return;
        }
        let top = self.rows.read(cx).logical_scroll_top();
        let row = self.feed.messages().get(top.item_ix);
        let row = row.or(self.feed.messages().last());
        let shown = row.map(|message| message.id);
        for change in self.feed.load_around(messages, whole, last) {
            let is_all = change == Change::All;
            self.apply(change, cx);
            let row = shown.and_then(|shown| self.feed.position(shown));
            if let Some(row) = row.filter(|_| is_all) {
                let top = ListOffset {
                    item_ix: row,
                    ..top
                };
                self.rows
                    .update(cx, |rows, cx| rows.scroll_to_offset(top, cx));
            }
        }
    }

    fn stop_at(&mut self, message: EventId, cx: &mut Context<Self>) {
        let Some(row) = self.feed.position(message) else {
            return;
        };
        let top = self.feed.with_some_before(row);
        self.rows
            .update(cx, |rows, cx| rows.scroll_to_item(top, cx));
        self.moments.begin(Moment::Lit(message), cx);
        self.way.lit = Some(message);
        self.way.light = Some(cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(LIGHT).await;
            let _ = screen.update(cx, |screen, cx| {
                screen.way.lit = None;
                screen.moments.begin(Moment::Dimmed(message), cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// From nothing to 1.
    pub fn light_on(&self, message: EventId, cx: &Context<Self>) -> Option<f32> {
        if self.way.lit == Some(message) {
            let there = self.along(Moment::Lit(message), DAWN, cx);
            return Some(there.map_or(1., |there| there.min(1.)));
        }
        let gone = self.along(Moment::Dimmed(message), DAWN, cx)?;
        Some((1. - gone).max(0.))
    }

    /// While the end of the channel is not here, scrolling does not lead there.
    pub fn way_back(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let is_past = self.feed.loaded && !self.feed.has_end();
        let button = is_past.then(|| {
            Button::new("to-the-new")
                .active(gives_way)
                .primary()
                .icon(IconName::ArrowDown)
                .label(say::TO_THE_END)
                .h(dp(36.))
                .px(dp(16.))
                .rounded(px(18.))
                .on_click(cx.listener(|this, _, _, cx| this.go_to_the_news(cx)))
        });
        button.map(|button| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(dp(12.))
                .flex()
                .justify_center()
                .child(button)
        })
    }
}
