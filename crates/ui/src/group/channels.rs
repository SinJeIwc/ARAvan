//! What can be done with a channel or a voice room from its menu.

use std::ops::RangeInclusive;

use aravan_protocol::{ChannelId, ChannelLook, Right};
use gpui_kit::assets::IconName;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, WeakEntity, Window};

use super::{Feed, GroupScreen};
use crate::board::{Answer, Ask, Dress, Kind, Naming};
use crate::link::Command;
use crate::look::signs;
use crate::scene::Place;
use crate::words::{self, group as say};

/// It lies over a row of the sidebar and is made when it is opened, so it
/// keeps everything it needs.
#[derive(Clone)]
pub(super) struct Menu {
    pub id: ChannelId,
    pub name: String,
    pub look: ChannelLook,
    /// Rooms cannot be muted.
    pub muted: Option<bool>,
    pub change: bool,
    pub delete: bool,
    pub screen: WeakEntity<GroupScreen>,
}

impl Menu {
    pub(super) fn show(self, menu: PopupMenu) -> PopupMenu {
        let item =
            |label: &'static str,
             icon: IconName,
             act: fn(&Menu, &mut GroupScreen, &mut Window, &mut Context<GroupScreen>)| {
                let this = self.clone();
                PopupMenuItem::new(label)
                    .icon(icon)
                    .on_click(move |_, window, cx| {
                        let _ = this
                            .screen
                            .update(cx, |screen, cx| act(&this, screen, window, cx));
                    })
            };
        let mute = self.muted.map(|muted| {
            let (label, icon) = match muted {
                true => (say::UNMUTE, IconName::Bell),
                false => (say::MUTE, IconName::BellOff),
            };
            item(label, icon, |this, screen, _, _| {
                screen.send(Command::Mute {
                    channel: this.id,
                    muted: this.muted == Some(false),
                });
            })
        });
        menu.when_some(mute, PopupMenu::item)
            .map(|menu| match (self.change, self.delete) {
                // The rest of it is in the dialog.
                (true, _) => menu.item(item(say::CHANGE, IconName::Pencil, Menu::change)),
                (_, true) => {
                    menu.item(item(say::DELETE, IconName::Trash, Menu::ask_to_delete).danger())
                }
                _ => menu,
            })
    }

    fn is_room(&self) -> bool {
        self.muted.is_none()
    }

    fn consequences(&self) -> &'static str {
        match self.is_room() {
            true => say::DELETE_ROOM_ABOUT,
            false => say::DELETE_CHANNEL_ABOUT,
        }
    }

    fn ask_to_delete(
        &self,
        screen: &mut GroupScreen,
        window: &mut Window,
        cx: &mut Context<GroupScreen>,
    ) {
        let ask = Ask {
            icon: IconName::Trash,
            title: say::delete_place(&self.name, self.is_room()).into(),
            about: self.consequences().into(),
            yes: say::DELETE,
            no: None,
            bad: true,
        };
        let (commands, channel) = (screen.commands.clone(), self.id);
        let then = move |_: &mut Window, _: &mut App| {
            let _ = commands.send(Command::DeleteChannel(channel));
        };
        ask.ask(then, window, cx);
    }

    fn change(&self, screen: &mut GroupScreen, window: &mut Window, cx: &mut Context<GroupScreen>) {
        let kind = if self.is_room() { room() } else { channel() };
        let naming = Naming {
            // It has the icon that it has.
            kinds: vec![Kind {
                suggests: 0,
                ..kind
            }],
            chosen: 0,
            name: Some(self.name.clone()),
            act: say::SAVE,
            delete: self.delete.then(|| self.consequences()),
            dress: Some(Dress {
                look: self.look,
                usual: Place::of(&self.id, ChannelLook::default()),
            }),
        };
        let (commands, channel) = (screen.commands.clone(), self.id);
        let then = move |answer, _: &mut Window, _: &mut App| {
            let _ = commands.send(match answer {
                Answer::Name { name, look, .. } => Command::ChangeChannel {
                    channel,
                    name,
                    look,
                },
                Answer::Delete => Command::DeleteChannel(channel),
            });
        };
        naming.ask(then, window, cx);
    }
}

fn channel() -> Kind {
    Kind {
        icon: signs::icon(0, false),
        suggests: 1,
        name: say::TALK,
        nameless: say::NEW_CHANNEL,
        field: say::CHANNEL_NAME,
        example: say::CHANNEL_EXAMPLE,
    }
}

fn room() -> Kind {
    Kind {
        icon: signs::icon(0, true),
        suggests: 7,
        name: say::VOICE,
        nameless: words::room::NEW,
        field: words::room::NAME,
        example: say::ROOM_EXAMPLE,
    }
}

/// The number that is the rarest among those that are taken. If there are
/// several, it is the next one from `first` on.
fn rarest(first: u8, all: RangeInclusive<u8>, taken: &[u8]) -> u8 {
    let around = (first..=*all.end()).chain(*all.start()..first);
    let count = |number: &u8| taken.iter().filter(|it| *it == number).count();
    around.min_by_key(count).unwrap_or(first)
}

impl GroupScreen {
    /// A new channel, or a room to talk in: whoever has pressed the wrong plus
    /// does not have to begin again.
    pub(super) fn make_a_place(
        &self,
        for_voice: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let naming = Naming {
            kinds: vec![channel(), room()],
            chosen: usize::from(for_voice),
            name: None,
            act: say::CREATE,
            delete: None,
            dress: Some(self.fresh()),
        };
        let commands = self.commands.clone();
        let then = move |answer, _: &mut Window, _: &mut App| {
            if let Answer::Name { kind, name, look } = answer {
                let _ = commands.send(Command::AddChannel {
                    name,
                    for_voice: kind == 1,
                    look,
                });
            }
        };
        naming.ask(then, window, cx);
    }

    /// The colour and the place that the fewest of the others have.
    fn fresh(&self) -> Dress {
        let channels = self.group.channels.iter().map(|it| (it.id, it.look));
        let rooms = self.group.rooms.iter().map(|it| (it.id, it.look));
        let all: Vec<_> = channels.chain(rooms).collect();
        let colours: Vec<_> = all.iter().map(|(_, look)| look.colour).collect();
        let places = all.iter().map(|(id, look)| Place::of(id, *look));
        let places: Vec<_> = places.map(Place::number).collect();
        let look = ChannelLook {
            icon: 0,
            colour: rarest(5, signs::tones(), &colours),
            place: rarest(Place::Sea.number(), signs::places(), &places),
        };
        Dress {
            look,
            usual: Place::Sea,
        }
    }

    pub(super) fn menu_for(
        &self,
        (id, name, look): (ChannelId, &str, ChannelLook),
        muted: Option<bool>,
        cx: &Context<Self>,
    ) -> Menu {
        // Without a single channel there would be nowhere to write.
        let is_needed = muted.is_some() && self.group.channels.len() == 1;
        Menu {
            id,
            name: name.into(),
            look,
            muted,
            change: self.may(Right::MakePlaces),
            delete: self.may(Right::DropPlaces) && !is_needed,
            screen: cx.weak_entity(),
        }
    }

    /// The channel that was open is not there any more. `at` is where it was.
    pub(super) fn go_beside(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let channels = &self.group.channels;
        let next = channels.get(at).or(channels.last());
        match next.map(|channel| channel.id) {
            Some(next) => self.open(next, window, cx),
            None => {
                self.channel = None;
                self.feed = Feed::default();
                self.rows.update(cx, |rows, cx| rows.reset(0, cx));
                self.look(window, cx);
            }
        }
    }
}
