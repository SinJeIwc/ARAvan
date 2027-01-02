//! Saying a message out loud instead of writing it.

use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme as _, Disableable, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, SharedString, div};

use super::GroupScreen;
use crate::link::{Command, LONGEST_NOTE};
use crate::look::{dp, gives_way};
use crate::words::group as say;

/// How often the time on the screen catches up with the time being spoken.
const AGAIN: Duration = Duration::from_millis(250);

impl GroupScreen {
    /// The button that starts a note. It is not here while one is going on:
    /// the row of the note itself stands in its place.
    pub(super) fn microphone(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("record")
            .active(gives_way)
            .ghost()
            .icon(IconName::Mic)
            .size(dp(34.))
            .mb(dp(2.))
            .accessibility_label(say::RECORD)
            .tooltip(say::RECORD)
            .disabled(self.composer.is_editing())
            .on_click(cx.listener(|this, _, _, cx| this.begin_a_note(cx)))
    }

    /// What stands in the field while a note is being spoken: that it is
    /// going, how long for, and a way to throw it away.
    pub(super) fn recording(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let said = match (self.composer.note, self.composer.said) {
            (Some(since), _) => Said::Going(since),
            (None, Some(long)) => Said::Done(long),
            (None, None) => return None,
        };
        let away = Button::new("drop-note")
            .active(gives_way)
            .ghost()
            .icon(IconName::Trash)
            .size(dp(34.))
            .mb(dp(2.))
            .accessibility_label(say::DROP_NOTE)
            .tooltip(say::DROP_NOTE)
            .on_click(cx.listener(|this, _, _, cx| this.drop_a_note(cx)));
        let row = h_flex()
            .flex_1()
            .min_w_0()
            .gap(dp(8.))
            .items_center()
            .px(dp(10.))
            .child(
                div()
                    .w(dp(8.))
                    .h(dp(8.))
                    .rounded_full()
                    // A note that is already said is not going on, and a red
                    // dot would say that it is.
                    .bg(match said {
                        Said::Going(_) => cx.theme().danger,
                        Said::Done(_) => cx.theme().muted_foreground,
                    }),
            )
            .child(
                div()
                    .text_size(dp(15.))
                    .child(SharedString::from(match said {
                        Said::Going(since) => say::recording(clock(since.elapsed())),
                        Said::Done(long) => say::said(clock(long)),
                    })),
            )
            .child(away);
        Some(row)
    }

    fn begin_a_note(&mut self, cx: &mut Context<Self>) {
        self.send(Command::Record);
        cx.notify();
    }

    fn drop_a_note(&mut self, cx: &mut Context<Self>) {
        self.composer.note = None;
        self.composer.said = None;
        self.send(Command::DropNote);
        cx.notify();
    }

    /// The program has told us whether the microphone opened. It does not
    /// while the person sits in a room, and then they are told why rather
    /// than left pressing a button that does nothing.
    pub(super) fn note_is_going(&mut self, going: bool, cx: &mut Context<Self>) {
        match going {
            true => {
                self.composer.note = Some(Instant::now());
                self.composer.trouble = None;
                self.keep_the_time(cx);
            }
            false => {
                if self.composer.note.is_none() {
                    self.composer.trouble = Some(say::NOT_IN_A_ROOM.into());
                }
                self.composer.note = None;
            }
        }
        cx.notify();
    }

    /// Draws the time again while the note goes on, and sends the note itself
    /// once it is as long as it may be: the sound stops being taken then, and
    /// a clock that went on running would be a lie.
    fn keep_the_time(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |screen, cx| {
            loop {
                cx.background_executor().timer(AGAIN).await;
                let going = screen.update(cx, |this, cx| {
                    let Some(since) = this.composer.note else {
                        return false;
                    };
                    if since.elapsed() >= LONGEST_NOTE {
                        this.hold_a_note(cx);
                        return false;
                    }
                    cx.notify();
                    true
                });
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Closes the microphone on a note that has grown as long as a note may
    /// be. What was said is kept, and sending it stays the person's own act:
    /// a note nobody meant to send must not leave on a timer.
    fn hold_a_note(&mut self, cx: &mut Context<Self>) {
        self.composer.note = None;
        self.send(Command::HoldNote);
        cx.notify();
    }

    /// The program has closed the microphone and holds what was said.
    pub(super) fn note_is_held(&mut self, long: Duration, cx: &mut Context<Self>) {
        self.composer.note = None;
        self.composer.said = Some(long);
        cx.notify();
    }

    /// Ends the note and sends it. The sound itself stays in the program; we
    /// only say where it goes.
    pub(super) fn submit_a_note(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channel else { return };
        self.composer.note = None;
        self.composer.said = None;
        let draft = self.composer.number();
        let reply_to = self.composer.replying_to();
        // Nothing can be put back if it fails, but the person has to be told.
        self.composer.sending_a_note(draft, channel);
        self.send(Command::SendNote {
            draft,
            channel,
            reply_to,
        });
        cx.notify();
    }
}

/// Minutes and seconds, as a clock shows them.
fn clock(long: Duration) -> String {
    let seconds = long.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::clock;
    use std::time::Duration;

    #[test]
    fn the_clock_reads_like_a_clock() {
        let long = Duration::from_secs;
        assert_eq!(clock(long(0)), "0:00");
        assert_eq!(clock(long(7)), "0:07");
        assert_eq!(clock(long(61)), "1:01");
        assert_eq!(clock(long(600)), "10:00");
    }
}

/// A note as the row shows it: still being spoken, or said and waiting.
#[derive(Clone, Copy)]
enum Said {
    Going(Instant),
    Done(Duration),
}
