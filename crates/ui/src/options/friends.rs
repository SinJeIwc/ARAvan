//! Who is in the group, what may be done about them and who can still come in.
//! A click on a friend tells more about them.

use aravan_protocol::{EventId, Right, Role, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, EventEmitter, FontWeight, SharedString, Window, div, px,
    radians, transparent_black,
};
use tokio::sync::mpsc::UnboundedSender;

use super::page::Page;
use super::parts::{self, Act, note, two_lines};
use super::roles::ask_about_an_admin;
use crate::board::Ask;
use crate::controls::Choice;
use crate::faces::Faces;
use crate::group::{self, title};
use crate::guise::Layer;
use crate::link::{Command, Decision, Group, Invite, Person, Question, Update};
use crate::look::{self, Ground, dp, gives_way};
use crate::motion::slide;
use crate::room::ground;
use crate::words::{self, household as say, options, roles};

pub enum Event {
    /// The person wants a link for a friend.
    Invite,
}

pub struct FriendsPage {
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
}

impl EventEmitter<Event> for FriendsPage {}

impl Page for FriendsPage {
    fn lead(&self) -> SharedString {
        let people = &self.group.people;
        let online = people.iter().filter(|person| person.online).count();
        options::friends_lead(people.len(), online).into()
    }

    fn begin(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.is_open = true;
        self.ask();
    }

    fn end(&mut self, _: &mut Context<Self>) {
        self.is_open = false;
    }

    fn regroup(&mut self, group: &Group, cx: &mut Context<Self>) {
        if let Some(card) = self.card
            && self.group.person(card).is_some() != group.person(card).is_some()
        {
            self.look_at(None, cx);
        }
        self.group = group.clone();
        if self.is_open {
            self.ask();
        }
        cx.notify();
    }

    fn hear(&mut self, update: &Update, _: &mut Window, cx: &mut Context<Self>) {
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
}

impl FriendsPage {
    pub fn new(
        group: Group,
        commands: UnboundedSender<Command>,
        faces: Entity<Faces>,
    ) -> FriendsPage {
        FriendsPage {
            commands,
            faces,
            group,
            is_open: false,
            card: None,
            decisions: None,
            invites: vec![],
        }
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }

    fn judges(&self) -> bool {
        self.group.may(Right::Judge)
    }

    /// What may have changed since the last time.
    fn ask(&self) {
        if self.group.may(Right::Invite) {
            self.send(Command::AskInvites);
        }
        if let (Some(whose), Some(_)) = (self.card, &self.decisions) {
            self.send(Command::AskDecisions(whose));
        }
    }

    /// More about this friend.
    pub fn look_at(&mut self, whom: Option<UserId>, cx: &mut Context<Self>) {
        if self.card != whom {
            (self.card, self.decisions) = (whom, None);
            cx.notify();
        }
    }

    /// Nothing for those who are gone.
    fn state(&self, who: Option<&Person>) -> String {
        let Some(who) = who else {
            return String::new();
        };
        let presence = match who.online {
            true => words::group::ONLINE,
            false => words::group::OFFLINE,
        };
        let states = [
            (who.id == self.group.me).then_some(say::YOU),
            who.suspended.then_some(words::group::SUSPENDED),
            (who.id != self.group.me).then_some(presence),
        ];
        states.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }

