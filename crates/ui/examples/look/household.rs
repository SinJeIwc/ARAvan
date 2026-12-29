//! What an admin may do with friends who do not exist.

use super::*;

const HOUR: u64 = 3_600_000;

/// `--standing out` and so on.
pub fn standing() -> Standing {
    let mut said = std::env::args().skip_while(|arg| arg != "--standing");
    match said.nth(1).as_deref() {
        Some("suspended") => Standing::Suspended,
        Some("cut-off") => Standing::CutOff,
        Some("out") => Standing::Out,
        Some("unwelcome") => Standing::Unwelcome,
        _ => Standing::Member,
    }
}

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

    fn stand(&mut self, standing: Standing) {
        self.group.standing = standing;
        self.tell(Update::Group(self.group.clone()));
    }

    pub fn manage(&mut self, order: Command) {
        match order {
            Command::SetAdmin { user, admin } => self.person(user, |person| {
                person.role = if admin { Role::Admin } else { Role::Member };
            }),
            Command::Suspend { user, suspended } => self.person(user, |person| {
                person.suspended = suspended;
                person.role = Role::Member;
            }),
            Command::Remove(user) => {
                let people = &mut self.group.people;
                if let Some(at) = people.iter().position(|person| person.id == user) {
                    self.group.gone.push((user, people.remove(at).name));
                }
                self.tell(Update::Group(self.group.clone()));
            }
            Command::AddChannel {
                name,
                for_voice: false,
                look,
            } => {
                self.talks.push(vec![]);
                let id = channel(self.group.channels.len());
                self.group.channels.push(Channel {
                    id,
                    name,
                    look,
                    muted: false,
                });
                self.tell(Update::Group(self.group.clone()));
                self.tell(Update::Show(id));
            }
            Command::ChangeChannel {
                channel,
                name,
                look,
            } => {
                let Group {
                    channels, rooms, ..
                } = &mut self.group;
                let channels = channels
                    .iter_mut()
                    .map(|it| (it.id, &mut it.name, &mut it.look));
                let rooms = rooms
                    .iter_mut()
                    .map(|it| (it.id, &mut it.name, &mut it.look));
                let mut all = channels.chain(rooms);
                if let Some((_, old, worn)) = all.find(|(id, ..)| *id == channel) {
                    (*old, *worn) = (name, look);
                }
                self.tell(Update::Group(self.group.clone()));
            }
            Command::DeleteChannel(gone) => {
                self.group.channels.retain(|channel| channel.id != gone);
                self.group.rooms.retain(|room| room.id != gone);
                self.tell(Update::Group(self.group.clone()));
            }
            Command::SetName(name) => self.person(user(ME), |me| me.name = name),
            Command::AskInvites => self.tell(Update::Invites(self.invites.clone())),
            Command::CancelInvite(id) => {
                self.invites.retain(|invite| invite.id != id);
                self.tell(Update::Invites(self.invites.clone()));
            }
            Command::AskDecisions(by) => {
                let decisions = self.decisions.clone();
                self.tell(Update::Decisions { by, decisions });
            }
            // Every word is right, but three of them are too few.
            Command::Swear { deed, words } => {
                let is_long = words.split_whitespace().count() > 3;
                let trouble = (!is_long).then(|| "Это не твои 24 слова.".to_string());
                self.tell(Update::Sworn { trouble });
                match deed {
                    _ if !is_long => {}
                    Deed::StepDown => {
                        self.group.can = self.group.everyone;
                        self.person(user(ME), |me| me.role = Role::Member);
                    }
                    Deed::Leave => self.stand(Standing::Out),
                    Deed::CutOffThisComputer => self.stand(Standing::CutOff),
                    Deed::Disown(id) => self.decisions.retain(|made| made.id != id),
                }
            }
            Command::StartOver => self.tell(Update::Outside {
                trouble: None,
                has_group: true,
            }),
            Command::GoBack => self.tell(Update::Group(self.group.clone())),
            Command::Disown { by, decision } => {
                self.decisions.retain(|made| made.id != decision);
                let decisions = self.decisions.clone();
                self.tell(Update::Decisions { by, decisions });
            }
            Command::AskPaths => {
                let friends = self.group.people.iter();
                let friends = friends.filter(|person| person.online && person.id != user(ME));
                let ways = [(true, 24), (true, 31), (false, 187), (true, 9)];
                let paths = friends.zip(ways.iter().cycle());
                let paths = paths.map(|(person, &(direct, ms))| Path {
                    user: person.id,
                    direct,
                    rtt_ms: Some(ms),
                });
                self.tell(Update::Paths(paths.collect()));
            }
            Command::AskSpace => self.tell(Update::Space(self.space)),
            Command::GiveSpace(limit) => {
                self.space.limit = limit;
                self.space.taken = self.space.taken.min(limit);
                self.tell(Update::Space(self.space));
            }
            Command::LoadByItself(what) => {
                self.space.automatic = what;
                self.tell(Update::Space(self.space));
            }
            Command::CheckNetwork => self.tell(Update::Network(Check {
                verdict: "Обычный домашний интернет".into(),
                about: "Напрямую получится почти со всеми. Если роутер строгий и у друга, вас \
                        соединит ретранслятор."
                    .into(),
                fits_a_node: std::env::args().any(|arg| arg == "--open"),
                details: [
                    ("Адрес в интернете", "203.0.113.7"),
                    ("IPv6", "нет"),
                    ("До ближайшего ретранслятора", "43 мс"),
                ]
                .map(|(what, value)| (what.into(), value.into()))
                .into(),
            })),
            _ => {}
        }
    }
}
