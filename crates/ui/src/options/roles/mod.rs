//! The tab where admins make roles and give them to friends. Nothing changes
//! for the friends until it is saved, and then it changes all at once.

mod draft;

use aravan_protocol::{MAX_ROLE_SIGNS, Right, RoleCard, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, Hsla, SharedString, Subscription, Window, div,
    transparent_black,
};
use tokio::sync::mpsc::UnboundedSender;

use self::draft::{Draft, Which};
use super::page::Page;
use super::parts::{note, title, title_and};
use super::unsaved::Unsaved;
use crate::badge;
use crate::board::Ask;
use crate::controls::{Chip, Choice, toggle_about};
use crate::faces::Faces;
use crate::group::id;
use crate::hint::hint;
use crate::link::{Command, Group, Person, Update};
use crate::look::face::face;
use crate::look::{dp, gives_way, signs};
use crate::words::stories::STORIES;
use crate::words::{options, roles as say, signs as called};

/// They stand under these titles.
const RIGHTS: [(&str, &[Right]); 5] = [
    (options::GROUP, &[Right::NameGroup]),
    (say::PLACES, &[Right::MakePlaces, Right::DropPlaces]),
    (STORIES, &[Right::MakeStories]),
    (say::PEOPLE, &[Right::Invite, Right::Judge]),
    (say::ORDER, &[Right::Clean, Right::BlockFiles]),
];

fn name_of(right: Right) -> &'static str {
    match right {
        Right::MakePlaces => "may-make",
        Right::DropPlaces => "may-drop",
        Right::NameGroup => "may-name-group",
        Right::Invite => "may-invite",
        Right::Judge => "may-judge",
        Right::Clean => "may-clean",
        Right::BlockFiles => "may-block",
        Right::MakeStories => "may-make-stories",
    }
}

/// The new admin will be able to take everything from the others, so a slip of
/// the finger is not enough.
pub fn ask_about_an_admin(
    name: &str,
    then: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let ask = Ask {
        icon: IconName::Crown,
        title: say::make_admin(name).into(),
        about: say::MAKE_ADMIN_ABOUT.into(),
        yes: say::DO_MAKE_ADMIN,
        no: None,
        bad: false,
    };
    ask.ask(then, window, cx);
}

pub struct RolesPage {
    commands: UnboundedSender<Command>,
    faces: Entity<Faces>,
    group: Group,
    draft: Draft,
    /// The one before the eyes.
    chosen: Which,
    name: Entity<InputState>,
    /// The program knows what to change and has not answered yet.
    is_saving: bool,
    _watching: Vec<Subscription>,
}

impl Page for RolesPage {
    fn lead(&self) -> SharedString {
        options::ROLES_LEAD.into()
    }

    fn regroup(&mut self, group: &Group, cx: &mut Context<Self>) {
        self.group = group.clone();
        if !self.group.may(Right::Judge) {
            self.draft = Draft::default();
        }
        self.come_back();
        cx.notify();
    }

    fn hear(&mut self, update: &Update, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_saving {
            return;
        }
        let notice = match update {
            Update::RolesSaved => {
                self.is_saved();
                Notification::success(say::SAVED)
            }
            Update::RolesFailed(why) => Notification::error(say::not_saved(why)),
            _ => return,
        };
        self.is_saving = false;
        window.push_notification(notice.id::<RolesPage>(), cx);
        cx.notify();
    }

    fn unsaved(&self, _: &App) -> Option<Unsaved> {
        if self.draft.changes(&self.group).is_empty() {
            return None;
        }
        let trouble = match self.draft.is_nameless(&self.group) {
            true => Some(say::NAMELESS),
            false => self.is_saving.then_some(say::SAVING),
        };
        Some(Unsaved {
            words: trouble.unwrap_or(say::UNSAVED).into(),
            fits: trouble.is_none(),
        })
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.is_saving = true;
        let changes = self.draft.changes(&self.group);
        // Without the engine the whole program is closing.
        let _ = self.commands.send(Command::ChangeRoles(changes));
        cx.notify();
    }

