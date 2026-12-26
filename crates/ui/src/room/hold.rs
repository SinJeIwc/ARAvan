//! The button that is held to be heard, for whoever has no key for it.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, FontWeight, KeyDownEvent, KeyUpEvent, MouseButton, Role, div, px};

use super::RoomView;
use crate::link::Command;
use crate::look::{self, dp};
use crate::words::room as say;

impl RoomView {
    pub(super) fn has_to_hold(&self) -> bool {
        let holds = self.chosen.as_ref().is_some_and(|it| it.hold_to_talk);
        holds && self.own().is_some() && self.own() == self.open
    }

    pub(super) fn talk(&mut self, talks: bool, cx: &mut Context<Self>) {
        if self.talks != talks {
            self.talks = talks;
            self.send(Command::Talk(talks));
            cx.notify();
        }
    }

    pub(super) fn hold(&self, words: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let air = look::air(cx);
        let label = if self.talks { say::HEARD } else { say::HOLD };
        let (back, ink) = match self.talks {
            true => (air.accent, air.on_accent),
            false => (air.hover, air.text),
        };
        let release = |this: &mut Self, cx: &mut Context<Self>| this.talk(false, cx);
        div()
            .id("hold-to-talk")
            .role(Role::Button)
            .test_support()
            .aria_label(label)
            .track_focus(&self.focus)
            .rounded(cx.theme().radius + px(2.))
            .border_2()
            .border_color(air.text.opacity(0.))
            .focus_visible(|button| button.border_color(air.text))
            .bg(back)
            .text_color(ink)
            .size_full()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    // The focus stays where it was, or the next word of a message
                    // would be lost.
                    window.prevent_default();
                    this.talk(true, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| release(this, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| release(this, cx)),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "space" {
                    cx.stop_propagation();
                    this.talk(true, cx);
                }
            }))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, cx| {
                if event.keystroke.key == "space" {
                    this.talk(false, cx);
                }
            }))
            .child(
                h_flex()
                    .size_full()
                    .justify_center()
                    .gap(dp(9.))
                    .font_weight(FontWeight::BOLD)
                    .child(Icon::from(IconName::Mic).size(dp(18.)))
                    .children(words.then_some(label)),
            )
    }
}
