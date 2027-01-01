//! Short sounds that the person plays into the room. The folder they come
//! from is the person's own, so the list is asked for anew every time they
//! open it: a file put there a minute ago should be there now.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Anchor, AnyElement, App, Context, SharedString, WeakEntity, div};

use super::GroupScreen;
use crate::link::Command;
use crate::look::{self, dp, gives_way};
use crate::words::room as say;

/// Wide enough for three names beside each other.
const WIDE: f32 = 260.;

impl GroupScreen {
    /// The button, and the sounds behind it. There is nothing to play to
    /// outside of a room, so there is no button there either.
    pub(super) fn soundboard(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.voice.as_ref()?.own()?;
        let screen = cx.weak_entity();
        let opening = screen.clone();
        let sounds = self.sounds.clone();
        let button = Button::new("soundboard")
            .ghost()
            .active(gives_way)
            .icon(IconName::AudioLines)
            .accessibility_label(say::SOUNDBOARD)
            .tooltip(say::SOUNDBOARD)
            .w(dp(32.))
            .h(dp(38.))
            .px_0();
        let board = Popover::new("soundboard-open")
            .anchor(Anchor::BottomRight)
            .trigger(button)
            .open(self.soundboard)
            .on_open_change(move |open, _, cx| {
                let _ = opening.update(cx, |this, cx| {
                    this.soundboard = *open;
                    if *open {
                        this.send(Command::AskSounds);
                    }
                    cx.notify();
                });
            })
            .content(move |_, _, cx| buttons(&sounds, &screen, cx));
        Some(board)
    }

    fn play(&mut self, name: SharedString, cx: &mut Context<Self>) {
        self.soundboard = false;
        self.send(Command::PlaySound(name));
        cx.notify();
    }
}

/// One button for every file, or a word about where the files go.
fn buttons(sounds: &[SharedString], screen: &WeakEntity<GroupScreen>, cx: &App) -> AnyElement {
    if sounds.is_empty() {
        return div()
            .w(dp(WIDE))
            .p(dp(12.))
            .text_size(dp(13.))
            .text_color(cx.theme().muted_foreground)
            .child(say::NO_SOUNDS)
            .into_any_element();
    }
    let sound = |(at, name): (usize, &SharedString)| {
        let (name, screen) = (name.clone(), screen.clone());
        let played = name.clone();
        div()
            .id(("sound", at))
            .test_support()
            .aria_label(say::play(&name))
            .m(dp(3.))
            .px(dp(10.))
            .h(dp(30.))
            .max_w(dp(WIDE - 12.))
            .flex()
            .items_center()
            .truncate()
            .rounded(dp(8.))
            .text_size(dp(13.))
            .bg(cx.theme().secondary)
            .cursor_pointer()
            .active(gives_way)
            .hover(|shown| shown.bg(look::air(cx).hover))
            .on_click(move |_, _, cx| {
                let _ = screen.update(cx, |this, cx| this.play(played.clone(), cx));
            })
            .child(name)
    };
    let sounds = sounds.iter().enumerate().map(sound);
    h_flex()
        .w(dp(WIDE))
        .p(dp(3.))
        .flex_wrap()
        .children(sounds)
        .into_any_element()
}
