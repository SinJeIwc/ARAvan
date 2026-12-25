//! An invite or a link for another computer. The view forgets the secret as soon
//! as it is closed.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, ClipboardItem, Context, SharedString, Window, div};

use crate::link::Question;
use crate::look::{dp, gives_way};
use crate::words::group as say;

pub struct Secret {
    pub question: Question,
    answer: Option<SharedString>,
    copied: bool,
}

impl Secret {
    pub fn new(question: Question) -> Secret {
        Secret {
            question,
            answer: None,
            copied: false,
        }
    }

    pub fn answer(&mut self, answer: String, cx: &mut Context<Self>) {
        self.answer = Some(answer.into());
        cx.notify();
    }

    fn link(&self, answer: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let copy = match self.copied {
            true => Button::new("copy")
                .active(gives_way)
                .label(say::COPIED)
                .icon(IconName::Check),
            false => Button::new("copy")
                .active(gives_way)
                .label(say::COPY)
                .icon(IconName::Copy),
        };
        v_flex()
            .w_full()
            .gap(dp(14.))
            .child(
                div()
                    .id("secret-link")
                    .test_support()
                    .aria_label(answer.clone())
                    .w_full()
                    .max_h(dp(150.))
                    .overflow_y_scroll()
                    .p(dp(14.))
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().muted)
                    .text_size(dp(13.))
                    .child(answer.clone()),
            )
            .child(
                copy.primary()
                    .h(dp(42.))
                    .w_full()
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(answer) = &this.answer {
                            cx.write_to_clipboard(ClipboardItem::new_string(answer.to_string()));
                            this.copied = true;
                            cx.notify();
                        }
                    })),
            )
            .into_any_element()
    }
}

impl Render for Secret {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.answer.clone() {
            None => h_flex()
                .h(dp(120.))
                .w_full()
                .justify_center()
                .child(Spinner::new())
                .into_any_element(),
            Some(answer) => self.link(&answer, cx),
        }
    }
}
