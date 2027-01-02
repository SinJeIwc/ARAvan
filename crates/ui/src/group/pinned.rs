//! What friends hold at the top of a channel.

use aravan_protocol::{ChannelId, EventId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, FontWeight, SharedString, Window, div};

use super::messages::in_words;
use super::{GroupScreen, id};
use crate::link::{Command, Message};
use crate::look::{dp, gives_way};
use crate::words::group as say;

/// A taller strip would eat the talk, and nobody reads ten of them at once.
const SHOWN: usize = 3;

impl GroupScreen {
    /// The strip between the name of the channel and the talk. There is none
    /// while nothing is held.
    pub fn at_the_top(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let channel = self.channel?;
        if self.pinned.is_empty() {
            return None;
        }
        let left = self.pinned.len().saturating_sub(SHOWN);
        // The program hands them over oldest first, and the strip shows the
        // last few of them, newest at the top. Somebody who has just held a
        // message looks for it here, and in a channel that has been held in
        // all year the oldest three are the least of anybody's worries.
        let held: Vec<_> = self
            .pinned
            .iter()
            .rev()
            .take(SHOWN)
            .map(|held| self.held(channel, held, cx))
            .collect();
        let tail = div()
            .pl(dp(26.))
            .text_size(dp(12.))
            .text_color(cx.theme().muted_foreground)
            .child(say::pinned_left(left));
        Some(
            v_flex()
                .id("pinned")
                .test_support()
                .aria_label(say::PINNED)
                .flex_none()
                .mx(dp(16.))
                .mb(dp(6.))
                .p(dp(6.))
                .gap(dp(2.))
                .rounded(cx.theme().radius)
                .bg(cx.theme().muted)
                .children(held)
                .when(left > 0, |strip| strip.child(tail)),
        )
    }

    /// One held message in a single line. Pressing it goes to the message
    /// itself, wherever it is in the talk.
    fn held(
        &self,
        channel: ChannelId,
        held: &Message,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let message = held.id;
        let words = match &held.text {
            None => say::DELETED.into(),
            Some(text) => in_words(text, &held.files),
        };
        let said: SharedString = format!("{}: {}", self.name_of(held.author), words).into();
        h_flex()
            .id(id("pinned-message", &message.0))
            .test_support()
            .aria_label(said.clone())
            .h(dp(22.))
            .gap(dp(4.))
            .cursor_pointer()
            .active(gives_way)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.go_to(channel, message, window, cx);
            }))
            .child(
                div()
                    .flex_none()
                    .text_color(cx.theme().muted_foreground)
                    .child(Icon::new(IconName::Pin).size(dp(14.))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(dp(13.))
                    .line_height(dp(18.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(said),
            )
            .children(self.may_write().then(|| self.let_it_go(message, cx)))
    }

    /// A deleted message cannot be let go from its own menu, because it has
    /// none, so the strip carries the way out.
    fn let_it_go(&self, message: EventId, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new(id("unpin", &message.0))
            .active(gives_way)
            .ghost()
            .icon(IconName::PinOff)
            .size(dp(22.))
            .tooltip(say::UNPIN)
            .on_click(cx.listener(move |this, _, _, _| {
                this.send(Command::Pin {
                    message,
                    pinned: false,
                });
            }))
    }

    /// Holds a message at the top of its channel for everybody.
    pub(super) fn hold(&mut self, message: EventId, _: &mut Window, _: &mut Context<Self>) {
        self.send(Command::Pin {
            message,
            pinned: true,
        });
    }

    /// And lets it go again.
    pub(super) fn drop_it(&mut self, message: EventId, _: &mut Window, _: &mut Context<Self>) {
        self.send(Command::Pin {
            message,
            pinned: false,
        });
    }

    /// What the program has told about the top of a channel.
    pub fn hold_these(&mut self, messages: Vec<Message>, cx: &mut Context<Self>) {
        self.pinned = messages;
        cx.notify();
    }

    /// A message has changed, so the copy in the strip is stale. One that is
    /// not held any more leaves at once, without waiting for the program.
    pub fn held_anew(&mut self, message: &Message, cx: &mut Context<Self>) {
        let held = self.pinned.iter_mut().find(|held| held.id == message.id);
        let Some(held) = held else { return };
        *held = message.clone();
        self.pinned.retain(|held| held.pinned);
        cx.notify();
    }
}
