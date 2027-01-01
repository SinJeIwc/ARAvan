//! Voice rooms in the list on the left, and the person's own microphone and
//! ears next to their name.

use std::time::Duration;

use aravan_protocol::{ChannelId, Right, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::{TestSupportExt as _, Transition, transition};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, Hsla, PathBuilder, Pixels, Window,
    canvas, div, point, px,
};

use super::{Event, GroupScreen, id};
use crate::link::{Command, Room};
use crate::look::face::face;
use crate::look::signs::Emblem;
use crate::look::{self, Ground, dp, gives_way};
use crate::words::{self, room as say};

/// How far a face goes over the one before it.
const OVER: f32 = 6.;
const FACE: f32 = 24.;

impl GroupScreen {
    pub(super) fn is_in_a_room(&self, user: UserId) -> bool {
        let voice = self.voice.as_ref();
        voice.is_some_and(|voice| voice.seats.iter().any(|seat| seat.user == user))
    }

    /// Everyone there once, even with two computers.
    fn people_in(&self, room: ChannelId) -> Vec<UserId> {
        let seats = self.voice.iter().flat_map(|voice| &voice.seats);
        let mut people = vec![];
        for seat in seats.filter(|seat| seat.room == room) {
            if !people.contains(&seat.user) {
                people.push(seat.user);
            }
        }
        people
    }

    /// Nothing if there are none and the person cannot make the first one.
    pub(super) fn rooms(&self, cx: &mut Context<Self>) -> Option<Div> {
        let makes = self.may(Right::MakePlaces);
        if self.group.rooms.is_empty() && !makes {
            return None;
        }
        let air = look::air(cx);
        let rooms = self.group.rooms.iter();
        let rooms: Vec<_> = rooms.map(|room| self.room_row(room, cx)).collect();
        let ask = cx.listener(|this, _, window, cx| this.make_a_place(true, window, cx));
        let new = makes.then(|| {
            Button::new("new-room")
                .active(gives_way)
                .custom(air.button(cx))
                .on_click(ask)
        });
        let (plus, first) = match rooms.is_empty() {
            true => (
                None,
                new.map(|new| super::sidebar::wide(new, IconName::Plus, say::NEW)),
            ),
            false => (
                new.map(|new| new.icon(IconName::Plus).tooltip(say::NEW)),
                None,
            ),
        };
        let all = v_flex()
            .flex_none()
            .child(super::sidebar::heading(say::ROOMS, plus, cx))
            .children(rooms)
            .children(first);
        Some(all)
    }

    fn room_row(&self, room: &Room, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let air = look::air(cx);
        let people = self.people_in(room.id);
        let own = self.voice.as_ref().and_then(|voice| voice.own());
        let own = own.is_some_and(|own| own.room == room.id);
        let shown = self.around.room == Some(room.id);
        let bright = shown || own || !people.is_empty();
        let room_id = room.id;
        let menu = self.menu_for((room.id, &room.name, room.look), None, cx);
        let emblem = Emblem {
            look: room.look,
            for_voice: true,
            ground: Ground::Air,
            usual: if own { air.accent } else { air.faint },
        };
        let emblem = emblem.draw(id("channel-sign", &room.id.0.0), 18., cx);
        let name = h_flex()
            .h(dp(crate::rows::ROW))
            .gap(dp(9.))
            .font_weight(match bright {
                true => FontWeight::SEMIBOLD,
                false => FontWeight::MEDIUM,
            })
            .text_color(if bright { air.text } else { air.muted })
            .child(emblem)
            .child(div().flex_1().min_w_0().truncate().child(room.name.clone()));
        let faces = people.iter().enumerate().map(|(at, user)| {
            div()
                .id(id("seat", &user.0))
                .test_support()
                .aria_label(self.name_of(*user))
                .flex_none()
                .when(at > 0, |face| face.ml(dp(-OVER)))
                .child(face(self.faces.read(cx).of(*user), FACE))
        });
        let faces: Vec<_> = faces.collect();
        let faces = (!faces.is_empty()).then(|| h_flex().pl(dp(27.)).pb(dp(9.)).children(faces));
        v_flex()
            .id(id("room", &room.id.0.0))
            .test_support()
            .aria_label(format!("{}, {}", room.name, words::seated(people.len())))
            .aria_selected(shown)
            .flex_none()
            .px(dp(14.))
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .hover(|row| row.bg(air.hover.opacity(0.5)))
            .active(gives_way)
            .on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                this.in_room = Some(room_id);
                cx.emit(match click.click_count() {
                    2 => Event::Enter(room_id),
                    _ => Event::Room(room_id),
                });
                cx.notify();
            }))
            .child(name)
            .children(faces)
            .context_menu(move |shown, _, _| menu.clone().show(shown))
    }

    /// The microphone and the ears.
    pub(super) fn senses(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let own = self.voice.as_ref();
        let (muted, deaf) = own.map_or((false, false), |own| (own.muted, own.deaf));
        let mut button = |id: &'static str, icon, off: bool, words: [&'static str; 2], then| {
            let air = look::air(cx);
            let colour = if off { air.danger } else { air.muted };
            let label = words[usize::from(off)];
            Button::new(id)
                .active(gives_way)
                .custom(air.button(cx).foreground(colour))
                .accessibility_label(label)
                .tooltip(label)
                .w(dp(32.))
                .h(dp(38.))
                .px_0()
                .child(struck(id, icon, off, colour, window, cx))
                .on_click(cx.listener(move |this, _, _, _| {
                    let (muted, deaf) = then;
                    this.send(Command::Hush { muted, deaf });
                }))
        };
        // Whoever wants to speak wants to hear the answer too.
        let speak = (!(muted || deaf), false);
        let microphone = [say::MUTE, say::UNMUTE];
        let microphone = button(
            "microphone",
            IconName::Mic,
            muted || deaf,
            microphone,
            speak,
        );
        let ears = [say::DEAFEN, say::UNDEAFEN];
        let ears = button("ears", IconName::Headphones, deaf, ears, (muted, !deaf));
        let board = self.soundboard(cx);
        h_flex()
            .flex_none()
            .child(microphone)
            .child(ears)
            .children(board)
    }
}

/// An icon with a line that runs over it when the thing is off.
fn struck(
    id: &'static str,
    icon: IconName,
    off: bool,
    colour: Hsla,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    const SIZE: f32 = 20.;
    let run = Transition::new(Duration::from_millis(280));
    let length = transition((id, "strike"), f32::from(u8::from(off)), run, window, cx);
    let line = move |bounds: gpui_kit::Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let part = bounds.size.width / 24.;
        let at = |share: f32| bounds.origin + point(part, part) * (3. + 18. * share);
        let mut path = PathBuilder::stroke(part * 2.);
        path.move_to(at(0.));
        path.line_to(at(length));
        if length > 0.01
            && let Ok(path) = path.build()
        {
            window.paint_path(path, colour);
        }
    };
    div()
        .relative()
        .size(dp(SIZE))
        .child(Icon::from(icon).size(dp(SIZE)))
        .child(canvas(|_, _, _| (), line).absolute().inset(px(0.)))
        .into_any_element()
}
