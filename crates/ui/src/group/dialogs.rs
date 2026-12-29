//! Everything that asks or shows something over the group.

use aravan_protocol::EventId;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Window};

use super::GroupScreen;
use super::text::{is_disguised, site};
use crate::board::{Ask, show};
use crate::link::{Command, Question};
use crate::secret::Secret;
use crate::words::group as say;

/// Opens a link, but first asks about one that is not what it seems.
pub fn follow(link: &str, window: &mut Window, cx: &mut App) {
    let site = site(link);
    if !is_disguised(site) {
        return cx.open_url(link);
    }
    let link = link.to_string();
    let ask = Ask {
        icon: IconName::ShieldAlert,
        title: say::FOLLOW_ASK.into(),
        about: say::disguised(site).into(),
        yes: say::FOLLOW_ANYWAY,
        no: None,
        bad: true,
    };
    ask.ask(move |_, cx| cx.open_url(&link), window, cx);
}

impl GroupScreen {
    pub fn show_secret(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        let secret = cx.new(|_| Secret::new(question));
        self.secret = Some(secret.clone());
        self.send(Command::Ask(question));
        let screen = cx.weak_entity();
        let gone = move |cx: &mut App| {
            let _ = screen.update(cx, |screen, _| screen.secret = None);
        };
        show(secret, gone, window, cx);
    }

    pub fn ask_to_delete(&mut self, id: EventId, window: &mut Window, cx: &mut Context<Self>) {
        let commands = self.commands.clone();
        let ask = Ask {
            icon: IconName::Trash,
            title: say::DELETE_ASK.into(),
            about: say::DELETE_ABOUT.into(),
            yes: say::DELETE,
            no: None,
            bad: true,
        };
        let then = move |_: &mut Window, _: &mut App| {
            let _ = commands.send(Command::Delete(id));
        };
        ask.ask(then, window, cx);
    }
}
