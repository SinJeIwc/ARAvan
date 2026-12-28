//! Asks for the 24 words before something that only their owner may do. The
//! words are forgotten together with the view.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, SharedString, Subscription, Window, div};
use tokio::sync::mpsc::UnboundedSender;

use crate::board::{Board, Sign, about, board, body, button, cancel, foot};
use crate::link::{Command, Deed};
use crate::look::dp;
use crate::words::household as say;

const WIDE: f32 = 480.;

pub struct Oath {
    commands: UnboundedSender<Command>,
    deed: Deed,
    words: Entity<TextareaState>,
    waiting: bool,
    trouble: Option<SharedString>,
    _typing: Subscription,
}

/// The question, what follows from it and the button.
fn wording(deed: Deed) -> [&'static str; 3] {
    match deed {
        Deed::StepDown => [say::STEP_DOWN, say::STEP_DOWN_DETAILS, say::DO_STEP_DOWN],
        Deed::Leave => [say::LEAVE, say::LEAVE_DETAILS, say::DO_LEAVE],
        Deed::CutOffThisComputer => [say::CUT_OFF, say::CUT_OFF_DETAILS, say::DO_CUT_OFF],
        Deed::Disown(_) => [say::DISOWN_ASK, say::DISOWN_OWN_ABOUT, say::DO_DISOWN],
    }
}

impl Oath {
    pub fn new(
        deed: Deed,
        commands: UnboundedSender<Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Oath {
        let words = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(say::WORDS_EXAMPLE)
                .auto_grow(3, 5)
                .submit_on_enter(true)
        });
        let typing = cx.subscribe(&words, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } => this.swear(cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        words.update(cx, |words, cx| words.focus(window, cx));
        Oath {
            commands,
            deed,
            words,
            waiting: false,
            trouble: None,
            _typing: typing,
        }
    }

    /// It was not done.
    pub fn stop(&mut self, trouble: String, cx: &mut Context<Self>) {
        (self.waiting, self.trouble) = (false, Some(trouble.into()));
        cx.notify();
    }

    fn swear(&mut self, cx: &mut Context<Self>) {
        let words = self.words.read(cx).value().trim().to_string();
        if self.waiting || words.is_empty() {
            return;
        }
        (self.waiting, self.trouble) = (true, None);
        let deed = self.deed;
        let _ = self.commands.send(Command::Swear { deed, words });
        cx.notify();
    }
}

impl Board for Oath {
    fn board(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let [name, details, go] = wording(self.deed);
        let icon = match self.deed {
            Deed::StepDown => IconName::Crown,
            Deed::Leave => IconName::LogOut,
            Deed::CutOffThisComputer => IconName::Unplug,
            Deed::Disown(_) => IconName::Undo2,
        };
        let sign = Sign {
            icon,
            name: Some(name.into()),
            bad: true,
        };
        let trouble = self.trouble.clone().map(|trouble| {
            div()
                .id("oath-trouble")
                .test_support()
                .aria_label(trouble.clone())
                .line_height(dp(22.))
                .text_color(cx.theme().danger)
                .child(trouble)
        });
        let is_empty = self.words.read(cx).value().trim().is_empty();
        let swear = button("swear")
            .danger()
            .label(go)
            .loading(self.waiting)
            .disabled(is_empty)
            .on_click(cx.listener(|this, _, _, cx| this.swear(cx)));
        let words = Textarea::new(&self.words)
            .aria_label(say::WORDS)
            .disabled(self.waiting)
            .large();
        board(dialog, WIDE, sign, window, cx)
            .child(
                body()
                    .child(about(details, cx))
                    .child(words)
                    .children(trouble),
            )
            .footer(foot().child(cancel()).child(swear))
    }
}
