//! Emojis under a message, and choosing one.

use std::hash::{DefaultHasher, Hash, Hasher};

use aravan_protocol::EventId;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, App, Context, Div, FontWeight, SharedString, SpringConfig, WeakEntity, div,
};

use super::moments::Moment;
use super::{GroupScreen, id};
use crate::link::{Command, Message, Reaction};
use crate::look::{self, dp, gives_way};
use crate::motion::Motion;
use crate::words::reactions as say;

/// Friends need far fewer, and a program may send thousands.
const MOST: usize = 20;

const EMOJIS: [&str; 24] = [
    "👍", "❤️", "😂", "🔥", "😮", "😢", "🎉", "👀", "🤔", "🙏", "👏", "💪", "😎", "🥳", "😴", "🤯",
    "😡", "💀", "🫡", "🤝", "👎", "☕", "🍕", "🐫",
];

const LEAP: SpringConfig = SpringConfig::new(420., 13., 1.);
/// How many fly up.
const BITS: u32 = 13;

/// Where an emoji is being chosen.
#[derive(Clone, Copy, PartialEq)]
pub enum Choosing {
    For(EventId),
    /// For the last message, next to the field.
    AtTheField,
}

fn number(emoji: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    emoji.hash(&mut hasher);
    hasher.finish()
}

/// It should be one emoji, but it comes from the network.
fn shown(emoji: &str) -> String {
    let turns = |c: char| {
        matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2028}' | '\u{2029}' | '\u{2066}'..='\u{2069}')
    };
    let fine = emoji.chars().filter(|c| !c.is_control() && !turns(*c));
    let shown: String = fine.collect();
    match shown.trim().is_empty() {
        true => "?".into(),
        false => shown,
    }
}

impl GroupScreen {
    /// What has changed since the message was drawn the last time.
    pub fn notice_reactions(&mut self, old: &[Reaction], new: &Message, cx: &App) {
        let me = self.group.me;
        for reaction in &new.reactions {
            let old = old.iter().find(|old| old.emoji == reaction.emoji);
            let before = old.map_or(&[][..], |old| &old.by);
            if before == reaction.by {
                continue;
            }
            let emoji = number(&reaction.emoji);
            self.moments.begin(Moment::Reacted(new.id, emoji), cx);
            let is_ours = reaction.by.contains(&me) && !before.contains(&me);
            if is_ours && look::taste(cx).motion.allowed(cx) == Motion::All {
                self.moments.begin(Moment::Burst(new.id, emoji), cx);
            }
        }
    }

    fn react(&mut self, message: EventId, emoji: &str, cx: &mut Context<Self>) {
        let found = self.feed.get(message).filter(|_| self.may_write());
        let Some(found) = found else {
            return;
        };
        let mut reactions = found.reactions.iter();
        let is_there = reactions
            .any(|reaction| reaction.emoji == emoji && reaction.by.contains(&self.group.me));
        self.send(Command::React {
            message,
            emoji: emoji.into(),
            put: !is_there,
        });
        cx.notify();
    }

    pub fn reactions(&self, message: &Message, mine: bool, cx: &mut Context<Self>) -> Option<Div> {
        if message.reactions.is_empty() {
            return None;
        }
        let pills = message.reactions.iter().take(MOST).enumerate();
        let pills = pills.map(|(at, reaction)| self.pill(at, reaction, message.id, cx));
        let pills: Vec<_> = pills.collect();
        let line = h_flex()
            .id(id("reactions", &message.id.0))
            .w_full()
            .min_w_0()
            .flex_wrap()
            .gap(dp(6.))
            .pt(dp(6.))
            .pb(dp(2.))
            .when(mine, |line| line.justify_end())
            .children(pills);
        Some(div().w_full().child(line))
    }

