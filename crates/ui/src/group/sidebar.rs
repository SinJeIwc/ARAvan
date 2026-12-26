//! Channels, friends and the person themselves, right on the landscape.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Selectable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, App, Bounds, Context, Div, ExternalPaths, FontWeight, Pixels, SharedString, Window,
    canvas, div,
};

use super::{GroupScreen, Panel, id};
use crate::guise::{Guise, Layer};
use crate::link::{Channel, Command, Person, Question, Unread};
use crate::look::face::face;
use crate::look::{self, Ground, dp, gives_way};
use crate::motion::slide;
use crate::words::{self, group as say};

/// How high a channel is, and how far from the next one.
pub(super) const ROW: f32 = 38.;
const BETWEEN: f32 = 2.;

/// Lies under the open channel and slides to the next one.
fn mark(at: usize, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let place = slide("mark", at as f32, window, cx);
    // Stretches on the way, like a drop.
    let stretch = ((at as f32 - place).abs() / 4.).min(0.35);
    let height = ROW * (1. + 0.6 * stretch);
    let top = place * (ROW + BETWEEN) - (height - ROW) / 2.;
    div()
        .id("mark")
        .test_support()
        .absolute()
        .top(dp(top))
        .h(dp(height))
        .left(dp(12. * stretch))
        .right(dp(12. * stretch))
        .rounded(cx.theme().radius)
        .bg(look::mark())
        .border_1()
        .border_color(look::air(cx).hover)
}

/// A button as wide as the list, for something new in it.
pub(super) fn wide(button: Button, words: &'static str) -> Button {
    button
        .accessibility_label(words)
        .h(dp(ROW))
        .w_full()
        .px(dp(14.))
        .child(
            h_flex()
                .w_full()
                .gap(dp(8.))
                .child(Icon::from(IconName::Plus))
                .child(words),
        )
}

