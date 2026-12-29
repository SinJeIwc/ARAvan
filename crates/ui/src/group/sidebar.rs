//! Channels, friends and the person themselves, right on the landscape.

use aravan_protocol::{ChannelId, Right};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Selectable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Bounds, Context, Div, ExternalPaths, FontWeight, ObjectFit, Pixels,
    SharedString, Window, canvas, div, img,
};

use super::{GroupScreen, id};
use crate::guise::{Guise, Layer};
use crate::link::{Album, Channel, Person, Unread};
use crate::look::face::face;
use crate::look::signs::{self, Emblem};
use crate::look::{self, Ground, dp, gives_way};
use crate::options::{Options, Tab};
use crate::pictures::small_of;
use crate::rows::{BETWEEN, ROW, caption, mark};
use crate::words::{self, group as say, stories as album_words};

/// A button as wide as the list.
pub(super) fn wide(button: Button, icon: IconName, words: &'static str) -> Button {
    button
        .accessibility_label(words)
        .h(dp(ROW))
        .w_full()
        .px(dp(14.))
        .child(
            h_flex()
                .w_full()
                .gap(dp(8.))
                .child(Icon::from(icon))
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
        .child(caption(words, cx))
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
        let list = match self.is_tuned(cx) {
            true => self.tabs(window, cx),
            false => self.everyone(window, cx),
        };
        v_flex()
            .h_full()
            .pb(dp(12.))
            .text_color(look::air(cx).text)
            .child(list)
            .child(self.road())
            .child(self.myself(window, cx))
    }

    /// What there is in the settings, while they are open.
    fn tabs(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let back = Button::new("close-options")
            .active(gives_way)
            .custom(look::air(cx).button(cx))
            .on_click(cx.listener(|this, _, window, cx| this.close_options(window, cx)));
        let screen = cx.weak_entity();
        let turn = move |tab, window: &mut Window, cx: &mut App| {
            let _ = screen.update(cx, |this, cx| this.open_options(tab, window, cx));
        };
        let list = Options::list(&self.options, turn, window, cx);
        v_flex()
            .id("tabs")
            .test_support()
            .flex_shrink_1()
            .min_h_0()
            .overflow_y_scroll()
            // There was a friend here a moment ago, and they may have been
            // clicked twice.
            .capture_any_mouse_down(|press, _, cx| {
                if press.click_count > 1 {
                    cx.stop_propagation();
                }
            })
            .child(wide(back, IconName::ChevronLeft, words::options::BACK))
            .child(list)
            .into_any_element()
    }

    /// Channels, rooms and friends.
    fn everyone(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let channels = self.group.channels.iter();
        let channels: Vec<_> = channels
            .map(|channel| self.channel_row(channel, cx))
            .collect();
        let is_read = self.stories.read(cx).shown().is_none();
        let open = self.open_channel().filter(|_| is_read);
        let mark = open.map(|(_, at)| mark("mark", at as f32, window, cx));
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
            .on_click(cx.listener(|this, _, window, cx| this.make_a_place(false, window, cx)));
        let new_channel = self
            .may(Right::MakePlaces)
            .then(|| wide(new_channel, IconName::Plus, say::NEW_CHANNEL));
        let invite = self.may(Right::Invite).then(|| {
            Button::new("invite")
                .active(gives_way)
                .custom(air.button(cx))
                .icon(IconName::UserPlus)
                .tooltip(say::INVITE)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.invite(window, cx);
                }))
        });
        v_flex()
            .id("sidebar")
            .flex_shrink_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(dp(BETWEEN))
            .children(self.stories_row(cx))
            .child(channels)
            .children(new_channel)
            .children(self.rooms(cx))
            .child(heading(say::FRIENDS, invite, cx))
            .children(friends)
            .into_any_element()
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

    fn unread_in(&self, channel: ChannelId) -> Unread {
        let unread = self.unread.as_ref();
        let unread = unread.and_then(|unread| unread.get(&channel));
        unread.copied().unwrap_or_default()
    }

    /// Nobody is told about what comes there.
    fn quiet(&self, channel: ChannelId, cx: &App) -> impl IntoElement + use<> {
        div()
            .id(id("muted", &channel.0.0))
            .test_support()
            .aria_label(say::IS_MUTED)
            .flex_none()
            .text_color(look::air(cx).faint)
            .child(Icon::from(IconName::BellOff).size(dp(14.)))
    }

    /// How much has come there since the person has seen it.
    fn count_in(
        &self,
        channel: ChannelId,
        muted: bool,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        let count = match self.unread_in(channel).messages {
            0 => return None,
            100.. => "99+".into(),
            few => few.to_string(),
        };
        let (air, size) = (look::air(cx), self.size_of_count(channel, cx));
        let count = h_flex()
            .id(id("unread", &channel.0.0))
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
        let place = h_flex().flex_none().justify_center().size(dp(20.));
        Some(place.child(count))
    }

    /// The album of the group, if there is one.
    fn stories_row(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        const HIGH: f32 = 58.;
        let stories = self.stories.read(cx);
        let (album, open) = (stories.album()?.clone(), stories.shown().is_some());
        let (muted, air) = (album.muted, look::air(cx));
        let films = album.photos.iter().filter(|photo| photo.file.plays());
        let films = films.count();
        let about = match album.photos.len() {
            0 => album_words::NOTHING_YET.into(),
            all => album_words::count(all - films, films),
        };
        let is_new = self.unread_in(album.channel).messages > 0 && !muted;
        let bright = open || is_new;
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .line_height(dp(20.))
                    .font_weight(match bright {
                        true => FontWeight::SEMIBOLD,
                        false => FontWeight::MEDIUM,
                    })
                    .text_color(if bright { air.text } else { air.muted })
                    .child(album_words::STORIES),
            )
            .child(
                div()
                    .truncate()
                    .text_size(dp(12.5))
                    .line_height(dp(16.))
                    .text_color(air.faint)
                    .child(about.clone()),
            );
        let quiet = muted.then(|| self.quiet(album.channel, cx));
        let count = self.count_in(album.channel, muted, cx);
        let menu = self.menu_of_stories(&album, cx);
        let pile = self.pile(&album, cx);
        let row = h_flex()
            .id("stories")
            .test_support()
            .aria_label(format!("{}, {about}", album_words::STORIES))
            .aria_selected(open)
            .h(dp(HIGH))
            .mb(dp(6.))
            .flex_none()
            .px(dp(14.))
            .gap(dp(11.))
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(air.hover.opacity(if open { 1. } else { 0. }))
            .bg(look::mark().opacity(if open { 1. } else { 0.55 }))
            .cursor_pointer()
            .when(!open, |row| row.hover(|row| row.bg(look::mark())))
            .active(gives_way)
            .on_click(cx.listener(|this, _, window, cx| this.open_stories(window, cx)))
            .child(pile)
            .child(words)
            .children(quiet)
            .children(count)
            .context_menu(move |shown, _, _| menu.clone().show(shown));
        Some(row)
    }

    /// The last few photos, one over another.
    fn pile(&self, album: &Album, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const SIDE: f32 = 25.;
        const STEP: f32 = 6.5;
        let last = album.photos.iter().rev();
        let last = last.filter_map(|photo| small_of(&photo.file)).take(3);
        let last: Vec<_> = last.collect();
        let shown = self.pictures.update(cx, |all, _| {
            let shown = last.into_iter().map(|small| all.show(small).image());
            shown.collect::<Vec<_>>()
        });
        let empty = cx.theme().muted;
        // The newest one lies above the others.
        let all = shown.len();
        let photos = shown.into_iter().enumerate().rev().map(move |(at, image)| {
            let aside = STEP * (all - 1 - at) as f32;
            let image = image.map(|image| img(image).object_fit(ObjectFit::Cover).size_full());
            div()
                .absolute()
                .left(dp(aside))
                .top(dp(aside))
                .size(dp(SIDE))
                .p(dp(2.))
                .rounded(dp(4.))
                .bg(look::paper())
                .shadow_sm()
                .child(
                    div()
                        .size_full()
                        .bg(empty)
                        .overflow_hidden()
                        .children(image),
                )
        });
        let photos: Vec<_> = photos.collect();
        let icon = photos.is_empty().then(|| {
            let gold = signs::colour(8, Ground::Air, cx).unwrap_or(look::air(cx).muted);
            Icon::from(IconName::Camera).size(dp(22.)).text_color(gold)
        });
        let whole = SIDE + STEP * all.saturating_sub(1) as f32;
        div()
            .relative()
            .flex_none()
            .size(dp(38.))
            .flex()
            .items_center()
            .justify_center()
            .children(icon)
            .child(div().relative().size(dp(whole)).children(photos))
    }

    fn channel_row(&self, channel: &Channel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_read = self.stories.read(cx).shown().is_none();
        let open = is_read && self.channel == Some(channel.id);
        let Unread { messages, mentions } = self.unread_in(channel.id);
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
        let quiet = muted.then(|| self.quiet(channel.id, cx));
        let count = self.count_in(channel.id, muted, cx);
        let bright = open || mentions > 0 || unread > 0 && !muted;
        let channel_id = channel.id;
        let menu = self.menu_for((channel.id, &channel.name, channel.look), Some(muted), cx);
        let emblem = Emblem {
            look: channel.look,
            for_voice: false,
            ground: Ground::Air,
            usual: if bright { air.muted } else { air.faint },
        };
        let emblem = emblem.draw(id("channel-sign", &channel.id.0.0), 18., cx);
        h_flex()
            .id(id("channel", &channel.id.0.0))
            .test_support()
            .aria_label(channel.name.clone())
            .h(dp(ROW))
            .flex_none()
            .px(dp(14.))
            .gap(dp(9.))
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
            .child(emblem)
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
            .context_menu(move |shown, _, _| menu.clone().show(shown))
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
        let faces = self.faces.read(cx);
        let name = faces
            .me()
            .map_or_else(|| self.name_of(me), |(_, name)| name);
        let guise = faces.guise(me);
        let place = (Layer::Group, Ground::Air);
        let nick = faces.nick((me, name.clone()), place, 1., cx);

        let screen = cx.weak_entity();
        let label: SharedString = format!("{}: {name}", say::ME).into();
        let air = look::air(cx);
        let gear = Button::new("settings")
            .active(gives_way)
            .custom(air.button(cx))
            .icon(IconName::Settings)
            .tooltip(words::options::TITLE)
            .selected(self.is_tuned(cx))
            .w(dp(32.))
            .h(dp(38.))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_options(None, window, cx)));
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
                let show_me = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    this.open_options(Tab::Me, window, cx);
                };
                let show_computers =
                    |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                        this.open_options(Tab::Computers, window, cx);
                    };
                menu.item(item(words::me::HOW_SEEN, IconName::Sparkles, show_me))
                    .separator()
                    .item(item(
                        words::computers::COME_IN,
                        IconName::MonitorSmartphone,
                        show_computers,
                    ))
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
                    this.try_picture(file.clone(), window, cx);
                }
            }))
            .child(div().flex_1().min_w_0().child(button))
            .child(senses)
            .child(gear)
    }
}
