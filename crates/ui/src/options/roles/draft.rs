//! What the person has changed about the roles and has not told anybody yet.
//!
//! These are only the changes, not a copy of the roles. So nothing is lost if
//! another admin changes something else in the meantime.

use std::collections::{BTreeMap, BTreeSet};

use aravan_protocol::{Right, Rights, Role, RoleCard, RoleId, UserId};

use crate::link::{Group, Person, RoleChange};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Founder,
    Admin,
    Own(RoleId),
    /// It is only here so far, and this is its number.
    New(usize),
    /// What everybody may do. Those who have no other role have this one.
    Everyone,
}

#[derive(Clone, Default)]
struct Touched {
    name: Option<String>,
    colour: Option<u8>,
    on: Rights,
    off: Rights,
}

impl Touched {
    fn upon(&self, card: &RoleCard) -> RoleCard {
        RoleCard {
            name: self.name.clone().unwrap_or_else(|| card.name.clone()),
            colour: self.colour.unwrap_or(card.colour),
            rights: card.rights.without(self.off).and(self.on),
        }
    }
}

#[derive(Default)]
pub struct Draft {
    /// `None` is what everybody may do.
    touched: BTreeMap<Option<RoleId>, Touched>,
    /// `None` are those that have been deleted again.
    made: Vec<Option<RoleCard>>,
    deleted: BTreeSet<RoleId>,
    given: BTreeMap<UserId, Which>,
}

impl Draft {
    /// As they stand in the list.
    pub fn all(&self, group: &Group) -> Vec<Which> {
        let founder = group.founder.and_then(|founder| group.person(founder));
        let own = group.roles.iter().map(|(role, _)| Which::Own(*role));
        let new = (0..self.made.len()).map(Which::New);
        let own = own.chain(new).filter(|which| self.is_there(*which, group));
        founder
            .map(|_| Which::Founder)
            .into_iter()
            .chain([Which::Admin])
            .chain(own)
            .chain([Which::Everyone])
            .collect()
    }

    pub fn is_there(&self, which: Which, group: &Group) -> bool {
        match which {
            Which::Founder | Which::Admin | Which::Everyone => true,
            Which::New(number) => self.made.get(number).is_some_and(Option::is_some),
            Which::Own(role) => !self.deleted.contains(&role) && group.card(role).is_some(),
        }
    }

    /// `None` for those that nobody can change.
    pub fn card(&self, which: Which, group: &Group) -> Option<RoleCard> {
        let role = match which {
            Which::Founder | Which::Admin => return None,
            Which::New(number) => return self.made.get(number)?.clone(),
            Which::Own(role) => Some(role),
            Which::Everyone => None,
        };
        let known = known(role, group)?;
        Some(match self.touched.get(&role) {
            Some(touched) => touched.upon(&known),
            None => known,
        })
    }

    pub fn role_of(&self, person: &Person, group: &Group) -> Which {
        if group.founder == Some(person.id) {
            return Which::Founder;
        }
        let given = self.given.get(&person.id).copied();
        let given = given.filter(|which| self.is_there(*which, group));
        let which = given.unwrap_or(match person.role {
            Role::Admin => Which::Admin,
            Role::Member => Which::Everyone,
            Role::Own(role) => Which::Own(role),
        });
        match self.is_there(which, group) {
            true => which,
            false => Which::Everyone,
        }
    }

