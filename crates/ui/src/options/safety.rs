//! What to do on a bad day, and what a person decides about themselves.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FontWeight, SharedString, Window, div, px};
use tokio::sync::mpsc::UnboundedSender;

use super::oath::{Cancelled, Oath, wording};
use super::page::Page;
use super::parts::{self, Act, acts, title, title_and};
use crate::hint::hint;
use crate::link::{Command, Decision, Deed, Group, Standing, Update};
use crate::look::dp;
use crate::words::{household as say, options};

pub struct SafetyPage {
    commands: UnboundedSender<Command>,
    group: Group,
    /// It is before the eyes.
    is_open: bool,
    /// What was decided in our name on other computers.
    own: Vec<Decision>,
    oath: Option<(DialogId, Entity<Oath>)>,
}

impl Page for SafetyPage {
    fn lead(&self) -> SharedString {
        options::SAFETY_LEAD.into()
    }

    fn begin(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.is_open = true;
        self.ask();
    }

    fn end(&mut self, _: &mut Context<Self>) {
        self.is_open = false;
    }

    fn regroup(&mut self, group: &Group, cx: &mut Context<Self>) {
        self.group = group.clone();
        if self.is_open {
            self.ask();
        }
        cx.notify();
    }

    fn hear(&mut self, update: &Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Decisions { by, decisions } if *by == self.group.me => {
                self.own.clone_from(decisions);
            }
            Update::Sworn { trouble } => match (trouble, &self.oath) {
                (Some(trouble), Some((_, oath))) => {
                    oath.update(cx, |oath, cx| oath.stop(trouble.clone(), cx));
                }
                (None, _) => self.end_the_oath(window, cx),
                (_, None) => {}
            },
            _ => return,
        }
        cx.notify();
    }
}

impl SafetyPage {
    pub fn new(group: Group, commands: UnboundedSender<Command>) -> SafetyPage {
        SafetyPage {
            commands,
            group,
            is_open: false,
            own: vec![],
            oath: None,
        }
    }

    fn ask(&self) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(Command::AskDecisions(self.group.me));
    }

    fn own_decisions(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.own.is_empty() {
            return None;
        }
        let rows = self.own.iter().enumerate().map(|(number, decision)| {
            let deed = Deed::Disown(decision.id);
            let undo = cx.listener(move |this, _, window, cx| {
                this.ask_for_words(deed, window, cx);
            });
            parts::decision(number, decision, cx, undo)
        });
        let rows: Vec<_> = rows.collect();
        let more = hint(
            "about-own-decisions",
            say::OWN_DECISIONS_MORE,
            say::OWN_DECISIONS_ABOUT,
            cx,
        );
        let own = v_flex()
            .id("own-decisions")
            .test_support()
            .child(title_and(say::OWN_DECISIONS, more))
            .children(rows);
        Some(own.into_any_element())
    }

    fn deeds(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !matches!(self.group.standing, Standing::Member | Standing::Suspended) {
            return None;
        }
        let me = self.group.person(self.group.me);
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
        let is_admin = me.is_some_and(|me| me.admin);
        let step_down = is_admin.then_some((step_down, Deed::StepDown));
        let deeds = step_down
            .into_iter()
            .chain([(cut_off, Deed::CutOffThisComputer), (leave, Deed::Leave)]);
        let deeds = deeds.map(|(act, deed)| {
            let ask = cx.listener(move |this, _, window, cx| {
                this.ask_for_words(deed, window, cx);
            });
            act.button(cx, ask)
        });
        let deeds: Vec<_> = deeds.collect();
        let deeds = v_flex().child(title(say::ONESELF)).child(acts(deeds));
        Some(deeds.into_any_element())
    }

    fn ask_for_words(&mut self, deed: Deed, window: &mut Window, cx: &mut Context<Self>) {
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
    fn end_the_oath(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((dialog, _)) = self.oath.take() {
            window.close_dialog_by_id(dialog, cx);
        }
    }
}

impl Render for SafetyPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stolen = (say::STOLEN, say::STOLEN_ABOUT);
        let infected = (say::INFECTED, say::INFECTED_ABOUT);
        v_flex()
            .pt(dp(22.))
            .child(advice("stolen", IconName::Laptop, stolen, cx))
            .child(advice("infected", IconName::Bug, infected, cx))
            .children(self.own_decisions(cx))
            .children(self.deeds(cx))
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
