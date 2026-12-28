//! Who is in the group, what may be done about them and who can still come in.
//! A click on a friend tells more about them.

use aravan_protocol::{EventId, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{
    Button, ButtonCustomVariant, ButtonVariant, ButtonVariants as _,
};
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, EventEmitter, FontWeight, SharedString, Window, div, px, radians,
    transparent_black,
};
use tokio::sync::mpsc::UnboundedSender;

use super::page::Page;
use super::parts::{self, Act, note, title, two_lines};
use crate::faces::Faces;
use crate::group;
use crate::guise::Layer;
use crate::link::{Command, Decision, Group, Invite, Person, Question, Update};
use crate::look::{self, Ground, dp, gives_way};
use crate::motion::slide;
use crate::room::ground;
use crate::words::{self, household as say, options};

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

    fn am_admin(&self) -> bool {
        self.group.person(self.group.me).is_some_and(|me| me.admin)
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
            who.admin.then_some(say::ADMIN),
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
        let label = [name.as_ref(), &state].join(", ");
        let is_faint = person.is_none_or(|person| !person.online);
        let faces = self.faces.read(cx);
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
                div()
                    .max_w_full()
                    .text_size(dp(15. + 3. * seen))
                    .line_height(dp(20. + 4. * seen))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(nick),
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
                .children(self.about(who, cx))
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

    fn about(&self, who: UserId, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut all = vec![];
        let person = self.group.person(who);
        let (is_under_us, is_gone) = (
            person.is_some_and(|person| person.is_under_us),
            person.is_none(),
        );
        if let Some(person) = person.filter(|_| is_under_us) {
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
        if self.am_admin() {
            return say::IS_SENIOR.into();
        }
        let admins = self.group.people.iter().filter(|person| person.admin);
        let admins: Vec<_> = admins.map(|person| &*person.name).collect();
        say::who_decides(&admins).into()
    }

    fn acts(&self, person: &Person, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (user, name) = (person.id, person.name.clone());
        let (admin, suspended) = (person.admin, person.suspended);
        let mut all = vec![];
        // The group does not accept a suspended admin.
        if !suspended {
            let act = Act {
                id: "make-admin",
                icon: IconName::Crown,
                title: if admin {
                    say::UNMAKE_ADMIN
                } else {
                    say::MAKE_ADMIN
                },
                about: match admin {
                    true => say::UNMAKE_ADMIN_ABOUT,
                    false => say::MAKE_ADMIN_ABOUT,
                },
            };
            let change = cx.listener(move |this, _, _, _| {
                this.send(Command::SetAdmin {
                    user,
                    admin: !admin,
                });
            });
            all.push(act.button(cx, change));
        }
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
        let (commands, title) = (self.commands.clone(), say::remove(name));
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let commands = commands.clone();
            dialog
                .confirm()
                .title(title.clone())
                .description(say::REMOVE_DETAILS)
                .ok_text(say::DO_REMOVE)
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(words::group::CANCEL)
                .on_ok(move |_, _, _| {
                    let _ = commands.send(Command::Remove(who));
                    true
                })
        });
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
        let commands = self.commands.clone();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let commands = commands.clone();
            dialog
                .confirm()
                .title(say::DISOWN_ASK)
                .description(say::DISOWN_ABOUT)
                .ok_text(say::DO_DISOWN)
                .ok_variant(ButtonVariant::Danger)
                .cancel_text(words::group::CANCEL)
                .on_ok(move |_, _, _| {
                    let _ = commands.send(Command::Disown { by, decision });
                    true
                })
        });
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
        let close = Button::new(("cancel-invite", number))
            .active(gives_way)
            .ghost()
            .icon(IconName::X)
            .tooltip(say::CANCEL_INVITE)
            .on_click(cx.listener(move |this, _, _, _| this.send(Command::CancelInvite(id))));
        let left = say::works_for(invite.left_ms);
        two_lines(("invite", number), author.into(), left.into(), cx).child(close)
    }
}

impl Render for FriendsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = self.group.me;
        let mut people: Vec<_> = self.group.people.iter().collect();
        people.sort_by_key(|person| (person.id != me, !person.admin, person.name.to_lowercase()));
        let people: Vec<_> = people.iter().map(|person| person.id).collect();
        let people: Vec<_> = people
            .into_iter()
            .map(|person| self.friend(person, window, cx))
            .collect();
        let all = v_flex()
            .pt(dp(18.))
            .child(v_flex().gap(dp(4.)).children(people));
        if !self.am_admin() {
            return all;
        }
        let all = all.child(title(say::INVITES)).child(self.open_invites(cx));
        let gone: Vec<_> = self.group.gone.iter().map(|(gone, _)| *gone).collect();
        if gone.is_empty() {
            return all;
        }
        let gone: Vec<_> = gone
            .into_iter()
            .map(|gone| self.friend(gone, window, cx))
            .collect();
        all.child(title(say::GONE))
            .child(v_flex().gap(dp(4.)).children(gone))
    }
}