pub(super) fn heading(
    words: &'static str,
    buttons: impl IntoIterator<Item = Button>,
    cx: &App,
) -> Div {
    let buttons: Vec<_> = buttons
        .into_iter()
        .map(|button| button.size(dp(32.)))
        .collect();
    h_flex()
        .justify_between()
        .min_h(dp(46.))
        .items_end()
        .pl(dp(14.))
        .pr(dp(4.))
        .child(
            h_flex()
                .id(words)
                .test_support()
                .aria_label(words)
                .h(dp(32.))
                .text_size(dp(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(look::air(cx).faint)
                .child(words),
        )
        .child(h_flex().gap(dp(2.)).children(buttons))
}

/// What a friend does stands under their name.
fn named(name: impl IntoElement, guise: &Guise, cx: &App) -> Div {
    let status = (!guise.status.is_empty()).then(|| {
        div()
            .id("status")
            .test_support()
            .aria_label(guise.status.clone())
            .truncate()
            .text_size(dp(12.5))
            .line_height(dp(16.))
            .font_weight(FontWeight::NORMAL)
            .text_color(look::air(cx).muted)
            .child(guise.status.clone())
    });
    v_flex()
        .flex_1()
        .min_w_0()
        .child(div().w_full().truncate().line_height(dp(20.)).child(name))
        .children(status)
}

impl GroupScreen {
    pub fn sidebar(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let channels = self.group.channels.iter();
        let channels: Vec<_> = channels
            .map(|channel| self.channel_row(channel, cx))
            .collect();
        let mark = self.open_channel().map(|(_, at)| mark(at, window, cx));
        let channels = v_flex()
            .relative()
            .flex_none()
            .gap(dp(BETWEEN))
            .children(mark)
            .children(channels);
        let mut friends: Vec<_> = self.group.people.iter().collect();
        friends.retain(|person| person.id != self.group.me);
        friends.sort_by_key(|person| (!person.online, person.name.to_lowercase()));
        let friends: Vec<_> = friends
            .iter()
            .map(|friend| self.friend(friend, cx))
            .collect();

        let air = look::air(cx);
        let new_channel = Button::new("new-channel")
            .active(gives_way)
            .custom(air.button(cx))
            .on_click(cx.listener(|this, _, window, cx| this.ask_channel_name(window, cx)));
        let new_channel = wide(new_channel, say::NEW_CHANNEL);
        let invite = self.am_admin().then(|| {
            Button::new("invite")
                .active(gives_way)
                .custom(air.button(cx))
                .icon(IconName::UserPlus)
                .tooltip(say::INVITE)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.show_secret(Question::Invite, window, cx);
                }))
        });
        let household = Button::new("household")
            .active(gives_way)
            .custom(air.button(cx))
            .icon(IconName::UsersRound)
            .tooltip(words::household::TITLE)
            .selected(self.panel == Some(Panel::Household))
            .on_click(cx.listener(|this, _, window, cx| {
                this.toggle(Panel::Household, window, cx);
            }));
        let buttons = invite.into_iter().chain([household]);
        let everyone = v_flex()
            .id("sidebar")
            .flex_shrink_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(dp(BETWEEN))
            .child(channels)
            .child(new_channel)
            .child(self.rooms(cx))
            .child(heading(say::FRIENDS, buttons, cx))
            .children(friends);
        v_flex()
            .h_full()
            .pb(dp(12.))
            .text_color(air.text)
            .child(everyone)
            .child(self.road())
            .child(self.myself(window, cx))
    }

    /// Nothing but room for the caravan that walks behind the window.
    fn road(&self) -> impl IntoElement + use<> {
        let landscape = self.landscape.clone();
        let measure = move |road: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let height = window.viewport_size().height;
            // While the window is being drawn, nothing can ask to be redrawn.
            cx.defer(move |cx| {
                landscape.update(cx, |landscape, cx| landscape.road(road, height, cx));
            });
        };
        canvas(measure, |_, _, _, _| ())
            .flex_grow_1()
            .flex_shrink_0()
            .h(dp(74.))
            .w_full()
    }

    fn channel_row(&self, channel: &Channel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let open = self.channel == Some(channel.id);
        let unread = self.unread.as_ref();
        let unread = unread.and_then(|unread| unread.get(&channel.id));
        let Unread { messages, mentions } = unread.copied().unwrap_or_default();
        let unread = messages;
        let muted = channel.muted;
        let (air, theme) = (look::air(cx), cx.theme());
        let calls = (mentions > 0).then(|| {
            Icon::from(IconName::AtSign)
                .size(dp(16.))
                .text_color(air.accent)
        });
        let calls = calls.map(|sign| {
            div()
                .id(id("calls", &channel.id.0.0))
                .test_support()
                .aria_label(say::CALLS)
                .flex_none()
                .child(sign)
        });
        let quiet = muted.then(|| {
            div()
                .id(id("muted", &channel.id.0.0))
                .test_support()
                .aria_label(say::IS_MUTED)
                .flex_none()
                .text_color(air.faint)
                .child(Icon::from(IconName::BellOff).size(dp(14.)))
        });
        let count = (unread > 0).then(|| {
            let count = if unread > 99 {
                "99+".into()
            } else {
                unread.to_string()
            };
            let size = self.size_of_count(channel.id, cx);
            let count = h_flex()
                .id(id("unread", &channel.id.0.0))
                .test_support()
                .aria_label(count.clone())
                .flex_none()
                .justify_center()
                .h(dp(20. * size))
                .min_w(dp(20. * size))
                .px(dp(6. * size))
                .rounded_full()
                .map(|count| match muted {
                    true => count.bg(air.hover).text_color(air.text),
                    false => count.bg(air.accent).text_color(air.on_accent),
                })
                .text_size(dp(13. * size))
                .font_weight(FontWeight::SEMIBOLD)
                .child(count);
            // It takes the same room whatever its size is.
            h_flex()
                .flex_none()
                .justify_center()
                .size(dp(20.))
                .child(count)
        });
        let bright = open || mentions > 0 || unread > 0 && !muted;
        let channel_id = channel.id;
        let screen = cx.weak_entity();
        h_flex()
            .id(id("channel", &channel.id.0.0))
            .test_support()
            .aria_label(channel.name.clone())
            .h(dp(ROW))
            .flex_none()
            .px(dp(14.))
            .gap(dp(8.))
            .rounded(theme.radius)
            .font_weight(match bright {
                true => FontWeight::SEMIBOLD,
                false => FontWeight::MEDIUM,
            })
            .text_color(if bright { air.text } else { air.muted })
            .cursor_pointer()
            .when(!open, |row| row.hover(|row| row.bg(air.hover.opacity(0.5))))
            .active(gives_way)
            .on_click(cx.listener(move |this, _, window, cx| this.visit(channel_id, window, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(channel.name.clone()),
            )
            .children(quiet)
            .children(calls)
            .children(count)
            .context_menu(move |menu, _, _| {
                let screen = screen.clone();
                let (what, icon) = match muted {
                    true => (say::UNMUTE, IconName::Bell),
                    false => (say::MUTE, IconName::BellOff),
                };
                menu.item(
                    PopupMenuItem::new(what)
                        .icon(icon)
                        .on_click(move |_, _, cx| {
                            let _ = screen.update(cx, |screen, _| {
                                screen.send(Command::Mute {
                                    channel: channel_id,
                                    muted: !muted,
                                });
                            });
                        }),
                )
            })
    }

    fn friend(&self, person: &Person, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let air = look::air(cx);
        let status = match (person.suspended, person.online) {
            (true, _) => say::SUSPENDED,
            (_, true) if self.is_in_a_room(person.id) => words::room::IN_VOICE,
            (_, true) => say::ONLINE,
            (_, false) => say::OFFLINE,
        };
        let guise = self.faces.read(cx).guise(person.id);
        let mut label = format!("{}, {status}", person.name);
        if !guise.status.is_empty() {
            label = format!("{label}, {}", guise.status);
        }
        let (friend, name) = (person.id, SharedString::from(person.name.clone()));
        let name = match person.online {
            true => {
                let (faces, place) = (self.faces.read(cx), (Layer::Group, Ground::Air));
                let name = faces.nick((person.id, name), place, 1., cx);
                name.into_any_element()
            }
            false => name.into_any_element(),
        };
        h_flex()
            .id(id("friend", &person.id.0))
            .test_support()
            .aria_label(label)
            .h(dp(if guise.status.is_empty() { 38. } else { 46. }))
            .flex_none()
            .px(dp(14.))
            .gap(dp(11.))
            .rounded(cx.theme().radius)
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            // Names have colours, and they are read on what is darker.
            .hover(|row| row.bg(look::mark()))
            .active(gives_way)
            .on_click(cx.listener(move |this, _, window, cx| this.show_friend(friend, window, cx)))
            .when(!person.online, |row| row.text_color(air.faint))
            .child(match person.online {
                true => self
                    .faces
                    .read(cx)
                    .dressed(person.id, 26., Layer::Group, 1.),
                false => {
                    let face = face(self.faces.read(cx).of(person.id), 26.);
                    div().opacity(0.5).child(face)
                }
            })
            .child(named(name, &guise, cx))
            .child(
                div()
                    .flex_none()
                    .text_size(dp(13.))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(air.faint)
                    .child(status),
            )
    }

    /// The person's own name and picture. A click opens the menu, and a file
    /// dropped here becomes the new picture.
    fn myself(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let me = self.group.me;
        let name = self.name_of(me);
        let guise = self.faces.read(cx).guise(me);
        let place = (Layer::Group, Ground::Air);
        let faces = self.faces.read(cx);
        let nick = faces.nick((me, name.clone()), place, 1., cx);
        let has_picture = self.person(me).is_some_and(|me| me.avatar.is_some());
        let autostart = self.autostart;
        let screen = cx.weak_entity();
        let label: SharedString = format!("{}: {name}", say::ME).into();
        let air = look::air(cx);
        let gear = Button::new("tune")
            .active(gives_way)
            .custom(air.button(cx))
            .icon(IconName::Settings)
            .tooltip(words::look::TITLE)
            .selected(self.panel == Some(Panel::Tune))
            .w(dp(32.))
            .h(dp(38.))
            .on_click(cx.listener(|this, _, window, cx| this.toggle(Panel::Tune, window, cx)));
        let senses = self.senses(window, cx);
        let button = Button::new("myself")
            .active(gives_way)
            // The name has a colour, and it is read on what is darker.
            .custom(
                air.button(cx)
                    .foreground(air.text)
                    .hover(look::mark())
                    .active(look::mark()),
            )
            .accessibility_label(label)
            .w_full()
            .h(dp(50.))
            .px(dp(4.))
            .child(
                h_flex()
                    .w_full()
                    // Inside of the button, or it would cut the frame.
                    .pl(dp(8.))
                    .gap(dp(11.))
                    .child(self.faces.read(cx).dressed(me, 34., Layer::Group, 1.))
                    .child(
                        named(nick, &guise, cx)
                            .text_left()
                            .font_weight(FontWeight(600.)),
                    ),
            )
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                let item = |label: &'static str,
                            icon,
                            act: fn(&mut GroupScreen, &mut Window, &mut Context<GroupScreen>)| {
                    let screen = screen.clone();
                    PopupMenuItem::new(label)
                        .icon(icon)
                        .on_click(move |_, window, cx| {
                            let _ = screen.update(cx, |screen, cx| act(screen, window, cx));
                        })
                };
                menu.item(item(words::me::HOW_SEEN, IconName::Sparkles, Self::show_me))
                    .item(item(
                        words::household::TITLE,
                        IconName::UsersRound,
                        |this, window, cx| this.open_panel(Panel::Household, window, cx),
                    ))
                    .item(item(
                        say::CHOOSE_PICTURE,
                        IconName::ImagePlus,
                        Self::choose_picture,
                    ))
                    .when(has_picture, |menu| {
                        menu.item(item(
                            say::REMOVE_PICTURE,
                            IconName::ImageOff,
                            Self::remove_picture,
                        ))
                    })
                    .item(item(
                        words::sound::TITLE,
                        IconName::AudioLines,
                        |this, window, cx| this.open_panel(Panel::Sound, window, cx),
                    ))
                    .separator()
                    .item(item(
                        say::DEVICE,
                        IconName::MonitorSmartphone,
                        |this, window, cx| this.show_secret(Question::DeviceLink, window, cx),
                    ))
                    .when_some(autostart, |menu, on| {
                        let screen = screen.clone();
                        let item = PopupMenuItem::new(words::AUTOSTART).checked(on).on_click(
                            move |_, _, cx| {
                                let _ = screen.update(cx, |screen, _| {
                                    screen.send(Command::Autostart(!on));
                                });
                            },
                        );
                        menu.separator().item(item)
                    })
            });
        h_flex()
            .id("drop-picture")
            .flex_none()
            .w_full()
            .gap(dp(4.))
            .pr(dp(4.))
            .rounded(cx.theme().radius)
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(air.accent.opacity(0.25)))
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                if let Some(file) = files.paths().first() {
                    this.set_picture(file.clone(), window, cx);
                }
            }))
            .child(div().flex_1().min_w_0().child(button))
            .child(senses)
            .child(gear)
    }
}