    fn friend(&self, who: UserId, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_open = self.card == Some(who);
        let whole = f32::from(u8::from(is_open));
        let seen = slide(group::id("opening", &who.0), whole, window, cx).clamp(0., 1.);
        let round = cx.theme().radius + px(2.);
        let (paper, clear) = (cx.theme().muted, transparent_black());
        let name = self.group.name_of(who);
        let person = self.group.person(who);
        let state = self.state(person);
        let is_faint = person.is_none_or(|person| !person.online);
        let faces = self.faces.read(cx);
        let badge = faces.badge(who);
        let role = badge.map(|badge| badge.name.as_ref());
        let label = [Some(name.as_ref()), role, Some(&state)];
        let label = label.into_iter().flatten().filter(|part| !part.is_empty());
        let label = label.collect::<Vec<_>>().join(", ");
        // The open card is as dark as the landscape may be under words.
        let under = if is_open { Ground::Air } else { Ground::Sheet };
        let badge = badge.map(|badge| badge.draw(who, under, cx));
        let (wall, floor) = look::tile(faces.guise(who).own());
        let nick = match (is_open, is_faint) {
            (true, _) | (_, true) => div().truncate().child(name),
            _ => faces.nick((who, name), (Layer::Panel, Ground::Sheet), 1., cx),
        };
        let dense = if is_faint && !is_open { 0.55 } else { 1. };
        let face = faces.dressed(who, 36. + 16. * seen, Layer::Panel, dense);
        let quiet = match is_open {
            true => look::air(cx).text,
            false => cx.theme().muted_foreground,
        };
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .items_start()
            .child(
                h_flex()
                    .max_w_full()
                    .gap(dp(8.))
                    .text_size(dp(15. + 3. * seen))
                    .line_height(dp(20. + 4. * seen))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().min_w_0().truncate().child(nick))
                    .children(badge),
            )
            .children((!state.is_empty()).then(|| {
                div()
                    .text_size(dp(13.))
                    .line_height(dp(18.))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(quiet)
                    .child(state)
            }));
        let arrow = Icon::from(IconName::ChevronDown)
            .size(dp(16.))
            .text_color(quiet)
            .rotate(radians(std::f32::consts::PI * seen));
        let (ink, under) = match is_open {
            true => (look::air(cx).text, clear),
            false => (cx.theme().foreground, paper),
        };
        let paint = ButtonCustomVariant::new(cx).color(clear);
        let paint = paint.hover(under).active(under).foreground(ink);
        let head = Button::new(group::id("person", &who.0))
            .active(gives_way)
            .custom(paint)
            .accessibility_label(label)
            .w_full()
            .h(dp(54. + 26. * seen))
            .px(dp(4.))
            .rounded(round)
            .child(
                h_flex()
                    .w_full()
                    .relative()
                    .gap(dp(13. + 3. * seen))
                    .pl(dp(8. + 4. * seen))
                    .pr(dp(8.))
                    .child(div().flex_none().opacity(dense).child(face))
                    .child(words)
                    .child(arrow),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.look_at((!is_open).then_some(who), cx);
            }));
        let more = is_open.then(|| {
            v_flex()
                .id(group::id("card", &who.0))
                .test_support()
                .opacity(seen)
                .p(dp(6.))
                .children(self.about(who, window, cx))
        });
        // The button would mix its own colours into these.
        let head = div()
            .relative()
            .rounded(round)
            .when(is_open, |head| {
                let stands = div().absolute().inset_0().opacity(seen);
                head.bg(wall).child(stands.child(ground(floor, round)))
            })
            .child(head);
        v_flex()
            .rounded(round)
            .when(is_open, |all| all.bg(paper))
            .child(head)
            .children(more)
            .into_any_element()
    }

    fn about(&self, who: UserId, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut all = vec![];
        let person = self.group.person(who);
        let (is_under_us, is_gone) = (
            person.is_some_and(|person| person.is_under_us),
            person.is_none(),
        );
        if let Some(person) = person.filter(|_| is_under_us) {
            all.push(self.role(person, window, cx));
            all.extend(self.acts(person, cx));
        }
        if is_under_us || is_gone {
            let act = Act {
                id: "ask-decisions",
                icon: IconName::ScrollText,
                title: say::DECISIONS,
                about: say::DECISIONS_ABOUT,
            };
            let ask = cx.listener(move |this, _, _, cx| {
                this.decisions = Some(None);
                this.send(Command::AskDecisions(who));
                cx.notify();
            });
            all.push(act.button(cx, ask));
            all.extend(self.decided(who, cx));
        } else {
            let why = self.why_not(who);
            let why = div()
                .id("who-decides")
                .test_support()
                .aria_label(why.clone())
                .px(dp(10.))
                .py(dp(8.))
                .text_size(dp(13.5))
                .line_height(dp(20.))
                .text_color(cx.theme().muted_foreground)
                .child(why);
            all.push(why.into_any_element());
        }
        all
    }

    fn why_not(&self, who: UserId) -> SharedString {
        if who == self.group.me {
            return say::ABOUT_ONESELF.into();
        }
        if self.judges() {
            return say::IS_SENIOR.into();
        }
        let admins = self.group.people.iter().filter(|person| person.is_admin());
        let admins: Vec<_> = admins.map(|person| &*person.name).collect();
        say::who_decides(&admins).into()
    }

    fn role(&self, person: &Person, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (user, name) = (person.id, person.name.clone());
        let own = self.group.roles.iter().map(|(role, _)| Role::Own(*role));
        // The group does not accept a suspended admin.
        let admin = (!person.suspended).then_some(Role::Admin);
        let all: Vec<_> = [Role::Member].into_iter().chain(own).chain(admin).collect();
        // Another admin may have deleted it.
        let is_there = all.contains(&person.role);
        let chosen = if is_there { person.role } else { Role::Member };
        let commands = self.commands.clone();
        let give = move |role, window: &mut Window, cx: &mut App| {
            let commands = commands.clone();
            let give = move || {
                let _ = commands.send(Command::GiveRole { user, role });
            };
            match role {
                Role::Admin => ask_about_an_admin(&name, move |_, _| give(), window, cx),
                _ => give(),
            }
        };
        let named = |role| -> SharedString {
            match role {
                Role::Member => roles::NONE.into(),
                Role::Admin => roles::ADMIN.into(),
                Role::Own(role) => {
                    let card = self.group.card(role);
                    card.map_or_else(Default::default, |card| card.name.clone().into())
                }
            }
        };
        let label = roles::ROLE_OF_FRIEND;
        let choice = Choice::new("friend-role", label, chosen, all, named, give);
        let words = div()
            .text_size(dp(13.))
            .line_height(dp(18.))
            .text_color(cx.theme().muted_foreground)
            .child(roles::ROLE_OF_FRIEND);
        v_flex()
            .px(dp(12.))
            .pt(dp(6.))
            .pb(dp(10.))
            .gap(dp(8.))
            .child(words)
            .child(choice.pills(window, cx))
            .into_any_element()
    }

    fn acts(&self, person: &Person, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (user, name) = (person.id, person.name.clone());
        let suspended = person.suspended;
        let mut all = vec![];
        let act = match suspended {
            true => Act {
                id: "suspend",
                icon: IconName::CirclePlay,
                title: say::RETURN,
                about: say::RETURN_ABOUT,
            },
            false => Act {
                id: "suspend",
                icon: IconName::CirclePause,
                title: say::SUSPEND,
                about: say::SUSPEND_ABOUT,
            },
        };
        let change = cx.listener(move |this, _, _, _| {
            this.send(Command::Suspend {
                user,
                suspended: !suspended,
            });
        });
        all.push(act.button(cx, change));
        let act = Act {
            id: "remove",
            icon: IconName::UserMinus,
            title: say::REMOVE,
            about: say::REMOVE_ABOUT,
        };
        let ask = cx.listener(move |this, _, window, cx| {
            this.ask_to_remove(user, &name, window, cx);
        });
        all.push(act.button(cx, ask));
        all
    }

    fn ask_to_remove(&self, who: UserId, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let ask = Ask {
            icon: IconName::UserMinus,
            title: say::remove(name).into(),
            about: say::REMOVE_DETAILS.into(),
            yes: say::DO_REMOVE,
            no: None,
            bad: true,
        };
        let commands = self.commands.clone();
        let then = move |_: &mut Window, _: &mut App| {
            let _ = commands.send(Command::Remove(who));
        };
        ask.ask(then, window, cx);
    }

    // ---------- what was decided in their name ----------

    fn decided(&self, by: UserId, cx: &mut Context<Self>) -> Option<AnyElement> {
        let decisions = self.decisions.as_ref()?.as_ref()?;
        if decisions.is_empty() {
            let nothing = div()
                .id("no-decisions")
                .test_support()
                .px(dp(12.))
                .pt(dp(6.))
                .child(note(say::NO_DECISIONS, cx));
            return Some(nothing.into_any_element());
        }
        let rows = decisions.iter().enumerate().map(|(number, decision)| {
            let id = decision.id;
            let undo = cx.listener(move |this, _, window, cx| {
                this.ask_to_disown(by, id, window, cx);
            });
            parts::decision(number, decision, cx, undo)
        });
        let rows: Vec<_> = rows.collect();
        Some(v_flex().pl(dp(44.)).children(rows).into_any_element())
    }

    fn ask_to_disown(
        &self,
        by: UserId,
        decision: EventId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ask = Ask {
            icon: IconName::Undo2,
            title: say::DISOWN_ASK.into(),
            about: say::DISOWN_ABOUT.into(),
            yes: say::DO_DISOWN,
            no: None,
            bad: true,
        };
        let commands = self.commands.clone();
        let then = move |_: &mut Window, _: &mut App| {
            let _ = commands.send(Command::Disown { by, decision });
        };
        ask.ask(then, window, cx);
    }

    // ---------- who can still come in ----------

    fn open_invites(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<_> = self
            .invites
            .iter()
            .enumerate()
            .map(|(number, invite)| self.invite(number, invite, cx))
            .collect();
        let nobody = rows.is_empty().then(|| note(say::NO_INVITES, cx));
        let call = Button::new("new-invite")
            .active(gives_way)
            .icon(IconName::UserPlus)
            .label(words::group::INVITE)
            .h(dp(40.))
            .w_full()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Invite)));
        v_flex()
            .children(nobody)
            .children(rows)
            .child(div().pt(dp(6.)).child(call))
            .into_any_element()
    }

    fn invite(
        &self,
        number: usize,
        invite: &Invite,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = invite.id;
        let author = (invite.by != self.group.me).then(|| self.group.name_of(invite.by));
        let author = say::invited_by(author.as_deref());
        let is_ours = invite.by == self.group.me || self.judges();
        let close = is_ours.then(|| {
            Button::new(("cancel-invite", number))
                .active(gives_way)
                .ghost()
                .icon(IconName::X)
                .tooltip(say::CANCEL_INVITE)
                .on_click(cx.listener(move |this, _, _, _| this.send(Command::CancelInvite(id))))
        });
        let left = say::works_for(invite.left_ms);
        two_lines(("invite", number), author.into(), left.into(), cx).children(close)
    }
}

