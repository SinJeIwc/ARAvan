//! Everything that asks or shows something over the group.

use std::path::PathBuf;

use aravan_protocol::EventId;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Window, div, px};

use super::GroupScreen;
use crate::files;
use crate::link::{Command, Question};
use crate::look::face::prepare;
use crate::look::{dp, gives_way};
use crate::secret::Secret;
use crate::words::group as say;

/// Asks how to call a channel or a room.
pub struct Naming {
    pub title: &'static str,
    pub label: &'static str,
    /// Its id and what is written on it.
    pub button: (&'static str, &'static str),
    /// How it is called now, if it is there.
    pub name: String,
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
        let Naming {
            title,
            label,
            button: (button, act),
            name: before,
        } = ask;
        let name = cx.new(|cx| {
            let field = InputState::new(window, cx).placeholder(label);
            field.default_value(before.clone())
        });
        let create = {
            let (commands, name) = (self.commands.clone(), name.clone());
            move |window: &mut Window, cx: &mut gpui_kit::App| {
                let name = name.read(cx).value().trim().to_string();
                if name.is_empty() {
                    return;
                }
                if name != before {
                    let _ = commands.send(command(name));
                }
                window.close_dialog(cx);
            }
        };
        let entered = create.clone();
        window
            .subscribe(&name, cx, move |_, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    entered(window, cx);
                }
            })
            .detach();
        name.update(cx, |name, cx| {
            name.focus(window, cx);
            name.select_all(window, cx);
        });
        window.open_dialog(cx, move |dialog, _, _| {
            let create = create.clone();
            dialog.title(title).w(px(400.)).p(dp(24.)).child(
                v_flex()
                    .pt(dp(4.))
                    .gap(dp(16.))
                    .child(
                        Input::new(&name)
                            .id("name-field")
                            .aria_label(label)
                            .large()
                            .h(dp(44.)),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap(dp(8.))
                            .child(
                                Button::new("cancel")
                                    .active(gives_way)
                                    .ghost()
                                    .h(dp(40.))
                                    .px(dp(16.))
                                    .label(say::CANCEL)
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                Button::new(button)
                                    .active(gives_way)
                                    .primary()
                                    .h(dp(40.))
                                    .px(dp(16.))
                                    .label(act)
                                    .on_click(move |_, window, cx| create(window, cx)),
                            ),
                    ),
            )
        });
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
