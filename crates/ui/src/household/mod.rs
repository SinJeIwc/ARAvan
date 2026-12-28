//! The panel where the group is looked after: who is in it, what they may do,
//! and who can still come in.

mod links;
mod oath;
mod people;
mod safety;

use aravan_protocol::UserId;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Point, ScrollHandle, Subscription, Task, Window, div,
};
use tokio::sync::mpsc::UnboundedSender;

use self::links::Checked;
use self::oath::Oath;
use crate::faces::Faces;
use crate::guise::Layer;
use crate::link::{Command, Decision, Group, Invite, Path, Question, Space, Update};
use crate::look::{dp, gives_way};
use crate::tune::controls::Choice;
use crate::words::household as say;

pub enum Event {
    /// The person has seen enough of it.
    Close,
    /// They want a link for a friend.
    Invite,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    People,
    Safety,
    Links,
}

pub struct Household {
    commands: UnboundedSender<Command>,
    faces: Entity<Faces>,
    group: Group,
    /// It is before the eyes.
    is_open: bool,
    tab: Tab,
    /// Of whom more is told than of the others.
    card: Option<UserId>,
    /// What they have decided, if that was asked. `None` until the program has
    /// told.
    decisions: Option<Option<Vec<Decision>>>,
    /// What was decided in our name on other computers.
    own: Vec<Decision>,
    invites: Vec<Invite>,
    oath: Option<(DialogId, Entity<Oath>)>,
    /// How everyone who is online is connected. `None` until the program has
    /// told.
    paths: Option<Vec<Path>>,
    asking: Option<Task<()>>,
    checked: Checked,
    /// `None` until the program has told.
    space: Option<Space>,
    scroll: ScrollHandle,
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
            tab: Tab::People,
            card: None,
            decisions: None,
            own: vec![],
            invites: vec![],
            oath: None,
            paths: None,
            asking: None,
            checked: Checked::Never,
            space: None,
            scroll: ScrollHandle::new(),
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
    pub fn begin(&mut self, cx: &mut Context<Self>) {
        self.is_open = true;
        self.ask();
        self.follow_the_ways(cx);
    }

    pub fn end(&mut self, cx: &mut Context<Self>) {
        self.is_open = false;
        self.follow_the_ways(cx);
    }

    /// What may have changed since the last time.
    fn ask(&self) {
        match self.tab {
            Tab::People => {
                if self.am_admin() {
                    self.send(Command::AskInvites);
                }
                if let (Some(whose), Some(_)) = (self.card, &self.decisions) {
                    self.send(Command::AskDecisions(whose));
                }
            }
            Tab::Safety => self.send(Command::AskDecisions(self.group.me)),
            Tab::Links => {}
        }
    }

    fn show(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            self.scroll.set_offset(Point::default());
            self.ask();
            self.follow_the_ways(cx);
            cx.notify();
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

    pub fn hear(&mut self, update: &Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Invites(invites) => self.invites.clone_from(invites),
            Update::Decisions { by, decisions } if *by == self.group.me => {
                self.own.clone_from(decisions);
            }
            Update::Decisions { by, decisions }
                if self.card == Some(*by) && self.decisions.is_some() =>
            {
                self.decisions = Some(Some(decisions.clone()));
            }
            Update::Sworn { trouble } => match (trouble, &self.oath) {
                (Some(trouble), Some((_, oath))) => {
                    oath.update(cx, |oath, cx| oath.stop(trouble.clone(), cx));
                }
                (None, _) => self.end_the_oath(window, cx),
                (_, None) => {}
            },
            Update::Paths(paths) => self.paths = Some(paths.clone()),
            Update::Network(check) => self.checked = Checked::Done(check.clone()),
            Update::Space(space) => self.space = Some(*space),
            // There is one more now.
            Update::Secret(Question::Invite, _) if self.is_open => self.ask(),
            _ => return,
        }
        cx.notify();
    }

    /// More about this friend.
    pub fn look_at(&mut self, whom: Option<UserId>, cx: &mut Context<Self>) {
        if whom.is_some() {
            self.show(Tab::People, cx);
        }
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
        let this = cx.weak_entity();
        let tabs = Choice::new(
            "tab",
            say::TITLE,
            self.tab,
            [Tab::People, Tab::Safety, Tab::Links],
            |tab| match tab {
                Tab::People => say::PEOPLE,
                Tab::Safety => say::SAFETY,
                Tab::Links => say::LINKS,
            },
            move |tab, _, cx| {
                let _ = this.update(cx, |household, cx| household.show(tab, cx));
            },
        );
        let tabs = tabs.segments(window, cx);
        let (tab, content) = match self.tab {
            Tab::People => ("people", self.people(window, cx)),
            Tab::Safety => ("safety", self.safety(cx)),
            Tab::Links => ("links", self.links(window, cx)),
        };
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
            .child(div().flex_none().px(dp(20.)).pb(dp(4.)).child(tabs))
            .child(
                v_flex()
                    .id(tab)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(dp(20.))
                    .pt(dp(14.))
                    .pb(dp(24.))
                    .children(content),
            )
    }
}

/// A stable name for an element about a person.
fn id(kind: &'static str, user: UserId) -> ElementId {
    crate::group::id(kind, &user.0)
}