    fn pill(
        &self,
        at: usize,
        reaction: &Reaction,
        message: EventId,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_ours = reaction.by.contains(&self.group.me);
        let emoji: SharedString = shown(&reaction.emoji).into();
        let who: Vec<_> = reaction.by.iter().map(|who| self.name_of(*who)).collect();
        let who: SharedString = who.join(", ").into();
        let count = reaction.by.len();
        let sign = number(&reaction.emoji);
        let there = self.along(Moment::Reacted(message, sign), LEAP, cx);
        let off = 1. - there.unwrap_or(1.);
        let burst = self.moments.since(&Moment::Burst(message, sign), cx);
        let accent = cx.theme().primary;
        let edge = match is_ours {
            true => accent.opacity(0.6),
            false => cx.theme().border,
        };
        let sent = reaction.emoji.clone();
        h_flex()
            .id(("reaction", at))
            .test_support()
            .aria_label(say::count(&emoji, count, &who))
            .aria_selected(is_ours)
            .relative()
            .flex_none()
            .h(dp(28.))
            .px(dp(10.))
            .gap(dp(6.))
            .rounded(dp(14.))
            .border_1()
            .border_color(edge)
            .bg(match is_ours {
                true => accent.opacity(0.22),
                false => cx.theme().muted,
            })
            .hover(|pill| pill.border_color(accent))
            .active(gives_way)
            .cursor_pointer()
            .text_size(dp(13.))
            .line_height(dp(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .tooltip(move |window, cx| Tooltip::new(who.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, _, cx| this.react(message, &sent, cx)))
            .child(
                div()
                    .h(dp(18.))
                    .min_w(dp(18.))
                    .max_w(dp(110.))
                    .truncate()
                    .text_center()
                    .text_size(dp(14. * (1. + 0.25 * off)))
                    .child(emoji.clone()),
            )
            .child(div().relative().top(dp(-7. * off)).child(count.to_string()))
            .children(burst.map(|seconds| flying(&emoji, sign, seconds)))
    }

    /// The button and what it opens.
    pub fn smile(&self, at: Choosing, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let screen = cx.weak_entity();
        let changed = screen.clone();
        let message = match at {
            Choosing::For(message) => Some(message),
            Choosing::AtTheField => self.last_message(),
        };
        let (name, button) = match at {
            Choosing::For(message) => {
                let button = Button::new(id("react", &message.0));
                let button = button.icon(IconName::FaceSlightlySmilingPlus);
                (id("choosing", &message.0), button)
            }
            Choosing::AtTheField => {
                let button = Button::new("react").icon(IconName::FaceSlightlySmiling);
                ("choosing".into(), button.size(dp(34.)))
            }
        };
        let button = button
            .ghost()
            .active(gives_way)
            .tooltip(say::REACT)
            .disabled(message.is_none());
        Popover::new(name)
            .anchor(Anchor::BottomRight)
            .trigger(button)
            .open(self.choosing == Some(at) && message.is_some())
            .on_open_change(move |open, _, cx| {
                let _ = changed.update(cx, |this, cx| {
                    this.choosing = open.then_some(at);
                    cx.notify();
                });
            })
            .content(move |_, _, _| choice(message, screen.clone()))
    }

    fn last_message(&self) -> Option<EventId> {
        let mut last = self.feed.messages().iter().rev();
        last.find(|message| message.text.is_some())
            .map(|message| message.id)
    }

    fn chosen(&mut self, message: Option<EventId>, emoji: &str, cx: &mut Context<Self>) {
        self.choosing = None;
        if let Some(message) = message {
            self.react(message, emoji, cx);
        }
        cx.notify();
    }
}

fn choice(message: Option<EventId>, screen: WeakEntity<GroupScreen>) -> impl IntoElement {
    let emojis = EMOJIS.into_iter().enumerate().map(move |(at, emoji)| {
        let screen = screen.clone();
        div()
            .id(("emoji", at))
            .test_support()
            .aria_label(say::react_with(emoji))
            .size(dp(38.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(dp(10.))
            .text_size(dp(21.))
            .line_height(dp(28.))
            .cursor_pointer()
            .active(gives_way)
            .on_click(move |_, window, cx| {
                let _ = screen.update(cx, |this, cx| {
                    this.chosen(message, emoji, cx);
                    let field = this.composer.field().clone();
                    field.update(cx, |field, cx| field.focus(window, cx));
                });
            })
            .child(emoji)
    });
    div().w(dp(38. * 8.)).flex().flex_wrap().children(emojis)
}

/// Emojis fly up from under the finger, and fall.
fn flying(emoji: &SharedString, seed: u64, seconds: f32) -> impl IntoElement + use<> {
    const GRAVITY: f32 = 420.;
    const DRAG: f32 = 0.6;
    let bits = (0..BITS).filter_map(|n| {
        let mut chance = (0..4).map(|what| {
            let mut hasher = DefaultHasher::new();
            (seed, n, what).hash(&mut hasher);
            (hasher.finish() % 1000) as f32 / 1000.
        });
        let mut between = |from: f32, to: f32| from + (to - from) * chance.next().unwrap_or(0.5);
        let aside = between(-1.05, 1.05);
        let speed = between(120., 310.);
        let size = between(9., 18.);
        let age = seconds / between(0.75, 1.);
        let gone = (1. - (-DRAG * seconds).exp()) / DRAG;
        let x = aside.sin() * speed * gone;
        let y = GRAVITY / 2. * seconds * seconds - aside.cos() * speed * gone;
        (age < 1.).then(|| {
            div()
                .absolute()
                .left(dp(x - size))
                .top(dp(y - size))
                .size(dp(size * 2.))
                .text_size(dp(size * 1.5))
                .line_height(dp(size * 2.))
                .opacity(((1. - age) * 2.2).min(1.))
                .child(emoji.clone())
        })
    });
    let bits: Vec<_> = bits.collect();
    let bits = div()
        .id("burst")
        .test_support()
        .absolute()
        .left(dp(19.))
        .top(dp(14.))
        .size(dp(1.))
        .children(bits);
    // Over the messages below as well.
    gpui_kit::deferred(bits)
}
