//! Calling friends by name while a message is being written.

use std::ops::Range;

use aravan_protocol::UserId;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, FontWeight, Window, div, relative};

use super::GroupScreen;
use crate::link::Person;
use crate::look::face::face;
use crate::look::{self, dp, gives_way};
use crate::words::group as say;

const MOST: usize = 6;

#[derive(Default)]
pub struct Calling {
    chosen: usize,
    /// Where the name begins that is being written now.
    open: Option<usize>,
    /// Where the one begins that the person needs no help with.
    closed: Option<usize>,
}

/// The sign and what has been written of the name so far.
fn called(text: &str, cursor: usize) -> Option<Range<usize>> {
    let before = text.get(..cursor)?;
    let at = before.rfind('@')?;
    let name = &before[at + 1..];
    // Otherwise it is an address of a mailbox.
    let is_glued = before[..at].ends_with(char::is_alphanumeric);
    let is_name = !name.contains('\n') && !name.starts_with(char::is_whitespace);
    (!is_glued && is_name).then_some(at..cursor)
}

fn begins_with(name: &str, begun: &str) -> bool {
    let mut name = name.chars().flat_map(char::to_lowercase);
    let mut begun = begun.chars().flat_map(char::to_lowercase);
    begun.all(|c| name.next() == Some(c))
}

impl GroupScreen {
    /// Who can be meant, and which part of the text is the name.
    fn offered(&self, cx: &App) -> Option<(Range<usize>, Vec<&Person>)> {
        let field = self.composer.field().read(cx);
        if !field.selected_range().is_empty() {
            return None;
        }
        let text = field.value();
        let place = called(&text, field.cursor())?;
        if self.composer.calling.open != Some(place.start) {
            return None;
        }
        let begun = &text[place.start + 1..place.end];
        let me = self.group.me;
        let friends = self.group.people.iter();
        let mut friends: Vec<_> = friends
            .filter(|friend| friend.id != me && !friend.suspended)
            .filter(|friend| begins_with(&friend.name, begun))
            .collect();
        friends.sort_by_key(|friend| (!friend.online, friend.name.to_lowercase()));
        friends.truncate(MOST);
        (!friends.is_empty()).then_some((place, friends))
    }

    /// The person has written or removed something.
    pub fn look_for_names(&mut self, cx: &App) {
        let field = self.composer.field().read(cx);
        let start = called(&field.value(), field.cursor()).map(|place| place.start);
        let closed = self.composer.calling.closed.filter(|_| start.is_some());
        self.composer.calling = Calling {
            chosen: 0,
            open: start.filter(|_| start != closed),
            closed,
        };
    }

    fn close_names(&mut self, start: usize) {
        self.composer.calling = Calling {
            closed: Some(start),
            ..Calling::default()
        };
    }

    pub fn choose_next(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let Some(count) = self.offered(cx).map(|(_, friends)| friends.len()) else {
            return false;
        };
        let chosen = &mut self.composer.calling.chosen;
        *chosen = (*chosen + if down { 1 } else { count - 1 }) % count;
        cx.notify();
        true
    }

    pub fn call_the_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let chosen = self.composer.calling.chosen;
        let offered = self.offered(cx);
        let friend = offered.and_then(|(_, friends)| friends.get(chosen).map(|friend| friend.id));
        friend.is_some_and(|friend| self.call(friend, window, cx))
    }

    fn call(&mut self, friend: UserId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((place, _)) = self.offered(cx) else {
            return false;
        };
        let name = format!("@{} ", self.name_of(friend));
        self.close_names(place.start);
        self.composer.field().clone().update(cx, |field, cx| {
            field.set_selected_range(place, cx);
            field.replace(name, window, cx);
            field.focus(window, cx);
        });
        cx.notify();
        true
    }

    pub fn call_nobody(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((place, _)) = self.offered(cx) else {
            return false;
        };
        self.close_names(place.start);
        cx.notify();
        true
    }

    /// Lies over the field.
    pub fn names(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (_, friends) = self.offered(cx)?;
        let chosen = self.composer.calling.chosen;
        let friends = friends.into_iter().enumerate().map(|(at, friend)| {
            let (who, is_chosen) = (friend.id, at == chosen);
            let status = if friend.online {
                say::ONLINE
            } else {
                say::OFFLINE
            };
            h_flex()
                .id(("called", at))
                .test_support()
                .aria_label(friend.name.clone())
                .aria_selected(is_chosen)
                .h(dp(38.))
                .px(dp(10.))
                .gap(dp(10.))
                .rounded(cx.theme().radius)
                .cursor_pointer()
                .when(is_chosen, |row| row.bg(cx.theme().muted))
                .hover(|row| row.bg(cx.theme().muted))
                .active(gives_way)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.call(who, window, cx);
                }))
                .child(face(self.faces.read(cx).of(who), 26.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(friend.name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(dp(13.))
                        .text_color(cx.theme().muted_foreground)
                        .child(status),
                )
        });
        let list = v_flex()
            .occlude()
            .absolute()
            .left_0()
            .bottom(relative(1.))
            .mb(dp(8.))
            .w(dp(300.))
            .max_w_full()
            .p(dp(6.))
            .rounded(cx.theme().radius + dp(4.).to_pixels(gpui_kit::px(16.)))
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .shadow(vec![look::shade(cx)])
            .children(friends);
        Some(gpui_kit::deferred(list))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_begins_after_the_sign() {
        for (text, name) in [
            ("@", Some("@")),
            ("привет, @бо", Some("@бо")),
            ("(@Борис Б", Some("@Борис Б")),
            ("@@бо", Some("@бо")),
            ("pochta@бо", None),
            ("@ бо", None),
            ("@бо\nи", None),
            ("бо", None),
        ] {
            let found = called(text, text.len()).map(|place| &text[place]);
            assert_eq!(found, name, "{text}");
        }
        assert_eq!(called("@боря", 3), Some(0..3));
        assert_eq!(called("@боря", 2), None, "in the middle of a letter");
    }
}
