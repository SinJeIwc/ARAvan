//! Everything that asks or shows something over the group.

use std::path::PathBuf;

use aravan_protocol::EventId;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Window, div, px};

use super::GroupScreen;
use super::text::{is_disguised, site};
use crate::files;
use crate::link::{Command, Question};
use crate::look::dp;
use crate::look::face::prepare;
use crate::naming::Naming;
use crate::secret::Secret;
use crate::words::group as say;

/// Opens a link, but first asks about one that is not what it seems.
pub fn follow(link: &str, window: &mut Window, cx: &mut App) {
    let site = site(link);
    if !is_disguised(site) {
        return cx.open_url(link);
    }
    let (link, about) = (link.to_string(), say::disguised(site));
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let link = link.clone();
        dialog
            .confirm()
            .title(say::FOLLOW_ASK)
            .description(about.clone())
            .ok_text(say::FOLLOW_ANYWAY)
            .ok_variant(ButtonVariant::Danger)
            .cancel_text(say::CANCEL)
            .on_ok(move |_, _, cx| {
                cx.open_url(&link);
                true
            })
    });
}

impl GroupScreen {
    pub fn show_secret(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        let (title, about) = match question {
            Question::Invite => (say::INVITE, say::INVITE_ABOUT),
            Question::DeviceLink => (say::DEVICE, say::DEVICE_ABOUT),
        };
        let secret = cx.new(|_| Secret::new(question));
        self.secret = Some(secret.clone());
        self.send(Command::Ask(question));
        let screen = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let screen = screen.clone();
            dialog
                .title(title)
                .w(px(480.))
                .p(dp(24.))
                .on_close(move |_, _, cx| {
                    let _ = screen.update(cx, |screen, _| screen.secret = None);
                })
                .child(
                    v_flex()
                        .gap(dp(16.))
                        .child(
                            div()
                                .line_height(dp(22.))
                                .text_color(cx.theme().muted_foreground)
                                .child(about),
                        )
                        .child(secret.clone()),
                )
        });
    }

    pub fn ask_channel_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = Naming {
            title: say::NEW_CHANNEL,
            label: say::CHANNEL_NAME,
            button: ("create-channel", say::CREATE),
            name: String::new(),
        };
        self.ask_name(ask, Command::AddChannel, window, cx);
    }

    pub fn ask_name(
        &mut self,
        ask: Naming,
        command: impl Fn(String) -> Command + Clone + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let commands = self.commands.clone();
        let then = move |name, _: &mut Window, _: &mut App| {
            let _ = commands.send(command(name));
        };
        ask.ask(then, window, cx);
    }

    pub fn ask_to_delete(&mut self, id: EventId, window: &mut Window, cx: &mut Context<Self>) {
        let commands = self.commands.clone();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let commands = commands.clone();
            dialog
                .confirm()
                .title(say::DELETE_ASK)
                .description(say::DELETE_ABOUT)
                .ok_text(say::DELETE)
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(say::CANCEL)
                .on_ok(move |_, _, _| {
                    let _ = commands.send(Command::Delete(id));
                    true
                })
        });
    }

    // ---------- the picture ----------

    pub fn choose_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        files::choose(window, cx, Self::set_picture);
    }

    pub fn set_picture(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let prepared = files::picture(file, prepare, window, cx, |screen, picture, _| {
            if picture.is_some() {
                screen.send(Command::Avatar(picture));
            }
        });
        self.preparing = Some(prepared);
    }

    pub fn remove_picture(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.preparing = None;
        self.send(Command::Avatar(None));
    }
}