impl Render for FriendsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = self.group.me;
        let mut people: Vec<_> = self.group.people.iter().collect();
        people.sort_by_key(|person| {
            (
                person.id != me,
                !person.is_admin(),
                person.name.to_lowercase(),
            )
        });
        let people: Vec<_> = people.iter().map(|person| person.id).collect();
        let people: Vec<_> = people
            .into_iter()
            .map(|person| self.friend(person, window, cx))
            .collect();
        let rename = title::may_rename(&self.group).then(|| {
            let act = Act {
                id: "rename-group",
                icon: IconName::Pencil,
                title: say::RENAME,
                about: say::RENAME_ABOUT,
            };
            let ask = cx.listener(|this, _, window, cx| {
                title::ask(&this.group.name, &this.commands, window, cx);
            });
            div().pb(dp(10.)).child(parts::acts([act.button(cx, ask)]))
        });
        let all = v_flex()
            .pt(dp(18.))
            .children(rename)
            .child(v_flex().gap(dp(4.)).children(people));
        let all = all.when(self.group.may(Right::Invite), |all| {
            all.child(parts::title(say::INVITES))
                .child(self.open_invites(cx))
        });
        let gone: Vec<_> = self.group.gone.iter().map(|(gone, _)| *gone).collect();
        if gone.is_empty() || !self.judges() {
            return all;
        }
        let gone: Vec<_> = gone
            .into_iter()
            .map(|gone| self.friend(gone, window, cx))
            .collect();
        all.child(parts::title(say::GONE))
            .child(v_flex().gap(dp(4.)).children(gone))
    }
}
