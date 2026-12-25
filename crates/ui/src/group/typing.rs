//! Who is writing right now, and telling others that we are.

use std::f32::consts::PI;
use std::time::{Duration, Instant};

use aravan_protocol::{ChannelId, UserId};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, div};

use super::GroupScreen;
use crate::link::Command;
use crate::look::dp;
use crate::words;

/// Friends believe it for a little longer.
const AGAIN: Duration = Duration::from_secs(3);

/// Seconds between the hops of a dot, and how much later the next one hops.
const HOP: f64 = 1.1;
const LATER: f64 = 0.14;

#[derive(Default)]
pub struct Typing {
    who: Vec<(ChannelId, UserId)>,
    /// Where and when friends were last told about us.
    told: Option<(ChannelId, Instant)>,
}

/// How high a dot is, from 0 to 1. It rests for more than half of the time.
fn height(time: f64) -> f32 {
    let part = (time.rem_euclid(HOP) / HOP) as f32;
    (part.min(0.45) / 0.45 * PI).sin().max(0.)
}

impl GroupScreen {
    pub fn hear_typing(&mut self, who: Vec<(ChannelId, UserId)>, cx: &mut Context<Self>) {
        let friends = who.iter().map(|(_, friend)| *friend).collect();
        self.landscape
            .update(cx, |landscape, cx| landscape.chew(friends, cx));
        self.typing.who = who;
    }

    pub fn tell_that_we_type(&mut self, cx: &App) {
        let (Some(channel), true) = (self.channel, self.composer.says_something(cx)) else {
            return;
        };
        let now = cx.background_executor().now();
        let is_told = |(to, at): (ChannelId, Instant)| to == channel && now < at + AGAIN;
        if !self.typing.told.is_some_and(is_told) {
            self.typing.told = Some((channel, now));
            self.send(Command::Typing(channel));
        }
    }

    /// With the message friends stop waiting, so the next one is news again.
    pub fn stop_typing(&mut self) {
        self.typing.told = None;
    }

    pub fn who_types(&mut self, cx: &App) -> Option<impl IntoElement + use<>> {
        let mut friends: Vec<UserId> = vec![];
        for (channel, friend) in &self.typing.who {
            let is_here = Some(*channel) == self.channel && *friend != self.group.me;
            if is_here && !friends.contains(friend) {
                friends.push(*friend);
            }
        }
        let names: Vec<_> = friends.iter().map(|friend| self.name_of(*friend)).collect();
        let text = words::typing(&names)?;
        let landscape = self.landscape.read(cx);
        let (time, moves) = (landscape.time(), landscape.is_moving());
        self.lively |= moves;
        let dots = [0., 1., 2.].map(|nth| {
            let up = match moves {
                true => height(time - nth * LATER),
                false => 0.,
            };
            div()
                .size(dp(6.))
                .rounded_full()
                .bg(cx.theme().primary)
                .relative()
                .top(dp(-5. * up))
                .opacity(0.5 + 0.5 * up)
        });
        let line = h_flex()
            .id("typing")
            .test_support()
            .aria_label(text.clone())
            .min_w_0()
            .gap(dp(8.))
            .child(h_flex().flex_none().gap(dp(4.)).children(dots))
            .child(div().min_w_0().truncate().child(text));
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dot_hops_and_rests() {
        let heights: Vec<_> = (0..110).map(|n| height(f64::from(n) / 100.)).collect();
        assert!(heights.iter().all(|up| (0. ..=1.).contains(up)));
        assert!(heights.iter().any(|up| *up > 0.99));
        assert!(heights.windows(2).all(|two| (two[0] - two[1]).abs() < 0.1));
        assert_eq!(heights[70], 0.);
        assert_eq!(height(-0.3), height(HOP - 0.3));
    }
}
