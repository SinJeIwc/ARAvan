//! The channel itself: its name, the messages and what can be done with them.

use aravan_protocol::{EventId, Right};
use gpui_kit::assets::IconName;
use gpui_kit::base::{SelectableText, TestSupportExt as _};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::message_scroller::MessageScroller;
use gpui_kit::component::{ActiveTheme as _, Selectable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Div, FontWeight, HighlightStyle, InteractiveText,
    SharedString, StyleRefinement, StyledText, UnderlineStyle, WeakEntity, Window, canvas, div, px,
    transparent_black,
};
use jiff::ZonedDateTime;

use super::dialogs::follow;
use super::feed::local;
use super::reactions::Choosing;
use super::text::{free, links};
use super::{GroupScreen, id};
use crate::guise::Layer;
use crate::link::{Channel, Command, Delivery, File, Message, Reply};
use crate::look::signs::Emblem;
use crate::look::{self, Ground, Look, Talk, dp, gives_way};
use crate::words;
use crate::words::group as say;

/// How close to the top the page before is asked for.
const EARLY: usize = 8;

/// What the menu of a message needs to know.
#[derive(Clone)]
struct Can {
    id: EventId,
    text: String,
    /// And put a reaction.
    reply: bool,
    edit: bool,
    delete: bool,
}

impl GroupScreen {
    pub fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = self.current().map(|channel| channel.name.clone());
        let emblem = self.current().map(|channel| {
            let emblem = Emblem {
                look: channel.look,
                for_voice: false,
                ground: Ground::Sheet,
                usual: cx.theme().muted_foreground,
            };
            emblem.draw("header-sign", 24., cx)
        });
        let online = self.group.people.iter().filter(|person| person.online);
        let about = h_flex()
            .items_baseline()
            .flex_1()
            .min_w_0()
            .gap(dp(12.))
            .child(
                div()
                    .id("channel-name")
                    .test_support()
                    .aria_label(name.clone().unwrap_or_default())
                    .flex_shrink_1()
                    .min_w_0()
                    .truncate()
                    .text_size(dp(24.))
                    .line_height(dp(28.))
                    .font_weight(FontWeight(750.))
                    .child(name.unwrap_or_default()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(dp(14.))
                    .text_color(cx.theme().faint())
                    .child(words::online(online.count())),
            );
        h_flex()
            .flex_none()
            .h(dp(56.))
            .pt(dp(10.))
            .pl(dp(24.))
            .pr(dp(16.))
            .gap(dp(4.))
            .children(emblem.map(|emblem| div().flex_none().pr(dp(7.)).child(emblem)))
            .child(about)
            .children(self.current().map(|_| self.digest(cx)))
            .child(self.magnifier(cx))
            .children(self.current().map(|channel| self.bell(channel, cx)))
    }

    /// What was said here today, told by the model on this computer. Whether
    /// there is one at all, only the answer will say.
    fn digest(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("sum-up")
            .active(gives_way)
            .ghost()
            .icon(IconName::Sparkles)
            .size(dp(34.))
            .tooltip(words::bot::SUM_UP)
            .accessibility_label(words::bot::SUM_UP)
            .on_click(cx.listener(|this, _, _, cx| this.sum_up_the_day(cx)))
    }

