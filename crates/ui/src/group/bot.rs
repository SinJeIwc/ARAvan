//! The note of the bot: what was said today, or an answer to a question from
//! the field. It lies over the field, only the one who asked sees it, and it
//! goes away with the window. Nothing of it becomes a message.

use aravan_protocol::ChannelId;
use gpui_kit::assets::IconName;
use gpui_kit::base::{SelectableText, TestSupportExt as _};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, SharedString, div};

use super::GroupScreen;
use crate::link::{Command, Said};
use crate::look::{Look as _, dp, gives_way};
use crate::words::bot as say;

/// The answer of a day is a few sentences. A model that has run away with
/// itself does not push the field off the window.
const MOST_HIGH: f32 = 260.;

/// What the bot has been asked and what has come of it.
pub struct Note {
    /// In another channel it is not shown: the answer is about this one.
    channel: ChannelId,
    /// What the person asked, or the day if they asked for the summary.
    about: SharedString,
    said: Step,
}

enum Step {
    /// The model is thinking. It takes seconds, sometimes a minute.
    Thinking,
    Answer(SharedString),
    Trouble(SharedString),
}

impl Note {
    fn new(channel: ChannelId, about: SharedString, said: Step) -> Note {
        Note {
            channel,
            about,
            said,
        }
    }
}

impl GroupScreen {
    /// The open channel, told shortly. Nothing is sent if the person is not in
    /// a channel at all.
    pub(super) fn sum_up_the_day(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channel else { return };
        let about = say::SUM_UP.into();
        self.note = Some(Note::new(channel, about, Step::Thinking));
        self.send(Command::SumUpTheDay(channel));
        cx.notify();
    }

    /// What the person has written after `/bot`. Without a question the note
    /// only says what the bot is good for: the model is not bothered.
    pub(super) fn ask_the_bot(&mut self, question: &str, cx: &mut Context<Self>) {
        let Some(channel) = self.channel else { return };
        let question = question.trim();
        let about = say::asked(question).into();
        if question.is_empty() {
            let told = Step::Trouble(say::ASK_SOMETHING.into());
            self.note = Some(Note::new(channel, say::NAME.into(), told));
            return cx.notify();
        }
        self.note = Some(Note::new(channel, about, Step::Thinking));
        self.send(Command::AskBot {
            channel,
            question: question.into(),
        });
        cx.notify();
    }

    /// The model has answered. If the note is gone, the person is not waiting
    /// for it any more, and nothing is shown.
    pub(super) fn hear_the_bot(&mut self, said: Said, cx: &mut Context<Self>) {
        let Some(note) = &mut self.note else { return };
        note.said = match said {
            Said::Answer(text) => Step::Answer(text.into()),
            Said::Trouble(text) => Step::Trouble(text.into()),
        };
        cx.notify();
    }

    pub(super) fn forget_the_bot(&mut self, cx: &mut Context<Self>) {
        if self.note.take().is_some() {
            self.send(Command::ForgetBot);
            cx.notify();
        }
    }

    /// Whether there is something of the bot to put away with Escape.
    pub(super) fn has_note(&self) -> bool {
        self.note.is_some()
    }

    /// Over the field, in the channel the answer is about.
    pub(super) fn bot_note(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let note = self
            .note
            .as_ref()
            .filter(|note| Some(note.channel) == self.channel)?;
        let about = h_flex()
            .w_full()
            .gap(dp(8.))
            .items_center()
            .child(Icon::from(IconName::Bot).size(dp(18.)).flex_none())
            .child(
                div()
                    .id("bot-about")
                    .test_support()
                    .aria_label(note.about.clone())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(dp(13.))
                    .font_weight(gpui_kit::FontWeight(650.))
                    .child(note.about.clone()),
            )
            .child(
                Button::new("bot-close")
                    .active(gives_way)
                    .ghost()
                    .icon(IconName::X)
                    .tooltip(say::CLOSE)
                    .on_click(cx.listener(|this, _, _, cx| this.forget_the_bot(cx))),
            );
        let said = match &note.said {
            Step::Thinking => div()
                .id("bot-thinking")
                .test_support()
                .aria_label(say::THINKING)
                .text_color(cx.theme().muted_foreground)
                .child(say::THINKING)
                .into_any_element(),
            Step::Trouble(text) => div()
                .id("bot-trouble")
                .test_support()
                .aria_label(text.clone())
                .text_color(cx.theme().danger)
                .child(text.clone())
                .into_any_element(),
            Step::Answer(text) => div()
                .id("bot-answer")
                .test_support()
                .aria_label(text.clone())
                .max_h(dp(MOST_HIGH))
                .overflow_y_scroll()
                .child(SelectableText::new("bot-text", text.clone()))
                .into_any_element(),
        };
        let is_answer = matches!(note.said, Step::Answer(_));
        let note = v_flex()
            .id("bot")
            .test_support()
            .aria_label(say::NAME)
            .flex_none()
            .mx(dp(16.))
            .mb(dp(8.))
            .py(dp(10.))
            .pl(dp(14.))
            .pr(dp(8.))
            .gap(dp(6.))
            .rounded(cx.theme().radius)
            .bg(cx.theme().faint().opacity(0.07))
            .text_size(dp(14.))
            .line_height(dp(21.))
            .child(about)
            .child(said)
            // Nobody must take a retelling for the words of a friend.
            .when(is_answer, |note| {
                note.child(
                    div()
                        .id("bot-mine")
                        .test_support()
                        .aria_label(say::ONLY_YOURS)
                        .text_size(dp(12.))
                        .text_color(cx.theme().faint())
                        .child(say::ONLY_YOURS),
                )
            });
        Some(note.into_any_element())
    }
}
