//! Everything that asks or shows something over the group.

use std::path::PathBuf;

use aravan_protocol::EventId;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, PathPromptOptions, Window, div, px};

use super::GroupScreen;
use crate::link::{Command, Question};
use crate::look::dp;
use crate::look::face::prepare;
use crate::secret::Secret;
use crate::words::group as say;

/// Photos are smaller, and a film chosen by mistake would fill the memory.
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

impl GroupScreen {
    pub fn show_secret(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        let (title, about) = match question {
            Question::Invite => (say::INVITE, say::INVITE_ABOUT),
            Question::DeviceLink => (say::DEVICE, say::DEVICE_ABOUT),
            Question::Phrase => (say::PHRASE, say::PHRASE_ABOUT),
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
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(say::CHANNEL_NAME));
        let create = {
            let (commands, name) = (self.commands.clone(), name.clone());
            move |window: &mut Window, cx: &mut gpui_kit::App| {
                let name = name.read(cx).value().trim().to_string();
                if !name.is_empty() {
                    let _ = commands.send(Command::AddChannel(name));
                    window.close_dialog(cx);
                }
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
        name.update(cx, |name, cx| name.focus(window, cx));
        window.open_dialog(cx, move |dialog, _, _| {
            let create = create.clone();
            dialog.title(say::NEW_CHANNEL).w(px(400.)).p(dp(24.)).child(
                v_flex()
                    .pt(dp(4.))
                    .gap(dp(16.))
                    .child(
                        Input::new(&name)
                            .id("channel-name-field")
                            .aria_label(say::CHANNEL_NAME)
                            .large()
                            .h(dp(44.)),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap(dp(8.))
                            .child(
                                Button::new("cancel")
                                    .ghost()
                                    .h(dp(40.))
                                    .px(dp(16.))
                                    .label(say::CANCEL)
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                Button::new("create-channel")
                                    .primary()
                                    .h(dp(40.))
                                    .px(dp(16.))
                                    .label(say::CREATE)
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
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |screen, cx| {
            if let Ok(Ok(Some(files))) = chosen.await
                && let Some(file) = files.into_iter().next()
            {
                let _ = screen.update_in(cx, |screen, window, cx| {
                    screen.set_picture(file, window, cx);
                });
            }
        })
        .detach();
    }

    pub fn set_picture(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let prepared = cx.background_executor().spawn(async move {
            let size = std::fs::metadata(&file).map_err(|_| say::NOT_READ)?.len();
            if size > MAX_FILE_BYTES {
                return Err(say::NOT_A_PICTURE);
            }
            let bytes = std::fs::read(&file).map_err(|_| say::NOT_READ)?;
            prepare(&bytes).map_err(|_| say::NOT_A_PICTURE)
        });
        cx.spawn_in(window, async move |screen, cx| {
            let prepared = prepared.await;
            let _ = screen.update_in(cx, |screen, window, cx| match prepared {
                Ok(picture) => screen.send(Command::Avatar(Some(picture))),
                Err(why) => window.push_notification(Notification::error(why), cx),
            });
        })
        .detach();
    }

    pub fn remove_picture(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.send(Command::Avatar(None));
    }
}
