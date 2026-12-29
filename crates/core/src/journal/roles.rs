//! Roles, and how all of them are changed at once.

use std::collections::{BTreeMap, BTreeSet};

use aravan_protocol::{
    Body, Right, Rights, Role, RoleCard, RoleId, Timeline, UserId, VerifiedEvent,
};

use super::{Journal, JournalError};
use crate::identity::Identity;
use crate::view::clean_line;

/// What there is besides admins.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Roles {
    /// What everybody may do.
    pub everyone: Rights,
    /// Those that the group has made for itself, from the oldest.
    pub own: Vec<(RoleId, RoleCard)>,
    /// Whoever has created the group.
    pub founder: Option<UserId>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RoleChange {
    Create {
        card: RoleCard,
        holders: Vec<UserId>,
    },
    Edit {
        /// `None` is what everybody may do. Only the rights count then.
        role: Option<RoleId>,
        card: RoleCard,
    },
    Delete(RoleId),
    Give {
        user: UserId,
        role: Role,
    },
}

/// Whatever everybody could do before there were roles is for admins in a new
/// group. They may give it to others.
pub(super) fn of_a_new_group() -> Body {
    edit(None, only(Rights::of(&[Right::MakeStories])))
}

fn edit(role: Option<RoleId>, card: RoleCard) -> Body {
    Body::RoleEdit { role, card }
}

/// Nobody sees a name or a colour of what everybody may do.
fn only(rights: Rights) -> RoleCard {
    RoleCard {
        rights,
        ..RoleCard::default()
    }
}

impl Journal {
    pub fn roles(&self) -> Roles {
        let timeline = self.timeline();
        let mut own = timeline.roles();
        for (_, card) in &mut own {
            card.name = clean_line(&card.name);
        }
        Roles {
            everyone: timeline.everyone(),
            own,
            founder: timeline.founder(),
        }
    }

    /// What this person may do on this computer.
    pub fn own_rights(&self, me: &UserId) -> Rights {
        match self.is_welcome(&self.own) {
            true => self.timeline.rights(me),
            false => Rights::NONE,
        }
    }

    /// Makes all of these changes or none. Friends may hear of them in parts, so
    /// whatever is allowed before and after is allowed all the way in between:
    /// first come more rights, then the people, then fewer rights.
    pub fn change_roles(
        &mut self,
        identity: &Identity,
        changes: Vec<RoleChange>,
        now_ms: u64,
    ) -> Result<Vec<VerifiedEvent>, JournalError> {
        let mut draft = self.draft(identity, None, None, now_ms);
        let mut given = BTreeMap::new();
        let (mut fewer, mut deleted) = (vec![], vec![]);
        for change in changes {
            match change {
                RoleChange::Create { card, holders } => {
                    let role = RoleId(self.put(&mut draft, Body::RoleCreate(card))?);
                    let holders = holders.into_iter();
                    given.extend(holders.map(|user| (user, Role::Own(role))));
                }
                RoleChange::Edit { role, card } => {
                    let new = match role {
                        Some(_) => card,
                        None => only(card.rights),
                    };
                    let old = self.card(role);
                    let had = old.as_ref().map_or(Rights::NONE, |old| old.rights);
                    let loses = had.without(new.rights) != Rights::NONE;
                    let gains = new.rights.without(had) != Rights::NONE;
                    if gains || !loses && old.as_ref() != Some(&new) {
                        let rights = new.rights.and(had);
                        let more = RoleCard {
                            rights,
                            ..new.clone()
                        };
                        self.put(&mut draft, edit(role, more))?;
                    }
                    if loses {
                        fewer.push((role, new));
                    }
                }
                RoleChange::Delete(role) => deleted.push(role),
                RoleChange::Give { user, role } => {
                    given.insert(user, role);
                }
            }
        }
        let mut roles = self.roles_of_members();
        given.retain(|user, role| roles.get(user) != Some(role));
        if !given.is_empty() && !draft.events.is_empty() {
            let control = [&self.control[..], &draft.events].concat();
            draft.after = Some(Timeline::build(self.group, &control));
        }
        for (user, role) in given {
            let give = Body::MemberRole {
                user,
                role,
                seen: self.seen(&user),
                owner_sig: None,
            };
            self.put(&mut draft, give)?;
            roles.insert(user, role);
        }
        let mut cut = BTreeSet::new();
        for (role, card) in fewer {
            self.put(&mut draft, edit(role, card))?;
            cut.insert(role);
        }
        for role in deleted {
            self.put(&mut draft, Body::RoleDelete { role })?;
            cut.insert(Some(role));
        }
        // Without this they could still use what they have lost, with an earlier
        // date.
        roles.retain(|_, role| match role {
            Role::Admin => false,
            Role::Member => cut.contains(&None),
            Role::Own(role) => cut.contains(&None) || cut.contains(&Some(*role)),
        });
        for user in roles.into_keys() {
            let seen = self.seen(&user);
            self.put(&mut draft, Body::MemberSeen { user, seen })?;
        }
        self.save_own(draft.events)
    }

    fn card(&self, role: Option<RoleId>) -> Option<RoleCard> {
        let Some(role) = role else {
            return Some(only(self.timeline.everyone()));
        };
        let mut roles = self.timeline.roles().into_iter();
        roles.find(|(id, _)| *id == role).map(|(_, card)| card)
    }

    /// Whoever had a role that was deleted is a friend like any other.
    pub(crate) fn roles_of_members(&self) -> BTreeMap<UserId, Role> {
        let known: BTreeSet<_> = self
            .timeline
            .roles()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let role = |role| match role {
            Role::Own(id) if !known.contains(&id) => Role::Member,
            role => role,
        };
        let members = self.timeline.members().iter();
        members.map(|(user, m)| (*user, role(m.role))).collect()
    }
}

#[cfg(test)]
mod tests;