    fn magnifier(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("search")
            .active(gives_way)
            .ghost()
            .icon(IconName::Search)
            .size(dp(34.))
            .tooltip(words::search::FIND)
            .selected(self.searches)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_search(window, cx)))
    }

    /// Whether the channel may disturb.
    fn bell(&self, channel: &Channel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, muted) = (channel.id, channel.muted);
        let (icon, what) = match muted {
            true => (IconName::BellOff, say::UNMUTE),
            false => (IconName::Bell, say::MUTE),
        };
        Button::new("mute")
            .active(gives_way)
            .ghost()
            .icon(icon)
            .size(dp(34.))
            .tooltip(what)
            .on_click(cx.listener(move |this, _, _, _| {
                this.send(Command::Mute {
                    channel: id,
                    muted: !muted,
                });
            }))
    }

    pub fn messages(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let feed = div().flex().flex_col().flex_1().min_h_0();
        self.turning(feed, cx).child(self.feed(cx))
    }

    fn feed(&self, cx: &mut Context<Self>) -> AnyElement {
        let empty = match self.current() {
            None => Some((
                say::NO_CHANNELS,
                say::no_channels(self.may(Right::MakePlaces)),
            )),
            Some(_) if self.feed.loaded && self.feed.messages().is_empty() => {
                Some((say::EMPTY, say::EMPTY_ABOUT))
            }
            Some(_) => None,
        };
        if let Some((title, about)) = empty {
            return v_flex()
                .id("empty")
                .test_support()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(dp(8.))
                .child(
                    div()
                        .text_size(dp(18.))
                        .font_weight(FontWeight(650.))
                        .child(title),
                )
                .child(div().text_color(cx.theme().muted_foreground).child(about))
                .into_any_element();
        }
        let screen = cx.weak_entity();
        let feed = MessageScroller::new("feed", self.rows.clone(), move |row, _, cx| {
            let row = screen.update(cx, |screen, cx| screen.row(row, cx));
            row.unwrap_or_else(|_| div().into_any_element())
        });
        let plain = StyleRefinement::default().p_0();
        let screen = cx.weak_entity();
        // The list says nothing when the end is reached after it was sent
        // somewhere by us.
        let look = canvas(
            move |_, window, cx| {
                window.defer(cx, move |window, cx| {
                    let _ = screen.update(cx, |screen, cx| screen.look(window, cx));
                });
            },
            |_, (), _, _| {},
        );
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(
                feed.with_row_style(plain)
                    .with_list_style(StyleRefinement::default().pt(dp(8.)).pb(dp(14.)))
                    .with_jump_button_label(say::TO_THE_END)
                    .jump_button(self.feed.has_end())
                    .size_full(),
            )
            .child(look.absolute().size_0())
            .children(self.way_back(cx))
            .into_any_element()
    }

    fn row(&mut self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(message) = self.feed.messages().get(row).cloned() else {
            return div().into_any_element();
        };
        self.load_newer(row);
        let place = self.feed.place(row);
        let time: SharedString = words::time(&local(message.at.ms)).into();
        let label = match &message.text {
            Some(text) => {
                let said = in_words(text, &message.files);
                format!("{}: {said}", self.name_of(message.author))
            }
            None => say::DELETED.into(),
        };
        let group: SharedString = format!("row-{row}").into();
        let talk = look::taste(cx).talk;
        let size = if talk == Talk::Dense { 24. } else { 40. };
        let mine = talk == Talk::Bubbles && message.author == self.group.me;
        let face = match place.named {
            true => {
                let (faces, seen) = (self.faces.read(cx), self.presence(message.id, cx));
                let face = faces.dressed(message.author, size, Layer::Group, seen);
                face.into_any_element()
            }
            false => div()
                // Beside a small face the time takes some of the margin.
                .ml(dp(size - 40.))
                .w(dp(40.))
                .flex_none()
                .pt(dp(3.))
                .text_size(dp(11.5))
                .text_color(cx.theme().faint())
                .invisible()
                .group_hover(group.clone(), |time| time.visible())
                .child(time.clone())
                .into_any_element(),
        };
        let name = place.named.then(|| self.name_and_time(&message, time, cx));
        let silent = message.text.as_deref() == Some("") && !message.files.is_empty();
        let words = (!silent || message.reply.is_some()).then(|| {
            v_flex()
                .min_w_0()
                .children(
                    message
                        .reply
                        .as_ref()
                        .map(|reply| self.quote(message.id, reply, cx)),
                )
                .children((!silent).then(|| self.text(&message, mine, cx)))
        });
        let files = self.files(&message, mine, cx);
        let reactions = self.reactions(&message, mine, cx);
        let body = match talk {
            Talk::Roomy => v_flex()
                .flex_1()
                .min_w_0()
                .children(name)
                .children(words)
                .children(files)
                .children(reactions),
            // The name stands before the words, as in a script.
            Talk::Dense => h_flex()
                .flex_1()
                .min_w_0()
                .items_start()
                .gap(dp(10.))
                .child(div().flex_none().w(dp(150.)).children(name))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .children(words)
                        .children(files)
                        .children(reactions),
                ),
            Talk::Bubbles => {
                let corner = cx.theme().radius + px(5.);
                let bubble = words.map(|words| {
                    words
                        .max_w_full()
                        .px(dp(15.))
                        .py(dp(8.))
                        .rounded(corner)
                        .bg(match mine {
                            true => look::mine(cx),
                            false => cx.theme().muted,
                        })
                        .when(place.named, |bubble| match mine {
                            true => bubble.rounded_tr(px(4.)),
                            false => bubble.rounded_tl(px(4.)),
                        })
                });
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(dp(4.))
                    .map(|body| {
                        if mine {
                            body.items_end()
                        } else {
                            body.items_start()
                        }
                    })
                    .children(name)
                    .children(bubble)
                    .children(files)
                    .children(reactions)
            }
        };
        let can = self.can(&message);
        let screen = cx.weak_entity();
        let hovered = match message.to_me {
            true => look::called(cx),
            false => cx.theme().faint().opacity(0.04),
        };
        let to_me = message.to_me.then(|| {
            div()
                .id(id("to-me", &message.id.0))
                .test_support()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(dp(3.))
                .bg(cx.theme().primary)
        });
        let light = self.light_on(message.id, cx).map(|bright| {
            let edge = div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(dp(5.))
                .bg(cx.theme().primary);
            div()
                .id(id("lit", &message.id.0))
                .test_support()
                .absolute()
                .inset_0()
                .bg(look::lit(cx))
                // On a light sheet the colour alone can hardly be seen.
                .border_y_1()
                .border_color(cx.theme().primary.opacity(0.4))
                .opacity(bright)
                .child(edge)
        });
        let line = h_flex()
            .id(id("message", &message.id.0))
            .test_support()
            .aria_label(label)
            .group(group.clone())
            .relative()
            .items_start()
            .w_full()
            .gap(dp(if talk == Talk::Dense { 10. } else { 14. }))
            .px(dp(24.))
            .py(dp(2.))
            .when(mine, |line| line.flex_row_reverse())
            .when(place.named && talk != Talk::Dense, |line| {
                line.mt(dp(14.)).pt(dp(4.))
            })
            .when(message.to_me, |line| line.bg(look::called(cx)))
            .hover(|line| line.bg(hovered))
            .children(to_me)
            .children(light)
            .child(face)
            .child(body)
            .children(can.clone().map(|can| self.actions(can, mine, group, cx)));
        let line = match can {
            Some(can) => line
                .context_menu(move |menu, _, cx| {
                    let picture = screen.update(cx, |screen, cx| screen.pointed_at(can.id, cx));
                    let menu = with_picture(menu, picture.ok().flatten(), &screen);
                    menu_of(menu, &can, &screen)
                })
                .into_any_element(),
            None => line.into_any_element(),
        };
        let row = v_flex()
            .w_full()
            .children(place.day.map(|day| {
                let today = ZonedDateTime::now().date();
                div()
                    .w_full()
                    .pt(dp(22.))
                    .text_center()
                    .text_size(dp(13.))
                    .text_color(cx.theme().faint())
                    .child(words::day(day, today))
            }))
            .child(line);
        let light = self.faces.read(cx).guise(message.author).own();
        self.arriving(row, message.id, light, cx)
    }

    /// In bubbles a card is a bubble of its own.
    fn files(&mut self, message: &Message, mine: bool, cx: &mut Context<Self>) -> Option<Div> {
        if message.files.is_empty() {
            return None;
        }
        let files = message.files.iter().cloned();
        let (pictures, others): (Vec<_>, Vec<_>) =
            files.partition(|file| self.is_picture(file, cx));
        let pictures = (!pictures.is_empty()).then(|| {
            h_flex()
                .when(mine, |line| line.justify_end())
                .child(self.pack((message.id, message.author), &pictures, cx))
        });
        let cards: Vec<_> = others
            .iter()
            .enumerate()
            .map(|(at, file)| {
                // The same file may be there twice.
                h_flex()
                    .id(("card", at))
                    .w_full()
                    .when(mine, |line| line.justify_end())
                    .child(self.card(file, message.author, mine, cx))
            })
            .collect();
        let files = v_flex()
            .w_full()
            .min_w_0()
            .gap(dp(8.))
            .pt(dp(6.))
            .pb(dp(2.));
        Some(files.children(pictures).children(cards))
    }

    /// Every scroll draws a frame, so it is enough to look at each of them.
    pub fn load_older(&mut self, cx: &App) {
        let first = self.feed.messages().first().map(Message::order);
        let close = self.rows.read(cx).logical_scroll_top().item_ix < EARLY;
        if self.feed.asked || self.feed.is_whole() || !close {
            return;
        }
        if let (Some(channel), Some(before)) = (self.channel, first) {
            self.feed.asked = true;
            self.send(Command::Older { channel, before });
        }
    }

    /// This row is being drawn, so the person is not far from it.
    fn load_newer(&mut self, row: usize) {
        let messages = self.feed.messages();
        let close = row + EARLY >= messages.len();
        if self.feed.asked_newer || self.feed.has_end() || !close {
            return;
        }
        let last = messages.last().map(Message::order);
        if let (Some(channel), Some(after)) = (self.channel, last) {
            self.feed.asked_newer = true;
            self.send(Command::Newer { channel, after });
        }
    }

    fn name_and_time(
        &self,
        message: &Message,
        time: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let name = self.name_of(message.author);
        let place = (Layer::Group, Ground::Sheet);
        let (faces, seen) = (self.faces.read(cx), self.presence(message.id, cx));
        let nick = faces.nick((message.author, name.clone()), place, seen, cx);
        // In a script the names are in a narrow column.
        let has_room = look::taste(cx).talk != Talk::Dense;
        let badge = faces.badge(message.author).filter(|_| has_room);
        let badge = badge.map(|badge| badge.draw(message.author, Ground::Sheet, cx));
        h_flex()
            .max_w_full()
            .items_baseline()
            .gap(dp(8.))
            .child(
                div()
                    .id(id("name", &message.id.0))
                    .test_support()
                    .aria_label(name)
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(nick),
            )
            .children(badge)
            .child(
                div()
                    .flex_none()
                    .text_size(dp(12.5))
                    .text_color(cx.theme().faint())
                    .child(time),
            )
    }

    /// A click leads to the message it is from.
    fn quote(
        &self,
        answer: EventId,
        reply: &Reply,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let from = self.channel.filter(|_| reply.author.is_some());
        let from = from.map(|channel| (channel, reply.to));
        let quoted = match (reply.author, &reply.text) {
            (None, _) => say::LOST_REPLY.to_string(),
            (Some(_), None) => say::DELETED.to_string(),
            (Some(author), Some(text)) => {
                let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
                format!("{}: {line}", self.name_of(author))
            }
        };
        let (bright, back) = (cx.theme().foreground, cx.theme().faint().opacity(0.06));
        div()
            .id(id("quote", &answer.0))
            .test_support()
            .my(dp(3.))
            .pl(dp(10.))
            .pr(dp(8.))
            .border_l_2()
            .border_color(cx.theme().primary.opacity(0.7))
            .text_size(dp(13.5))
            .text_color(cx.theme().muted_foreground)
            .truncate()
            .when_some(from, |quote, (channel, message)| {
                quote
                    .cursor_pointer()
                    .hover(|quote| quote.text_color(bright).bg(back))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go_to(channel, message, window, cx);
                    }))
            })
            .child(quoted)
    }

    fn text(&self, message: &Message, mine: bool, cx: &mut Context<Self>) -> AnyElement {
        let line = div()
            .id(id("words", &message.id.0))
            .test_support()
            .max_w_full()
            .min_w_0()
            .line_height(dp(23.));
        let Some(text) = message.text.clone() else {
            let line = line.text_color(cx.theme().faint()).child(say::DELETED);
            return self.fading(line, message.id, cx).into_any_element();
        };
        let text = SharedString::from(text);
        let links = links(&text);
        // On a tinted bubble the accent can hardly be seen.
        let accent = match mine {
            true => HighlightStyle {
                underline: Some(UnderlineStyle {
                    thickness: px(1.),
                    ..UnderlineStyle::default()
                }),
                ..HighlightStyle::default()
            },
            false => HighlightStyle::color(cx.theme().primary),
        };
        let mut highlights: Vec<_> = links.iter().map(|link| (link.clone(), accent)).collect();
        let name = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            ..match mine {
                true => HighlightStyle::default(),
                false => accent,
            }
        };
        let names = free(&text, &message.names, &links);
        highlights.extend(names.map(|place| (place.clone(), name)));
        highlights.sort_by_key(|(place, _)| place.start);
        let shown =
            SelectableText::new(id("text", &message.id.0), text.clone()).highlights(highlights);
        // The text that can be selected knows nothing about clicks, so the
        // same text lies over it unseen and catches those on links.
        let clicks = (!links.is_empty()).then(|| {
            let addresses: Vec<_> = links
                .iter()
                .map(|link| text[link.clone()].to_string())
                .collect();
            let unseen = StyledText::new(text.clone());
            div()
                .absolute()
                .inset_0()
                .text_color(transparent_black())
                .child(
                    InteractiveText::new(id("links", &message.id.0), unseen).on_click(
                        links,
                        move |link, window, cx| {
                            follow(&addresses[link], window, cx);
                        },
                    ),
                )
        });
        let edited = message.edited.then(|| {
            div()
                .text_size(dp(12.))
                .line_height(dp(16.))
                .text_color(cx.theme().faint())
                .child(say::EDITED)
        });
        line.child(div().relative().child(shown).children(clicks))
            .children(edited)
            .into_any_element()
    }

    fn can(&self, message: &Message) -> Option<Can> {
        let mine = message.author == self.group.me;
        let text = message.text.clone()?;
        let writes = self.may_write();
        (writes || !text.is_empty()).then(|| Can {
            id: message.id,
            text,
            reply: writes,
            edit: writes && mine,
            delete: writes && (mine || self.may(Right::Clean)),
        })
    }

    /// The picture that was pressed with the right button, if it can go to the
    /// album.
    fn pointed_at(&mut self, message: EventId, cx: &App) -> Option<File> {
        let (of, file) = self.pointed.take()?;
        let is_here = self.delivery(&file) == Delivery::Here;
        let is_wanted = self.stories.read(cx).takes_photos();
        (of == message && is_here && is_wanted).then_some(file)
    }

    /// Buttons that appear under the mouse.
    fn actions(
        &self,
        can: Can,
        mine: bool,
        group: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let message = can.id;
        let screen = cx.weak_entity();
        let choosing = Choosing::For(message);
        h_flex()
            .absolute()
            .top(dp(-14.))
            // Not over the words.
            .map(|actions| match mine {
                true => actions.left(dp(20.)),
                false => actions.right(dp(20.)),
            })
            .p(dp(2.))
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().popover)
            .when(self.choosing != Some(choosing), |actions| {
                actions
                    .invisible()
                    .group_hover(group, |actions| actions.visible())
            })
            .child(self.faces.read(cx).finery().cover(Layer::Group))
            .when(can.reply, |actions| {
                let reply = Button::new(id("reply", &message.0))
                    .active(gives_way)
                    .ghost()
                    .icon(IconName::Reply)
                    .tooltip(say::REPLY)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.reply(message, window, cx);
                    }));
                actions.child(self.smile(choosing, cx)).child(reply)
            })
            .child(
                Button::new(id("more", &message.0))
                    .active(gives_way)
                    .ghost()
                    .icon(IconName::Ellipsis)
                    .accessibility_label(say::MORE)
                    .dropdown_menu(move |menu, _, _| menu_of(menu, &can, &screen)),
            )
    }
}