    pub fn holders<'a>(&self, which: Which, group: &'a Group) -> Vec<&'a Person> {
        let people = group.people.iter();
        people
            .filter(|person| self.role_of(person, group) == which)
            .collect()
    }

    // ---------- changing ----------

    pub fn rename(&mut self, which: Which, name: String) {
        match which {
            Which::New(number) => {
                if let Some(Some(card)) = self.made.get_mut(number) {
                    card.name = name;
                }
            }
            Which::Own(role) => self.touch(Some(role)).name = Some(name),
            _ => {}
        }
    }

    pub fn paint(&mut self, which: Which, colour: u8) {
        match which {
            Which::New(number) => {
                if let Some(Some(card)) = self.made.get_mut(number) {
                    card.colour = colour;
                }
            }
            Which::Own(role) => self.touch(Some(role)).colour = Some(colour),
            _ => {}
        }
    }

    pub fn allow(&mut self, which: Which, right: Right, on: bool) {
        let role = match which {
            Which::New(number) => {
                if let Some(Some(card)) = self.made.get_mut(number) {
                    card.rights = card.rights.with(right, on);
                }
                return;
            }
            Which::Own(role) => Some(role),
            Which::Everyone => None,
            Which::Founder | Which::Admin => return,
        };
        let touched = self.touch(role);
        touched.on = touched.on.with(right, on);
        touched.off = touched.off.with(right, !on);
    }

    fn touch(&mut self, role: Option<RoleId>) -> &mut Touched {
        self.touched.entry(role).or_default()
    }

    /// Everybody has one role, so this takes the other one away.
    pub fn give(&mut self, user: UserId, which: Which) {
        self.given.insert(user, which);
    }

    /// If the person had another one before, that was not to be lost.
    pub fn take(&mut self, person: &Person, which: Which, group: &Group) {
        self.given.remove(&person.id);
        if self.role_of(person, group) == which {
            self.give(person.id, Which::Everyone);
        }
    }

    pub fn make(&mut self, name: String, colour: u8) -> Which {
        let rights = Rights::NONE;
        self.made.push(Some(RoleCard {
            name,
            colour,
            rights,
        }));
        Which::New(self.made.len() - 1)
    }

    /// Whoever had it becomes a plain friend.
    pub fn delete(&mut self, which: Which) {
        match which {
            Which::New(number) => {
                if let Some(card) = self.made.get_mut(number) {
                    *card = None;
                }
            }
            Which::Own(role) => {
                self.deleted.insert(role);
            }
            _ => {}
        }
    }

    // ---------- telling ----------

    /// Whether some role would have no name.
    pub fn is_nameless(&self, group: &Group) -> bool {
        let all = self.all(group).into_iter();
        let mut own = all.filter(|which| matches!(which, Which::Own(_) | Which::New(_)));
        own.any(|which| {
            let card = self.card(which, group);
            card.is_some_and(|card| card.name.trim().is_empty())
        })
    }

    /// All that the group does not say yet.
    pub fn changes(&self, group: &Group) -> Vec<RoleChange> {
        let mut changes = vec![];
        for role in self.touched.keys().copied() {
            let which = role.map_or(Which::Everyone, Which::Own);
            if !self.is_there(which, group) {
                continue;
            }
            if let Some(card) = self.card(which, group).map(trimmed)
                && known(role, group) != Some(card.clone())
            {
                changes.push(RoleChange::Edit { role, card });
            }
        }
        for (number, card) in self.made.iter().enumerate() {
            if let Some(card) = card.clone().map(trimmed) {
                let holders = self.holders(Which::New(number), group);
                let holders = holders.into_iter().map(|person| person.id).collect();
                changes.push(RoleChange::Create { card, holders });
            }
        }
        for person in &group.people {
            let role = match self.role_of(person, group) {
                Which::Admin => Role::Admin,
                Which::Own(role) => Role::Own(role),
                Which::Everyone => Role::Member,
                Which::Founder | Which::New(_) => continue,
            };
            // With the role that is deleted it goes by itself.
            let is_lost = matches!(person.role, Role::Own(old)
                if !self.is_there(Which::Own(old), group));
            if role != person.role && !(is_lost && role == Role::Member) {
                changes.push(RoleChange::Give {
                    user: person.id,
                    role,
                });
            }
        }
        let known = group.roles.iter().map(|(role, _)| *role);
        let deleted = known.filter(|role| self.deleted.contains(role));
        changes.extend(deleted.map(RoleChange::Delete));
        changes
    }
}

/// As the group knows it.
fn known(role: Option<RoleId>, group: &Group) -> Option<RoleCard> {
    match role {
        Some(role) => group.card(role).cloned(),
        None => Some(RoleCard {
            rights: group.everyone,
            ..RoleCard::default()
        }),
    }
}

fn trimmed(card: RoleCard) -> RoleCard {
    RoleCard {
        name: card.name.trim().into(),
        ..card
    }
}

#[cfg(test)]
mod tests {
    use aravan_protocol::EventId;

    use super::*;
    use crate::link::Standing;

    const ANYA: UserId = UserId([1; 32]);
    const BORYA: UserId = UserId([2; 32]);
    const VASYA: UserId = UserId([3; 32]);

    fn role(n: u8) -> RoleId {
        RoleId(EventId([n; 32]))
    }

    fn card(name: &str, rights: &[Right]) -> RoleCard {
        RoleCard {
            name: name.into(),
            colour: 1,
            rights: Rights::of(rights),
        }
    }

    fn person(id: UserId, role: Role) -> Person {
        Person {
            id,
            name: String::new(),
            role,
            is_under_us: true,
            suspended: false,
            online: true,
            avatar: None,
            look: None,
        }
    }

    /// Anya has made the group, Borya is a guide and Vasya is a plain friend.
    fn group() -> Group {
        Group {
            name: "Наши".into(),
            me: ANYA,
            channels: vec![],
            rooms: vec![],
            people: vec![
                person(ANYA, Role::Admin),
                person(BORYA, Role::Own(role(1))),
                person(VASYA, Role::Member),
            ],
            gone: vec![],
            standing: Standing::Member,
            can: Rights::ALL,
            roles: vec![
                (role(1), card("Проводник", &[Right::Invite])),
                (role(2), card("Сторож", &[])),
            ],
            everyone: Rights::NONE,
            founder: Some(ANYA),
            computers: vec![],
        }
    }

