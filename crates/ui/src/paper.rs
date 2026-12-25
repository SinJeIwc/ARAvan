//! The 24 words, before the eyes of the person until they are on paper.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, EventEmitter, FontWeight, SharedString, Window, div};

use crate::look::{Look, dp};
use crate::welcome::{card, submit, title};
use crate::words::paper as say;

pub struct Paper {
    words: SharedString,
    /// The person says that they are written down. There is no way back, so we
    /// ask once more.
    sure: bool,
}

pub enum Done {
    Written,
    /// There is no paper at hand.
    Later,
}

impl EventEmitter<Done> for Paper {}

impl Paper {
    pub fn new(words: String) -> Paper {
        Paper {
            words: words.into(),
            sure: false,
        }
    }

    fn ask(&mut self, sure: bool, cx: &mut Context<Self>) {
        self.sure = sure;
        cx.notify();
    }

    /// There is no button to copy them: other programs read the clipboard, and
    /// Windows keeps its history.
    fn words(&self, cx: &App) -> AnyElement {
        let words: Vec<_> = self.words.split_whitespace().enumerate().collect();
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
            .aria_label(self.words.clone())
            .items_start()
            .w_full()
            .p(dp(18.))
            .rounded(cx.theme().radius_lg)
            .bg(cx.theme().muted)
            .children(words.chunks(8).map(column))
            .into_any_element()
    }
}

impl Render for Paper {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let buttons = v_flex().w_full().gap(dp(10.));
        if self.sure {
            let erase = submit("erase", say::ERASE).primary();
            let again = submit("again", say::AGAIN).ghost();
            return card(cx).child(title(say::SURE, say::SURE_ABOUT, cx)).child(
                buttons
                    .child(erase.on_click(cx.listener(|_, _, _, cx| cx.emit(Done::Written))))
                    .child(again.on_click(cx.listener(|this, _, _, cx| this.ask(false, cx)))),
            );
        }
        let written = submit("written", say::WRITTEN).primary();
        let later = submit("later", say::LATER).ghost();
        card(cx)
            .child(title(say::TITLE, say::ABOUT, cx))
            .child(self.words(cx))
            .child(
                buttons
                    .child(written.on_click(cx.listener(|this, _, _, cx| this.ask(true, cx))))
                    .child(later.on_click(cx.listener(|_, _, _, cx| cx.emit(Done::Later)))),
            )
    }
}
