//! What an admin may do with friends who do not exist.

use super::*;

const HOUR: u64 = 3_600_000;

pub fn gone() -> Vec<(UserId, String)> {
    vec![(user(40), "Тимур".into())]
}

pub fn invites() -> Vec<Invite> {
    let invite = |n, by, left_ms| Invite {
        id: EventId([n; 32]),
        by: user(by),
        left_ms,
    };
    vec![invite(241, ME, 6 * 24 * HOUR), invite(242, 1, 3 * HOUR)]
}

pub fn decisions() -> Vec<Decision> {
    let decisions = [
        (24 * 9, "назначение админом: Женя"),
        (26, "новое приглашение"),
        (2, "удаление: Тимур"),
    ];
    let decisions = (1..).zip(decisions);
    let decision = |(n, (hours, what)): (u8, (u64, &str))| Decision {
        id: EventId([240 - n; 32]),
        ago_ms: hours * HOUR,
        what: what.into(),
    };
    decisions.map(decision).collect()
}

impl History {
    fn person(&mut self, id: UserId, change: impl FnOnce(&mut Person)) {
        let people = &mut self.group.people;
        if let Some(person) = people.iter_mut().find(|person| person.id == id) {
            change(person);
        }
        self.tell(Update::Group(self.group.clone()));
    }

    pub fn manage(&mut self, order: Command) {
        match order {
            Command::SetAdmin { user, admin } => self.person(user, |person| person.admin = admin),
            Command::Suspend { user, suspended } => self.person(user, |person| {
                person.suspended = suspended;
                person.admin &= !suspended;
            }),
            Command::Remove(user) => {
                let people = &mut self.group.people;
                if let Some(at) = people.iter().position(|person| person.id == user) {
                    self.group.gone.push((user, people.remove(at).name));
                }
                self.tell(Update::Group(self.group.clone()));
            }
            Command::AskInvites => self.tell(Update::Invites(self.invites.clone())),
            Command::CancelInvite(id) => {
                self.invites.retain(|invite| invite.id != id);
                self.tell(Update::Invites(self.invites.clone()));
            }
            Command::AskDecisions(by) => {
                let decisions = self.decisions.clone();
                self.tell(Update::Decisions { by, decisions });
            }
            Command::Disown { by, decision } => {
                self.decisions.retain(|made| made.id != decision);
                let decisions = self.decisions.clone();
                self.tell(Update::Decisions { by, decisions });
            }
            _ => {}
        }
    }
}
