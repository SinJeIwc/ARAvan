//! A question that is answered with one of two buttons.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, FontWeight, SharedString, Window, div};

use super::{Sign, about, board, body, button, cancel, foot};
use crate::look::dp;

pub struct Ask {
    pub icon: IconName,
    pub title: SharedString,
    pub about: SharedString,
    pub yes: &'static str,
    /// Instead of the usual word.
    pub no: Option<&'static str>,
    /// It cannot be undone.
    pub bad: bool,
}

const WIDE: f32 = 440.;

/// It may be long, so it is under the landscape.
pub fn question(title: impl Into<SharedString>, details: impl Into<SharedString>, cx: &App) -> Div {
    let title = title.into();
    let title = div()
        .id("question")
        .test_support()
        .aria_label(title.clone())
        .text_size(dp(19.))
        .line_height(dp(25.))
        .font_weight(FontWeight::BOLD)
        .child(title);
    let details = details.into();
    let about = about(details.clone(), cx)
        .id("question-about")
        .test_support()
        .aria_label(details);
    body().gap(dp(8.)).child(title).child(about)
}

impl Ask {
    pub fn ask(
        self,
        then: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let yes = Rc::new(move |window: &mut Window, cx: &mut App| {
            window.close_dialog(cx);
            then(window, cx);
        });
        window.open_dialog(cx, move |dialog, window, cx| {
            let sign = Sign {
                icon: self.icon,
                name: None,
                bad: self.bad,
            };
            let act = button("ok").label(self.yes);
            let act = match self.bad {
                true => act.danger(),
                false => act.primary(),
            };
            let (pressed, entered) = (yes.clone(), yes.clone());
            let no = cancel().when_some(self.no, |no, label| no.label(label));
            board(dialog, WIDE, sign, window, cx)
                .on_ok(move |_, window, cx| {
                    entered(window, cx);
                    false
                })
                .child(question(self.title.clone(), self.about.clone(), cx))
                .footer(
                    foot()
                        .child(no)
                        .child(act.on_click(move |_, window, cx| pressed(window, cx))),
                )
        });
    }
}