/// What a message says, or what is in it if there are no words.
pub fn in_words(text: &str, files: &[File]) -> String {
    match text.is_empty() && !files.is_empty() {
        true => words::files::gist(files),
        false => text.into(),
    }
}

fn with_picture(
    menu: PopupMenu,
    picture: Option<File>,
    screen: &WeakEntity<GroupScreen>,
) -> PopupMenu {
    let Some(file) = picture else {
        return menu;
    };
    let screen = screen.clone();
    let add = PopupMenuItem::new(words::stories::FROM_CHAT)
        .icon(IconName::ImagePlus)
        .on_click(move |_, window, cx| {
            let _ = screen.update(cx, |screen, cx| {
                let stories = &screen.stories;
                stories.update(cx, |stories, cx| stories.add_file(&file, window, cx));
            });
        });
    menu.item(add).separator()
}

fn menu_of(menu: PopupMenu, can: &Can, screen: &WeakEntity<GroupScreen>) -> PopupMenu {
    let id = can.id;
    let item =
        |label: &'static str,
         icon: IconName,
         act: fn(&mut GroupScreen, EventId, &mut Window, &mut Context<GroupScreen>)| {
            let screen = screen.clone();
            PopupMenuItem::new(label)
                .icon(icon)
                .on_click(move |_, window, cx| {
                    let _ = screen.update(cx, |screen, cx| act(screen, id, window, cx));
                })
        };
    let text = can.text.clone();
    let copy = PopupMenuItem::new(say::COPY)
        .icon(IconName::Copy)
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        });
    let reply = item(say::REPLY, IconName::Reply, GroupScreen::reply);
    menu.when(can.reply, |menu| menu.item(reply))
        .when(!can.text.is_empty(), |menu| menu.item(copy))
        .when(can.edit, |menu| {
            menu.item(item(say::EDIT, IconName::Pencil, GroupScreen::edit))
        })
        .when(can.delete, |menu| {
            menu.separator()
                .item(item(say::DELETE, IconName::Trash, GroupScreen::ask_to_delete).danger())
        })
}
