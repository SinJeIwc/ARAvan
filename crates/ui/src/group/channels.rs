//! What can be done with a channel or a voice room from its menu.

use aravan_protocol::ChannelId;
use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::{Context, WeakEntity, Window};

use super::dialogs::Naming;
use super::{Feed, GroupScreen};
use crate::link::Command;
use crate::words::group as say;

/// It lies over a row of the sidebar and is made when it is opened, so it
/// keeps everything it needs.
#[derive(Clone)]
pub(super) struct Menu {
    pub id: ChannelId,
    pub name: String,
    /// Rooms cannot be muted.
    pub muted: Option<bool>,
    pub rename: bool,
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
            .when(self.rename, |menu| {
                menu.item(item(say::RENAME, IconName::Pencil, Menu::ask_for_a_name))
            })
            .when(self.delete, |menu| {
                let delete = item(say::DELETE, IconName::Trash, Menu::ask_to_delete);
                menu.separator().item(delete.danger())
            })
    }

    fn ask_for_a_name(
        &self,
        screen: &mut GroupScreen,
        window: &mut Window,
        cx: &mut Context<GroupScreen>,
    ) {
        let (title, label) = match self.muted {
            Some(_) => (say::RENAME_CHANNEL, say::CHANNEL_NAME),
            None => (say::RENAME_ROOM, crate::words::room::NAME),
        };
        let ask = Naming {
            title,
            label,
            button: ("rename", say::SAVE),
            name: self.name.clone(),
        };
        let channel = self.id;
        let rename = move |name| Command::RenameChannel { channel, name };
        screen.ask_name(ask, rename, window, cx);
    }

    fn ask_to_delete(
        &self,
        screen: &mut GroupScreen,
        window: &mut Window,
        cx: &mut Context<GroupScreen>,
    ) {
        let (title, about) = match self.muted {
            Some(_) => (say::delete_channel(&self.name), say::DELETE_CHANNEL_ABOUT),
            None => (say::delete_room(&self.name), say::DELETE_ROOM_ABOUT),
        };
        let (commands, id) = (screen.commands.clone(), self.id);
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let commands = commands.clone();
            dialog
                .confirm()
                .title(title.clone())
                .description(about)
                .ok_text(say::DELETE)
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(say::CANCEL)
                .on_ok(move |_, _, _| {
                    let _ = commands.send(Command::DeleteChannel(id));
                    true
                })
        });
    }
}

impl GroupScreen {
    pub(super) fn menu_for(
        &self,
        (id, name): (ChannelId, &str),
        muted: Option<bool>,
        cx: &Context<Self>,
    ) -> Menu {
        // Without a single channel there would be nowhere to write.
        let is_needed = muted.is_some() && self.group.channels.len() == 1;
        Menu {
            id,
            name: name.into(),
            muted,
            rename: self.may_write(),
            delete: self.may_write() && self.am_admin() && !is_needed,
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
