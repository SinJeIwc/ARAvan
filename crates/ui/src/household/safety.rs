//! What to do on a bad day, and what a person decides about themselves.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, Window, div, px};

use super::Household;
use super::oath::{Cancelled, Oath, wording};
use super::people::Act;
use crate::link::{Deed, Standing};
use crate::look::dp;
use crate::tune::{note, title};
use crate::words::household as say;

impl Household {
    pub(super) fn safety(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut all = vec![
            advice(
                "stolen",
                IconName::Laptop,
                (say::STOLEN, say::STOLEN_ABOUT),
                cx,
            ),
            advice(
                "infected",
                IconName::Bug,
                (say::INFECTED, say::INFECTED_ABOUT),
                cx,
            ),
        ];
        if !self.own.is_empty() {
            let me = self.group.me;
            let rows = self.own.iter().enumerate();
            let rows: Vec<_> = rows
                .map(|(number, decision)| self.decision(number, me, decision, cx))
                .collect();
            let own = v_flex()
                .id("own-decisions")
                .test_support()
                .child(title(say::OWN_DECISIONS))
                .child(note(say::OWN_DECISIONS_ABOUT, cx))
                .children(rows);
            all.push(own.into_any_element());
        }
        if !matches!(self.group.standing, Standing::Member | Standing::Suspended) {
            return all;
        }
        all.push(title(say::ONESELF));
        let step_down = Act {
            id: "step-down",
            icon: IconName::Crown,
            title: say::STEP_DOWN,
            about: say::STEP_DOWN_ABOUT,
        };
        let cut_off = Act {
            id: "cut-off",
            icon: IconName::Unplug,
            title: say::CUT_OFF,
            about: say::CUT_OFF_ABOUT,
        };
        let leave = Act {
            id: "leave",
            icon: IconName::LogOut,
            title: say::LEAVE,
            about: say::LEAVE_ABOUT,
        };
        let step_down = self.am_admin().then_some((step_down, Deed::StepDown));
        let deeds = step_down
            .into_iter()
            .chain([(cut_off, Deed::CutOffThisComputer), (leave, Deed::Leave)]);
        let deeds: Vec<_> = deeds
            .map(|(act, deed)| {
                self.act(act, cx, move |this, window, cx| {
                    this.ask_for_words(deed, window, cx);
                })
            })
            .collect();
        all.push(v_flex().mx(dp(-12.)).children(deeds).into_any_element());
        all
    }

    pub(super) fn ask_for_words(
        &mut self,
        deed: Deed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let commands = self.commands.clone();
        let oath = cx.new(|cx| Oath::new(deed, commands, window, cx));
        cx.subscribe_in(&oath, window, |this, _, _: &Cancelled, window, cx| {
            this.end_the_oath(window, cx);
        })
        .detach();
        let (this, asked) = (cx.weak_entity(), oath.clone());
        let dialog = window.open_dialog(cx, move |dialog, _, _| {
            let this = this.clone();
            dialog
                .title(wording(deed)[0])
                .w(px(480.))
                .p(dp(24.))
                .on_close(move |_, _, cx| {
                    let _ = this.update(cx, |this, _| this.oath = None);
                })
                .child(asked.clone())
        });
        self.oath = Some((dialog, oath));
    }

    /// The words are forgotten. Another dialog may be open by now.
    pub(super) fn end_the_oath(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((dialog, _)) = self.oath.take() {
            window.close_dialog_by_id(dialog, cx);
        }
    }
}

fn advice(
    id: &'static str,
    icon: IconName,
    (when, what): (&'static str, &'static str),
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let words = v_flex()
        .flex_1()
        .min_w_0()
        .gap(dp(4.))
        .child(
            div()
                .line_height(dp(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(when),
        )
        .child(
            div()
                .text_size(dp(14.))
                .line_height(dp(21.))
                .text_color(theme.muted_foreground)
                .child(what),
        );
    h_flex()
        .id(id)
        .test_support()
        .aria_label(format!("{when}. {what}"))
        .items_start()
        .gap(dp(14.))
        .mb(dp(10.))
        .p(dp(16.))
        .rounded(theme.radius + px(2.))
        .bg(theme.muted)
        .child(Icon::from(icon).size(dp(20.)))
        .child(words)
        .into_any_element()
}
