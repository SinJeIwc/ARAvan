//! The person listens to themselves before the friends do.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, SharedString, div};

use super::SoundPage;
use crate::link::{Command, Trial};
use crate::look::{dp, gives_way};
use crate::options::parts::note;
use crate::words::sound as say;

impl SoundPage {
    /// Nobody leaves the microphone open by accident.
    pub(super) fn stop_the_trial(&self) {
        if self.trial != Trial::Off {
            self.send(Command::EndTrial);
        }
    }

    pub(super) fn try_it(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.is_in_a_room {
            return vec![note(say::TRY_LATER, cx)];
        }
        let label: SharedString = match self.trial {
            Trial::Off | Trial::Unheard => say::TRY.into(),
            Trial::Waking => say::TRY_WAKING.into(),
            Trial::Speak(seconds) => say::try_speak(seconds).into(),
            Trial::Listen => say::TRY_LISTEN.into(),
        };
        let is_on = !matches!(self.trial, Trial::Off | Trial::Unheard);
        let button = Button::new("trial")
            .active(gives_way)
            .when(is_on, |button| button.primary())
            .accessibility_label(label.clone())
            .w_full()
            .h(dp(42.))
            .child(div().truncate().child(label))
            .on_click(cx.listener(|this, _, _, _| {
                this.send(match this.trial {
                    Trial::Off | Trial::Unheard => Command::BeginTrial,
                    Trial::Speak(_) => Command::ListenToTrial,
                    Trial::Waking | Trial::Listen => Command::EndTrial,
                });
            }));
        let about = match self.trial {
            Trial::Off | Trial::Waking => note(say::TRY_ABOUT, cx),
            Trial::Speak(_) => note(say::TRY_ENOUGH, cx),
            Trial::Listen => note(say::TRY_STOP, cx),
            Trial::Unheard => div()
                .id("unheard")
                .test_support()
                .aria_label(say::TRY_UNHEARD)
                .child(note(say::TRY_UNHEARD, cx))
                .into_any_element(),
        };
        vec![
            button.into_any_element(),
            div().h(dp(10.)).into_any_element(),
            about,
        ]
    }
}
