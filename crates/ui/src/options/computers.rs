//! At which computers the person sits, how to add one more and what to do on
//! a bad day. What people decide about themselves is here too: all of it needs
//! the same 24 words.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Entity, FontWeight, SharedString, Window, div, px,
};
use jiff::ZonedDateTime;
use tokio::sync::mpsc::UnboundedSender;

use super::oath::Oath;
use super::page::Page;
use super::parts::{self, Act, acts, title, title_and};
use crate::board::show;
use crate::group::{id, local};
use crate::hint::hint;
use crate::link::{Command, Computer, Decision, Deed, Group, Person, Question, Standing, Update};
use crate::look::{dp, gives_way};
use crate::words::{computers, group as common, household as say, options};

/// The link that leads another computer to the group.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Unasked,
    Asked,
    Copied,
}

pub struct ComputersPage {
    commands: UnboundedSender<Command>,
    group: Group,
    /// It is before the eyes.
    is_open: bool,
    /// What was decided in our name on other computers.
    own: Vec<Decision>,
    oath: Option<(DialogId, Entity<Oath>)>,
    way: Way,
}

impl Page for ComputersPage {
    fn lead(&self) -> SharedString {
        options::COMPUTERS_LEAD.into()
    }

    fn begin(&mut self, _: &mut Window, _: &mut Context<Self>) {
        (self.is_open, self.way) = (true, Way::Unasked);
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
            Update::Secret(Question::DeviceLink, link) if self.way == Way::Asked => {
                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                self.way = Way::Copied;
            }
            // Perhaps it was about the link, and one can press once more.
            Update::Failed { draft: None, .. } if self.way == Way::Asked => {
                self.way = Way::Unasked;
            }
            _ => return,
        }
        cx.notify();
    }
}

impl ComputersPage {
    pub fn new(group: Group, commands: UnboundedSender<Command>) -> ComputersPage {
        ComputersPage {
            commands,
            group,
            is_open: false,
            own: vec![],
            oath: None,
            way: Way::Unasked,
        }
    }

    /// Otherwise whatever is asked for would only be refused.
    fn is_in(&self) -> bool {
        matches!(self.group.standing, Standing::Member | Standing::Suspended)
    }