    fn forget(&mut self, cx: &mut Context<Self>) {
        self.draft = Draft::default();
        self.come_back();
        cx.notify();
    }
}

impl RolesPage {
    pub fn new(
        group: Group,
        commands: UnboundedSender<Command>,
        faces: Entity<Faces>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> RolesPage {
        let name = cx.new(|cx| {
            let field = InputState::new(window, cx).placeholder(say::NAME);
            field.validate(|name, _| name.chars().count() <= MAX_ROLE_SIGNS)
        });
        let watching = vec![
            cx.subscribe(&name, |this, _, event, cx| {
                if let InputEvent::Change = event {
                    this.rename(cx);
                }
            }),
            cx.observe_in(&cx.entity(), window, |this, _, window, cx| {
                this.follow(window, cx);
            }),
            cx.observe(&faces, |_, _, cx| cx.notify()),
        ];
        RolesPage {
            commands,
            faces,
            group,
            draft: Draft::default(),
            chosen: Which::Admin,
            name,
            is_saving: false,
            _watching: watching,
        }
    }

    fn card(&self) -> Option<RoleCard> {
        self.draft.card(self.chosen, &self.group)
    }

    /// The one that was before the eyes may not be there any more.
    fn come_back(&mut self) {
        if !self.draft.is_there(self.chosen, &self.group) {
            self.chosen = Which::Admin;
        }
    }

    /// Whatever was made here is in the group now, and there it has another
    /// name for the program.
    fn is_saved(&mut self) {
        if let (Which::New(_), Some(card)) = (self.chosen, self.card()) {
            let mut known = self.group.roles.iter().rev();
            let same =
                |known: &RoleCard| known.name == card.name.trim() && known.colour == card.colour;
            let found = known.find(|(_, known)| same(known));
            self.chosen = found.map_or(Which::Admin, |(role, _)| Which::Own(*role));
        }
        self.draft = Draft::default();
        self.come_back();
    }

    // ---------- changing ----------

    /// What is being saved right now stays as it was sent.
    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Draft)) {
        if !self.is_saving {
            change(&mut self.draft);
            cx.notify();
        }
    }

    /// The field shows the role before the eyes, and another admin may have
    /// given it another name.
    fn follow(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(RoleCard { name, .. }) = self.card()
            && self.name.read(cx).value() != name
        {
            self.name
                .update(cx, |field, cx| field.set_value(name, window, cx));
        }
    }

    fn rename(&mut self, cx: &mut Context<Self>) {
        let (which, name) = (self.chosen, self.name.read(cx).value());
        // Otherwise a role would count as renamed as soon as it is looked at.
        if self.card().is_some_and(|card| card.name != name) {
            self.change(cx, |draft| draft.rename(which, name.into()));
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_saving {
            return;
        }
        let all = self.draft.all(&self.group).into_iter();
        let cards = all.filter_map(|which| self.draft.card(which, &self.group));
        let taken = cards.map(|card| card.colour);
        let taken: Vec<_> = taken.chain([badge::FOUNDER, badge::ADMIN]).collect();
        let colour = signs::rarest(5, signs::tones(), &taken);
        self.chosen = self.draft.make(say::NEW.into(), colour);
        self.follow(window, cx);
        self.name.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
        cx.notify();
    }

    fn give(&mut self, user: UserId, which: Which, window: &mut Window, cx: &mut Context<Self>) {
        let person = self.group.person(user);
        match person {
            Some(person) if which == Which::Admin && !person.is_admin() => {
                let this = cx.weak_entity();
                let then = move |_: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| {
                        this.change(cx, |draft| draft.give(user, which));
                    });
                };
                ask_about_an_admin(&person.name, then, window, cx);
            }
            _ => self.change(cx, |draft| draft.give(user, which)),
        }
    }

    fn take(&mut self, user: UserId, which: Which, cx: &mut Context<Self>) {
        let group = self.group.clone();
        if let Some(person) = group.person(user) {
            self.change(cx, |draft| draft.take(person, which, &group));
        }
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let which = self.chosen;
        let delete = move |this: &mut Self, cx: &mut Context<Self>| {
            this.change(cx, |draft| draft.delete(which));
            this.come_back();
        };
        // Nobody has seen a new one.
        let Some(card) = self.card().filter(|_| matches!(which, Which::Own(_))) else {
            return delete(self, cx);
        };
        let this = cx.weak_entity();
        let ask = Ask {
            icon: IconName::Trash,
            title: say::delete(card.name.trim()).into(),
            about: say::DELETE_ABOUT.into(),
            yes: say::DELETE,
            no: None,
            bad: true,
        };
        let then = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| delete(this, cx));
        };
        ask.ask(then, window, cx);
    }

    // ---------- drawing ----------

    fn tone(&self, which: Which, cx: &App) -> Hsla {
        match which {
            Which::Founder => signs::role_tone(badge::FOUNDER),
            Which::Admin => signs::role_tone(badge::ADMIN),
            Which::Everyone => cx.theme().muted_foreground,
            Which::Own(_) | Which::New(_) => {
                let card = self.draft.card(which, &self.group);
                signs::role_tone(card.map_or(0, |card| card.colour))
            }
        }
    }

    fn list(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let all = self.draft.all(&self.group);
        let name = |which| -> SharedString {
            match which {
                Which::Founder => say::FOUNDER.into(),
                Which::Admin => say::ADMIN.into(),
                Which::Everyone => say::EVERYONE.into(),
                Which::Own(_) | Which::New(_) => {
                    let card = self.draft.card(which, &self.group);
                    card.unwrap_or_default().name.into()
                }
            }
        };
        let rows = all.iter().map(|which| {
            let holders = self.draft.holders(*which, &self.group).len();
            let count = (*which != Which::Everyone).then_some(holders);
            (self.tone(*which, cx), count)
        });
        let rows: Vec<_> = rows.collect();
        let this = cx.weak_entity();
        let choose = move |which, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.chosen = which;
                cx.notify();
            });
        };
        let list = Choice::new("role", say::ROLES, self.chosen, all, name, choose);
        let make = Button::new("new-role")
            .active(gives_way)
            .outline()
            .icon(IconName::Plus)
            .label(say::NEW)
            .w_full()
            .max_w(dp(226.))
            .h(dp(46.))
            .border_dashed()
            .on_click(cx.listener(|this, _, window, cx| this.make(window, cx)));
        v_flex()
            .gap(dp(11.))
            .child(list.counted(rows, window, cx))
            .child(make)
            .into_any_element()
    }

    fn name_and_colour(
        &self,
        card: &RoleCard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let field = Input::new(&self.name)
            .id("role-name")
            .aria_label(say::NAME)
            .large()
            .h(dp(42.));
        let (this, which) = (cx.weak_entity(), self.chosen);
        let paint = move |colour, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.change(cx, |draft| draft.paint(which, colour));
            });
        };
        let name = |colour| called::tone(colour).unwrap_or_default();
        let colours = Choice::new(
            "role-tone",
            say::COLOUR,
            card.colour,
            signs::tones(),
            name,
            paint,
        );
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(dp(12.))
            .child(div().flex_1().min_w(dp(180.)).child(field))
            .child(colours.paints(signs::role_tone, None, None, window, cx))
            .into_any_element()
    }

    /// Whoever cannot have it is not here. The others may have to keep it.
    fn may_hold(&self, person: &Person) -> bool {
        let is_founder = self.group.founder == Some(person.id);
        match self.chosen {
            Which::Founder => is_founder,
            Which::Admin if is_founder => false,
            // The group does not accept a suspended admin.
            Which::Admin => person.is_admin() || person.is_under_us && !person.suspended,
            _ => person.is_under_us,
        }
    }

    fn holders(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (which, paint) = (self.chosen, self.tone(self.chosen, cx));
        let people = self.group.people.iter();
        let people: Vec<_> = people.filter(|person| self.may_hold(person)).collect();
        if people.is_empty() {
            return note(say::NO_HOLDERS, cx);
        }
        let chips = people.into_iter().map(|person| {
            let user = person.id;
            let chip = Chip {
                id: id("holder", &user.0),
                name: person.name.clone().into(),
                picture: face(self.faces.read(cx).of(user), 29.).into_any_element(),
                is_on: self.draft.role_of(person, &self.group) == which,
                paint,
            };
            let this = cx.weak_entity();
            let act = move |on: bool, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| match on {
                    true => this.give(user, which, window, cx),
                    false => this.take(user, which, cx),
                });
            };
            chip.draw(person.is_under_us.then_some(act), window, cx)
        });
        let chips: Vec<_> = chips.collect();
        div()
            .flex()
            .flex_wrap()
            .gap(dp(8.))
            .children(chips)
            .into_any_element()
    }

    fn rights(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (which, card) = (self.chosen, self.card());
        let everyone = self.draft.card(Which::Everyone, &self.group);
        let for_all = everyone.map(|card| card.rights).unwrap_or_default();
        let mut all = vec![];
        for (words, rights) in RIGHTS {
            all.push(match card.is_some() && rights.contains(&Right::Judge) {
                true => title_and(words, hint("not-all", say::NOT_ALL, say::NOT_ALL_ABOUT, cx)),
                false => title(words),
            });
            for right in rights.iter().copied() {
                let [label, mut about] = say::right(right);
                let is_for_all = which != Which::Everyone && for_all.has(right);
                let (is_on, may_change) = match &card {
                    // Admins may do everything.
                    None => (true, false),
                    Some(_) if right == Right::Judge => continue,
                    Some(_) if is_for_all => {
                        about = say::FOR_ALL;
                        (true, false)
                    }
                    Some(card) => (card.rights.has(right), true),
                };
                let this = cx.weak_entity();
                let act = move |on: bool, _: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| {
                        this.change(cx, |draft| draft.allow(which, right, on));
                    });
                };
                let act = may_change.then_some(act);
                all.push(toggle_about(name_of(right), label, about, is_on, act, cx));
            }
        }
        all
    }

    fn about(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let card = self.card();
        let about = |words: &'static str| {
            let about = div().line_height(dp(22.)).child(words);
            about.into_any_element()
        };
        let mut all = vec![match (self.chosen, &card) {
            (Which::Founder, _) => about(say::FOUNDER_ABOUT),
            (Which::Everyone, _) => about(say::EVERYONE_ABOUT),
            (Which::Own(_) | Which::New(_), Some(card)) => self.name_and_colour(card, window, cx),
            _ => about(say::ADMIN_ABOUT),
        }];
        if self.chosen != Which::Everyone {
            all.extend([title(say::HOLDERS), self.holders(window, cx)]);
        }
        all.extend(self.rights(cx));
        if matches!(self.chosen, Which::Own(_) | Which::New(_)) {
            let theme = cx.theme();
            let quiet = ButtonCustomVariant::new(cx)
                .color(transparent_black())
                .foreground(theme.danger)
                .hover(theme.muted)
                .active(theme.muted);
            let delete = Button::new("delete-role")
                .active(gives_way)
                .custom(quiet)
                .icon(IconName::Trash)
                .label(say::DELETE)
                .h(dp(40.))
                .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx)));
            all.push(div().pt(dp(22.)).child(delete).into_any_element());
        }
        all
    }
}

impl Render for RolesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list(window, cx);
        let about = self.about(window, cx);
        // Side by side, and in a narrow window the list goes above.
        div()
            .id("roles")
            .test_support()
            .pt(dp(20.))
            .flex()
            .flex_wrap()
            .items_start()
            .gap(dp(26.))
            .child(
                div()
                    .flex_grow_1()
                    .flex_basis(dp(226.))
                    .min_w_0()
                    .child(list),
            )
            .child(
                v_flex()
                    .flex_grow(999.)
                    .flex_basis(dp(420.))
                    .min_w_0()
                    .children(about),
            )
    }
}
