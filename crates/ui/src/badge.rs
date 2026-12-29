//! The role of a friend, written beside the name. Those who have none have no
//! badge.

use aravan_protocol::{Role, UserId};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, Hsla, SharedString, div, rems};

use crate::group::id;
use crate::link::{Group, Person};
use crate::look::signs::role_tone;
use crate::look::{Ground, dp, label};
use crate::words::roles as say;

/// These two are not written down anywhere, so they have colours of their own.
/// The numbers are those of [`crate::look::signs`].
pub const FOUNDER: u8 = 8;
pub const ADMIN: u8 = 2;

#[derive(Clone, PartialEq, Debug)]
pub struct Badge {
    pub name: SharedString,
    pub colour: u8,
}

impl Badge {
    pub fn of(person: &Person, group: &Group) -> Option<Badge> {
        let badge = |name: &'static str, colour| Badge {
            name: name.into(),
            colour,
        };
        if group.founder == Some(person.id) {
            return Some(badge(say::FOUNDER, FOUNDER));
        }
        match person.role {
            Role::Member => None,
            Role::Admin => Some(badge(say::ADMIN, ADMIN)),
            Role::Own(role) => {
                let card = group.card(role)?;
                Some(Badge {
                    name: card.name.clone().into(),
                    colour: card.colour,
                })
            }
        }
    }

    pub fn tone(&self) -> Hsla {
        role_tone(self.colour)
    }

    /// Goes into a row after the name. If there is no room for both, this one
    /// is cut off first.
    pub fn draw(&self, whose: UserId, ground: Ground, cx: &App) -> impl IntoElement + use<> {
        let (paper, ink) = label(self.tone(), ground, cx);
        div()
            .id(id("badge", &whose.0))
            .test_support()
            .aria_label(self.name.clone())
            .flex_shrink(1e9)
            .min_w(dp(36.))
            .px(dp(8.))
            .py(dp(1.))
            .rounded(dp(9.))
            .bg(paper)
            .text_color(ink)
            .text_size(rems(0.8))
            .line_height(dp(17.))
            .font_weight(FontWeight::SEMIBOLD)
            .truncate()
            .child(self.name.clone())
    }
}
