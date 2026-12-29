//! What the album says about itself while somebody looks at it.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, SharedString, div};

use super::{Stories, View};
use crate::link::{Album, Command};
use crate::look::{self, dp, solid};
use crate::words::stories as say;

impl Stories {
    /// How far the photos of this person have come.
    pub(super) fn on_the_way(&self, cx: &Context<Self>) -> Option<AnyElement> {
        const WIDE: f32 = 190.;
        let adding = self.adding.as_ref()?;
        let air = look::air(cx);
        let done = adding.done + adding.failed;
        let words = SharedString::from(say::on_the_way(done, adding.all));
        let part = done as f32 / adding.all.max(1) as f32;
        let line = div()
            .w(dp(WIDE))
            .h(dp(5.))
            .rounded_full()
            .bg(air.hover)
            .child(
                div()
                    .h_full()
                    .w(dp(WIDE * part))
                    .rounded_full()
                    .bg(air.accent),
            );
        // Above the line of months.
        let below = if self.view() == View::Road { 86. } else { 18. };
        let sign = v_flex()
            .id("on-the-way")
            .test_support()
            .aria_label(words.clone())
            .absolute()
            .right(dp(18.))
            .bottom(dp(below))
            .gap(dp(9.))
            .px(dp(16.))
            .py(dp(12.))
            .rounded(cx.theme().radius_lg)
            .bg(look::plate())
            .shadow_lg()
            .text_color(air.text)
            .child(words)
            .child(line);
        Some(sign.into_any_element())
    }

    /// Lines between the header and the photos.
    pub(super) fn notes(&self, album: &Album, cx: &Context<Self>) -> Vec<AnyElement> {
        let air = look::air(cx);
        let strays = (album.strays > 0).then(|| {
            let gather = solid("gather", (air.accent, air.on_accent), cx)
                .h(dp(34.))
                .px(dp(14.))
                .label(say::GATHER)
                .on_click(cx.listener(|this, _, _, _| {
                    let _ = this.commands.send(Command::GatherStrays);
                }));
            let words = say::strays(album.strays);
            note("strays", IconName::Images, words, Some(gather), cx)
        });
        let words = say::TIGHT.to_string();
        let tight = album.is_tight;
        let tight = tight.then(|| note("tight", IconName::TriangleAlert, words, None, cx));
        strays.into_iter().chain(tight).collect()
    }
}

fn note(
    id: &'static str,
    icon: IconName,
    words: String,
    act: Option<Button>,
    cx: &App,
) -> AnyElement {
    let words = SharedString::from(words);
    let air = look::air(cx);
    h_flex()
        .id(id)
        .test_support()
        .aria_label(words.clone())
        .flex_none()
        .mx(dp(16.))
        .mb(dp(10.))
        .gap(dp(12.))
        .pl(dp(16.))
        .pr(dp(10.))
        .py(dp(9.))
        .min_h(dp(52.))
        .rounded(cx.theme().radius_lg)
        .bg(look::plate())
        .text_color(air.text)
        .line_height(dp(21.))
        .child(Icon::from(icon).flex_none().size(dp(19.)))
        .child(div().flex_1().min_w_0().child(words))
        .children(act)
        .into_any_element()
}
