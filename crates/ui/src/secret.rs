//! A link for a friend. The view forgets it as soon as it is closed.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{ClipboardItem, Context, SharedString, Window, div};

use crate::board::{Board, Sign, about, board, body, button, foot};

use crate::look::dp;
use crate::words::group as say;

#[derive(Default)]
pub struct Secret {
    answer: Option<SharedString>,
    copied: bool,
}

const WIDE: f32 = 480.;

impl Secret {
    pub fn answer(&mut self, answer: String, cx: &mut Context<Self>) {
        self.answer = Some(answer.into());
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(answer) = &self.answer {
            cx.write_to_clipboard(ClipboardItem::new_string(answer.to_string()));
            self.copied = true;
            cx.notify();
        }
    }
}

impl Board for Secret {
    fn board(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let sign = Sign {
            icon: IconName::UserPlus,
            name: Some(say::INVITE.into()),
            bad: false,
        };
        let theme = cx.theme();
        let link = match &self.answer {
            None => h_flex()
                .h(dp(90.))
                .w_full()
                .justify_center()
                .child(Spinner::new())
                .into_any_element(),
            Some(answer) => div()
                .id("secret-link")
                .test_support()
                .aria_label(answer.clone())
                .w_full()
                .max_h(dp(150.))
                .overflow_y_scroll()
                .p(dp(14.))
                .rounded(theme.radius)
                .bg(theme.muted)
                .text_size(dp(13.))
                .child(answer.clone())
                .into_any_element(),
        };
        let (label, icon) = match self.copied {
            true => (say::COPIED, IconName::Check),
            false => (say::COPY, IconName::Copy),
        };
        let copy = button("copy")
            .primary()
            .flex_1()
            .icon(icon)
            .label(label)
            .disabled(self.answer.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.copy(cx)));
        board(dialog, WIDE, sign, window, cx)
            .child(body().child(about(say::INVITE_ABOUT, cx)).child(link))
            .footer(foot().child(copy))
    }
}