    fn names(people: Vec<&Person>) -> Vec<UserId> {
        people.into_iter().map(|person| person.id).collect()
    }

    #[test]
    fn whatever_is_put_back_is_not_a_change() {
        let (group, mut draft) = (group(), Draft::default());
        let guide = Which::Own(role(1));
        assert_eq!(draft.changes(&group), []);
        draft.allow(guide, Right::Clean, true);
        draft.rename(guide, "Погонщик".into());
        draft.give(VASYA, guide);
        draft.allow(Which::Everyone, Right::MakePlaces, true);
        assert_eq!(draft.changes(&group).len(), 3);
        draft.allow(guide, Right::Clean, false);
        draft.rename(guide, " Проводник ".into());
        draft.give(VASYA, Which::Everyone);
        draft.allow(Which::Everyone, Right::MakePlaces, false);
        assert_eq!(draft.changes(&group), []);
    }

    #[test]
    fn one_role_for_one_person() {
        let (group, mut draft) = (group(), Draft::default());
        let (guide, guard) = (Which::Own(role(1)), Which::Own(role(2)));
        assert_eq!(names(draft.holders(guide, &group)), [BORYA]);
        draft.give(BORYA, guard);
        assert_eq!(names(draft.holders(guide, &group)), []);
        assert_eq!(names(draft.holders(guard, &group)), [BORYA]);
        let give = RoleChange::Give {
            user: BORYA,
            role: Role::Own(role(2)),
        };
        assert_eq!(draft.changes(&group), [give]);
    }

    #[test]
    fn new_role_begins_with_nothing_but_a_name() {
        let (group, mut draft) = (group(), Draft::default());
        let new = draft.make("Новая роль".into(), 5);
        let card = draft.card(new, &group).unwrap();
        assert_eq!((&*card.name, card.colour), ("Новая роль", 5));
        assert_eq!(card.rights, Rights::NONE);
        assert_eq!(names(draft.holders(new, &group)), []);

        // It stands after the others and before what everybody may do.
        let all = draft.all(&group);
        assert_eq!(all[all.len() - 2..], [new, Which::Everyone]);

        draft.give(VASYA, new);
        draft.allow(new, Right::Clean, true);
        let card = RoleCard {
            rights: Rights::of(&[Right::Clean]),
            ..card
        };
        let holders = vec![VASYA];
        assert_eq!(
            draft.changes(&group),
            [RoleChange::Create { card, holders }]
        );
    }

    #[test]
    fn deleted_role_leaves_plain_friends() {
        let (group, mut draft) = (group(), Draft::default());
        draft.delete(Which::Own(role(1)));
        assert!(!draft.all(&group).contains(&Which::Own(role(1))));
        assert_eq!(
            names(draft.holders(Which::Everyone, &group)),
            [BORYA, VASYA]
        );
        assert_eq!(draft.changes(&group), [RoleChange::Delete(role(1))]);

        // One that nobody has seen is simply not there any more.
        let mut draft = Draft::default();
        let new = draft.make("Новая роль".into(), 5);
        draft.give(VASYA, new);
        draft.delete(new);
        assert_eq!(names(draft.holders(Which::Everyone, &group)), [VASYA]);
        assert_eq!(draft.changes(&group), []);
    }

    #[test]
    fn what_another_admin_does_is_not_undone() {
        let (mut group, mut draft) = (group(), Draft::default());
        let guide = Which::Own(role(1));
        draft.allow(guide, Right::Clean, true);
        draft.allow(Which::Own(role(2)), Right::Clean, true);
        draft.give(VASYA, Which::Own(role(2)));

        // The guides may delete channels now and have another name, the guards
        // are no more, and there is a new role.
        let theirs = card("Погонщик", &[Right::Invite, Right::DropPlaces]);
        group.roles = vec![(role(1), theirs), (role(3), card("Повар", &[]))];
        assert!(draft.all(&group).contains(&Which::Own(role(3))));
        let all = [Right::Invite, Right::DropPlaces, Right::Clean];
        let edit = RoleChange::Edit {
            role: Some(role(1)),
            card: card("Погонщик", &all),
        };
        assert_eq!(draft.changes(&group), [edit]);
    }

    #[test]
    fn role_needs_a_name() {
        let (group, mut draft) = (group(), Draft::default());
        assert!(!draft.is_nameless(&group));
        draft.rename(Which::Own(role(2)), "  ".into());
        assert!(draft.is_nameless(&group));
        draft.delete(Which::Own(role(2)));
        assert!(!draft.is_nameless(&group));
    }
}
