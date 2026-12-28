//! What the pages of the settings are put together from.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, FontWeight, SharedString, Window, div, transparent_black,
};

use crate::link::Decision;
use crate::look::{dp, gives_way};
use crate::words::household as say;

pub fn title(words: &'static str) -> AnyElement {
    div()
        .pt(dp(26.))
        .pb(dp(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(words)
        .into_any_element()
}

/// A title with a sign beside it.
pub fn title_and(words: &'static str, hint: Popover) -> AnyElement {
    h_flex()
        .gap(dp(4.))
        .items_end()
        .child(title(words))
        // The sign is taller than the words.
        .child(div().pb(dp(9.)).child(hint))
        .into_any_element()
}

pub fn note(words: &'static str, cx: &App) -> AnyElement {
    div()
        .pb(dp(10.))
        .text_size(dp(13.))
        .line_height(dp(19.))
        .text_color(cx.theme().muted_foreground)
        .child(words)
        .into_any_element()
}

/// Something that may be done, and what comes of it.
pub struct Act {
    pub id: &'static str,
    pub icon: IconName,
    pub title: &'static str,
    pub about: &'static str,
}

impl Act {
    pub fn button(
        self,
        cx: &App,
        does: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let theme = cx.theme();
        let (muted, hover) = (theme.muted_foreground, theme.accent);
        let paint = ButtonCustomVariant::new(cx)
            .color(transparent_black())
            .foreground(theme.foreground)
            .hover(hover)
            .active(hover);
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .items_start()
            .child(
                div()
                    .line_height(dp(20.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.title),
            )
            .child(
                div()
                    .text_size(dp(13.))
                    .line_height(dp(17.))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(muted)
                    .child(self.about),
            );
        Button::new(self.id)
            .active(gives_way)
            .custom(paint)
            .accessibility_label(self.title)
            .w_full()
            .h(dp(50.))
            .px(dp(12.))
            .child(
                h_flex()
                    .w_full()
                    .gap(dp(14.))
                    .child(Icon::from(self.icon).size(dp(18.)))
                    .child(words),
            )
            .on_click(does)
            .into_any_element()
    }
}

/// So that the icons of the buttons stand under the titles.
pub fn acts(acts: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    v_flex().mx(dp(-12.)).children(acts).into_any_element()
}

/// What was decided about the group, and a way to undo it.
pub fn decision(
    number: usize,
    decision: &Decision,
    cx: &App,
    undo: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let undo = Button::new(("disown", number))
        .active(gives_way)
        .ghost()
        .icon(IconName::Undo2)
        .tooltip(say::DISOWN)
        .on_click(undo);
    let (what, ago) = (decision.what.clone(), say::ago(decision.ago_ms));
    two_lines(("decision", number), what.into(), ago.into(), cx)
        .child(undo)
        .into_any_element()
}

/// What it is, and when.
pub fn two_lines(
    id: (&'static str, usize),
    what: SharedString,
    when: SharedString,
    cx: &App,
) -> impl ParentElement + Styled + IntoElement + use<> {
    let label = format!("{what}, {when}");
    h_flex()
        .id(id)
        .test_support()
        .min_h(dp(48.))
        .py(dp(4.))
        .gap(dp(8.))
        .aria_label(label)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().line_height(dp(20.)).child(what))
                .child(
                    div()
                        .text_size(dp(13.))
                        .line_height(dp(18.))
                        .text_color(cx.theme().muted_foreground)
                        .child(when),
                ),
        )
}
