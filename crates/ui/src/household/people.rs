//! Friends one under another. A click tells more about one of them and shows
//! what may be done.

use aravan_protocol::{EventId, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{
    Button, ButtonCustomVariant, ButtonVariant, ButtonVariants as _,
};
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, SharedString, Window, div, px, radians, transparent_black,
};

use super::{Event, Household, id};
use crate::guise::Layer;
use crate::link::{Command, Decision, Deed, Invite, Person};
use crate::look::{self, Ground, dp, gives_way};
use crate::motion::slide;
use crate::room::ground;
use crate::tune::{note, title};
use crate::words::{group, household as say};

/// Something that may be done about a person.
pub(super) struct Act {
    pub id: &'static str,
    pub icon: IconName,
    pub title: &'static str,
    pub about: &'static str,
}

impl Household {
    pub(super) fn people(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let me = self.group.me;
        let mut people: Vec<_> = self.group.people.iter().collect();
        people.sort_by_key(|person| (person.id != me, !person.admin, person.name.to_lowercase()));
        let people: Vec<_> = people.iter().map(|person| person.id).collect();
        let people: Vec<_> = people
            .into_iter()
            .map(|person| self.friend(person, window, cx))
            .collect();
        let mut all = vec![v_flex().gap(dp(4.)).children(people).into_any_element()];
        if self.am_admin() {
            all.push(title(say::INVITES));
            all.push(self.open_invites(cx));
            let gone: Vec<_> = self.group.gone.iter().map(|(gone, _)| *gone).collect();
            if !gone.is_empty() {
                let gone: Vec<_> = gone
                    .into_iter()
                    .map(|gone| self.friend(gone, window, cx))
                    .collect();
                all.push(title(say::GONE));
                all.push(v_flex().gap(dp(4.)).children(gone).into_any_element());
            }
        }
        all
    }

    /// Nothing for those who are gone.
    fn state(&self, who: Option<&Person>) -> String {
        let Some(who) = who else {
            return String::new();
        };
        let presence = match who.online {
            true => group::ONLINE,
            false => group::OFFLINE,
        };
        let states = [
            (who.id == self.group.me).then_some(say::YOU),
            who.admin.then_some(say::ADMIN),
            who.suspended.then_some(group::SUSPENDED),
            (who.id != self.group.me).then_some(presence),
        ];
        states.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }

    fn friend(&self, who: UserId, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_open = self.card == Some(who);
        let whole = f32::from(u8::from(is_open));
        let seen = slide(id("opening", who), whole, window, cx).clamp(0., 1.);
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
        let head = Button::new(id("person", who))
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
                .id(id("card", who))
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
            all.push(self.act(
                Act {
                    id: "ask-decisions",
                    icon: IconName::ScrollText,
                    title: say::DECISIONS,
                    about: say::DECISIONS_ABOUT,
                },
                cx,
                move |this, _, cx| {
                    this.decisions = Some(None);
                    this.send(Command::AskDecisions(who));
                    cx.notify();
                },
            ));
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
            all.push(self.act(act, cx, move |this, _, _| {
                this.send(Command::SetAdmin {
                    user,
                    admin: !admin,
                });
            }));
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
        all.push(self.act(act, cx, move |this, _, _| {
            this.send(Command::Suspend {
                user,
                suspended: !suspended,
            });
        }));
        let act = Act {
            id: "remove",
            icon: IconName::UserMinus,
            title: say::REMOVE,
            about: say::REMOVE_ABOUT,
        };
        all.push(self.act(act, cx, move |this, window, cx| {
            this.ask_to_remove(user, &name, window, cx);
        }));
        all
    }

    pub(super) fn act(
        &self,
        act: Act,
        cx: &mut Context<Self>,
        does: impl Fn(&mut Household, &mut Window, &mut Context<Household>) + 'static,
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
                    .child(act.title),
            )
            .child(
                div()
                    .text_size(dp(13.))
                    .line_height(dp(17.))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(muted)
                    .child(act.about),
            );
        Button::new(act.id)
            .active(gives_way)
            .custom(paint)
            .accessibility_label(act.title)
            .w_full()
            .h(dp(50.))
            .px(dp(12.))
            .child(
                h_flex()
                    .w_full()
                    .gap(dp(14.))
                    .child(Icon::from(act.icon).size(dp(18.)))
                    .child(words),
            )
            .on_click(cx.listener(move |this, _, window, cx| does(this, window, cx)))
            .into_any_element()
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
                .cancel_text(group::CANCEL)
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
        let rows: Vec<_> = decisions
            .iter()
            .enumerate()
            .map(|(number, decision)| self.decision(number, by, decision, cx))
            .collect();
        Some(v_flex().pl(dp(44.)).children(rows).into_any_element())
    }

    pub(super) fn decision(
        &self,
        number: usize,
        by: UserId,
        decision: &Decision,
        cx: &mut Context<Self>,
    ) -> impl ParentElement + Styled + IntoElement + use<> {
        let (id, ago) = (decision.id, say::ago(decision.ago_ms));
        let undo = Button::new(("disown", number))
            .active(gives_way)
            .ghost()
            .icon(IconName::Undo2)
            .tooltip(say::DISOWN)
            .on_click(
                cx.listener(move |this, _, window, cx| match by == this.group.me {
                    true => this.ask_for_words(Deed::Disown(id), window, cx),
                    false => this.ask_to_disown(by, id, window, cx),
                }),
            );
        two_lines(
            ("decision", number),
            decision.what.clone().into(),
            ago.into(),
            cx,
        )
        .child(undo)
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
                .cancel_text(group::CANCEL)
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
            .label(group::INVITE)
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

/// What it is, and when.
fn two_lines(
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
