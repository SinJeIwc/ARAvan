//! An invite, a link for another computer or the 24 words. The view forgets
//! the secret as soon as it is closed.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClipboardItem, Context, FontWeight, SharedString, Window, div};

use crate::link::Question;
use crate::look::{Look, dp, gives_way};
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

    pub fn is_answered(&self) -> bool {
        self.answer.is_some()
    }

    /// The words are for paper, so there is no button to copy them: other
    /// programs read the clipboard, and Windows keeps its history.
    fn words(answer: &str, cx: &App) -> AnyElement {
        let words: Vec<_> = answer.split_whitespace().enumerate().collect();
        let column = |words: &[(usize, &str)]| {
            v_flex()
                .flex_1()
                .gap(dp(10.))
                .children(words.iter().map(|(i, word)| {
                    let number = div()
                        .w(dp(26.))
                        .text_color(cx.theme().faint())
                        .child((i + 1).to_string());
                    h_flex().child(number).child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(word.to_string()),
                    )
                }))
        };
        h_flex()
            .id("words")
            .test_support()
            .aria_label(answer.to_string())
            .items_start()
            .w_full()
            .p(dp(18.))
            .rounded(cx.theme().radius_lg)
            .bg(cx.theme().muted)
            .children(words.chunks(8).map(column))
            .into_any_element()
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
        match (self.answer.clone(), self.question) {
            (None, _) => h_flex()
                .h(dp(120.))
                .w_full()
                .justify_center()
                .child(Spinner::new())
                .into_any_element(),
            (Some(answer), Question::Phrase) => Self::words(&answer, cx),
            (Some(answer), _) => self.link(&answer, cx),
        }
    }
}