    fn computer(&self, computer: &Computer, cx: &mut Context<Self>) -> AnyElement {
        let name = computer.name.clone().map(SharedString::from);
        let name = name.unwrap_or(computers::NAMELESS.into());
        let added = local(computer.added_ms).date();
        let added = computers::added(added, ZonedDateTime::now().date());
        let (name, state) = match computer.is_this {
            true => (computers::THIS.into(), name),
            false => (name, computers::online(computer.is_online).into()),
        };
        let state = format!("{state}, {added}");
        // Nothing but the system is known, and most Macs are carried around.
        let icon = match computer.name.as_deref() {
            Some("Mac") => IconName::Laptop,
            _ => IconName::Monitor,
        };
        let deed = Deed::CutOff(computer.device);
        let cut_off = (self.is_in() && !computer.is_this).then(|| {
            Button::new(id("cut-off-computer", &computer.device.0))
                .active(gives_way)
                .outline()
                .label(say::DO_CUT_OFF)
                .h(dp(38.))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.ask_for_words(deed, window, cx);
                }))
        });
        let theme = cx.theme();
        let (radius, faint) = (theme.radius, theme.muted_foreground);
        let sign = h_flex()
            .flex_none()
            .size(dp(44.))
            .justify_center()
            .rounded(radius)
            .bg(theme.accent)
            .child(Icon::from(icon).size(dp(21.)));
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .line_height(dp(21.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name.clone()),
            )
            .child(
                div()
                    .text_size(dp(13.))
                    .line_height(dp(18.))
                    .text_color(faint)
                    .child(state.clone()),
            );
        h_flex()
            .id(id("computer", &computer.device.0))
            .test_support()
            .aria_label(format!("{name}, {state}"))
            .gap(dp(14.))
            .p(dp(14.))
            .rounded(radius + px(2.))
            .bg(theme.muted)
            .child(sign)
            .child(words)
            .children(cut_off)
            .into_any_element()
    }

    fn one_more(&self, cx: &mut Context<Self>) -> AnyElement {
        let more = hint(
            "about-words",
            computers::WHY_WORDS,
            computers::WHY_WORDS_ABOUT,
            cx,
        );
        let (label, icon) = match self.way {
            Way::Copied => (common::COPIED, IconName::Check),
            _ => (computers::COPY_LINK, IconName::Copy),
        };
        let copy = Button::new("copy-device-link")
            .active(gives_way)
            .outline()
            .icon(icon)
            .label(label)
            .accessibility_label(label)
            .loading(self.way == Way::Asked)
            .h(dp(42.))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.way != Way::Asked {
                    this.way = Way::Asked;
                    let _ = this.commands.send(Command::Ask(Question::DeviceLink));
                    cx.notify();
                }
            }));
        v_flex()
            .items_start()
            .child(title_and(computers::ONE_MORE, more))
            .child(
                div()
                    .pb(dp(14.))
                    .line_height(dp(22.))
                    .text_color(cx.theme().muted_foreground)
                    .child(computers::ONE_MORE_ABOUT),
            )
            .child(copy)
            .into_any_element()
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

    fn deeds(&self, cx: &mut Context<Self>) -> AnyElement {
        let me = self.group.person(self.group.me);
        let mut computers = self.group.computers.iter();
        let this = computers.find(|computer| computer.is_this);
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
        let is_admin = me.is_some_and(Person::is_admin);
        let step_down = is_admin.then_some((step_down, Deed::StepDown));
        let cut_off = this.map(|this| (cut_off, Deed::CutOff(this.device)));
        let deeds = step_down.into_iter().chain(cut_off);
        let deeds = deeds.chain([(leave, Deed::Leave)]).map(|(act, deed)| {
            let ask = cx.listener(move |this, _, window, cx| {
                this.ask_for_words(deed, window, cx);
            });
            act.button(cx, ask)
        });
        let deeds: Vec<_> = deeds.collect();
        let deeds = v_flex().child(title(say::ONESELF)).child(acts(deeds));
        deeds.into_any_element()
    }

    fn ask_for_words(&mut self, deed: Deed, window: &mut Window, cx: &mut Context<Self>) {
        let commands = self.commands.clone();
        let mut computers = self.group.computers.iter();
        let other = computers.find(|other| deed == Deed::CutOff(other.device) && !other.is_this);
        let other = other.map(|other| computers::called(other.name.as_deref()));
        let oath = cx.new(|cx| Oath::new(deed, other, commands, window, cx));
        let this = cx.weak_entity();
        let gone = move |cx: &mut App| {
            let _ = this.update(cx, |this, _| this.oath = None);
        };
        let dialog = show(oath.clone(), gone, window, cx);
        self.oath = Some((dialog, oath));
    }

    /// The words are forgotten. Another dialog may be open by now.
    fn end_the_oath(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((dialog, _)) = self.oath.take() {
            window.close_dialog_by_id(dialog, cx);
        }
    }
}

impl Render for ComputersPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let computers = self.group.computers.clone();
        let computers = computers.iter().map(|one| self.computer(one, cx));
        let computers: Vec<_> = computers.collect();
        let stolen = (say::STOLEN, say::STOLEN_ABOUT);
        let infected = (say::INFECTED, say::INFECTED_ABOUT);
        v_flex()
            .pt(dp(22.))
            .child(v_flex().gap(dp(9.)).children(computers))
            .children(self.is_in().then(|| self.one_more(cx)))
            .child(title(computers::BAD_DAY))
            .child(advice("stolen", IconName::ShieldAlert, stolen, cx))
            .child(advice("infected", IconName::Bug, infected, cx))
            .children(self.own_decisions(cx))
            .children(self.is_in().then(|| self.deeds(cx)))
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
