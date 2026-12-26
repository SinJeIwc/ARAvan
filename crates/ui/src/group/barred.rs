//! Who may not write sees why, and what they can do about it.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, div};

use super::GroupScreen;
use crate::link::{Command, Standing};
use crate::look::{Look as _, dp, gives_way};
use crate::words::household as say;

impl GroupScreen {
    pub fn may_write(&self) -> bool {
        self.group.standing == Standing::Member
    }

    /// The field, or what is there instead of it.
    pub fn below(&self, cx: &mut Context<Self>) -> AnyElement {
        let (icon, why, way_out) = match self.group.standing {
            Standing::Member if self.current().is_none() => return div().into_any_element(),
            Standing::Member => return self.composer(cx).into_any_element(),
            Standing::Suspended => (IconName::CirclePause, say::SUSPENDED, None),
            Standing::CutOff => (IconName::Unplug, say::IS_CUT_OFF, Some(say::COME_BACK)),
            Standing::Out => (IconName::UserMinus, say::IS_OUT, Some(say::START_OVER)),
            Standing::Unwelcome => (IconName::UserMinus, say::UNWELCOME, Some(say::START_OVER)),
        };
        let way_out = way_out.map(|label| {
            Button::new("start-over")
                .active(gives_way)
                .primary()
                .flex_none()
                .h(dp(38.))
                .px(dp(16.))
                .label(label)
                .on_click(cx.listener(|this, _, _, _| this.send(Command::StartOver)))
        });
        h_flex()
            .id("standing")
            .test_support()
            .aria_label(why)
            .flex_none()
            .mx(dp(16.))
            .mb(dp(16.))
            .py(dp(12.))
            .pl(dp(18.))
            .pr(dp(12.))
            .gap(dp(14.))
            .rounded(cx.theme().radius)
            .bg(cx.theme().faint().opacity(0.07))
            .child(Icon::from(icon).size(dp(20.)).flex_none())
            .child(div().flex_1().min_w_0().line_height(dp(21.)).child(why))
            .children(way_out)
            .into_any_element()
    }
}
