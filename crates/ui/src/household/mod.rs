//! The panel where the group is looked after: who is in it, what they may do,
//! and who can still come in.

mod people;

use aravan_protocol::UserId;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Subscription, Window, div,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::faces::Faces;
use crate::guise::Layer;
use crate::link::{Command, Decision, Group, Invite, Question, Update};
use crate::look::{dp, gives_way};
use crate::words::household as say;

pub enum Event {
    /// The person has seen enough of it.
    Close,
    /// They want a link for a friend.
    Invite,
}

pub struct Household {
    commands: UnboundedSender<Command>,
    faces: Entity<Faces>,
    group: Group,
    /// It is before the eyes.
    is_open: bool,
    /// Of whom more is told than of the others.
    card: Option<UserId>,
    /// What they have decided, if that was asked. `None` until the program has
    /// told.
    decisions: Option<Option<Vec<Decision>>>,
    invites: Vec<Invite>,
    focus: FocusHandle,
    _watching: Subscription,
}

impl EventEmitter<Event> for Household {}

impl Focusable for Household {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Household {
    pub fn new(
        group: Group,
        commands: UnboundedSender<Command>,
        faces: Entity<Faces>,
        cx: &mut Context<Self>,
    ) -> Household {
        let watching = cx.observe(&faces, |_, _, cx| cx.notify());
        Household {
            commands,
            faces,
            group,
            is_open: false,
            card: None,
            decisions: None,
            invites: vec![],
            focus: cx.focus_handle(),
            _watching: watching,
        }
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }

    fn am_admin(&self) -> bool {
        self.group.person(self.group.me).is_some_and(|me| me.admin)
    }

    /// The panel is before the eyes.
    pub fn begin(&mut self) {
        self.is_open = true;
        self.ask();
    }

    pub fn end(&mut self) {
        self.is_open = false;
    }

    /// What may have changed since the last time.
    fn ask(&self) {
        if self.am_admin() {
            self.send(Command::AskInvites);
        }
        if let (Some(whose), Some(_)) = (self.card, &self.decisions) {
            self.send(Command::AskDecisions(whose));
        }
    }

    pub fn show_group(&mut self, group: Group, cx: &mut Context<Self>) {
        if let Some(card) = self.card
            && self.group.person(card).is_some() != group.person(card).is_some()
        {
            self.look_at(None, cx);
        }
        self.group = group;
        if self.is_open {
            self.ask();
        }
        cx.notify();
    }

    pub fn hear(&mut self, update: &Update, cx: &mut Context<Self>) {
        match update {
            Update::Invites(invites) => self.invites.clone_from(invites),
            Update::Decisions { by, decisions }
                if self.card == Some(*by) && self.decisions.is_some() =>
            {
                self.decisions = Some(Some(decisions.clone()));
            }
            // There is one more now.
            Update::Secret(Question::Invite, _) if self.is_open => self.ask(),
            _ => return,
        }
        cx.notify();
    }

    /// More about this friend.
    pub fn look_at(&mut self, whom: Option<UserId>, cx: &mut Context<Self>) {
        if self.card != whom {
            (self.card, self.decisions) = (whom, None);
            cx.notify();
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .flex_none()
            .justify_between()
            .pt(dp(16.))
            .pb(dp(6.))
            .pl(dp(20.))
            .pr(dp(14.))
            .child(
                div()
                    .text_size(dp(24.))
                    .font_weight(FontWeight::BOLD)
                    .child(say::TITLE),
            )
            .child(
                Button::new("close-household")
                    .active(gives_way)
                    .ghost()
                    .icon(IconName::X)
                    .tooltip(say::CLOSE)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
            )
    }
}

impl Render for Household {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.faces.read(cx).finery().begin(Layer::Panel, true);
        let content = self.people(window, cx);
        let theme = cx.theme();
        v_flex()
            .id("household-panel")
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .rounded_t(theme.radius_lg)
            .overflow_hidden()
            .bg(theme.background)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(Event::Close);
                }
            }))
            .child(self.header(cx))
            .child(
                v_flex()
                    .id("people")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(dp(20.))
                    .pt(dp(8.))
                    .pb(dp(24.))
                    .children(content),
            )
    }
}

/// A stable name for an element about a person.
fn id(kind: &'static str, user: UserId) -> ElementId {
    crate::group::id(kind, &user.0)
}
