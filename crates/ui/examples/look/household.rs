//! What an admin may do with friends who do not exist.

use aravan_protocol::{Right, RoleCard, RoleId};
use aravan_ui::link::{Firewall, RoleChange, Said};

use super::voice::device;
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

fn own(n: u8) -> RoleId {
    RoleId(EventId([n; 32]))
}

pub fn roles() -> Vec<(RoleId, RoleCard)> {
    let guide = [Right::DropPlaces, Right::Invite];
    let role = |name: &str, colour, rights| RoleCard {
        name: name.into(),
        colour,
        rights: Rights::of(rights),
    };
    vec![
        (own(231), role("Проводник", 1, &guide)),
        (own(232), role("Летописец", 6, &[])),
    ]
}

pub fn role_of(n: u8, am_admin: bool) -> Role {
    match n {
        1 => Role::Admin,
        2 => Role::Own(own(231)),
        7 => Role::Own(own(232)),
        ME if am_admin => Role::Admin,
        _ => Role::Member,
    }
}

pub fn computers() -> Vec<Computer> {
    let computer = |n, name: &str, days: u64, is_online| Computer {
        device: device(n),
        name: Some(name.into()),
        added_ms: now() - days * 24 * HOUR,
        is_this: n == ME,
        is_online,
    };
    vec![
        computer(ME, "Windows", 31, true),
        computer(61, "Mac", 2, true),
        computer(62, "Windows", 90, false),
    ]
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

    fn give(&mut self, role: Role, holders: &[UserId]) {
        for person in &mut self.group.people {
            if holders.contains(&person.id) {
                person.role = role;
            }
        }
    }

    fn change_role(&mut self, change: RoleChange) {
        let roles = &mut self.group.roles;
        match change {
            RoleChange::Create { card, holders } => {
                let role = own(233 + roles.len() as u8);
                roles.push((role, card));
                self.give(Role::Own(role), &holders);
            }
            RoleChange::Edit { role: None, card } => self.group.everyone = card.rights,
            RoleChange::Edit { role, card } => {
                let found = roles.iter_mut().find(|(own, _)| Some(*own) == role);
                if let Some((_, old)) = found {
                    *old = card;
                }
            }
            RoleChange::Delete(role) => {
                roles.retain(|(own, _)| *own != role);
                let people = self.group.people.iter();
                let had = people.filter(|person| person.role == Role::Own(role));
                let had: Vec<_> = had.map(|person| person.id).collect();
                self.give(Role::Member, &had);
            }
            RoleChange::Give { user, role } => self.give(role, &[user]),
        }
    }

    pub fn manage(&mut self, order: Command) {
        match order {
            Command::GiveRole { user, role } => self.person(user, |person| person.role = role),
            Command::ChangeRoles(changes) => {
                for change in changes {
                    self.change_role(change);
                }
                self.tell(Update::Group(self.group.clone()));
                self.tell(Update::RolesSaved);
            }
            Command::Suspend { user, suspended } => self.person(user, |person| {
                person.suspended = suspended;
                if person.is_admin() {
                    person.role = Role::Member;
                }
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
            Command::RenameGroup(name) => {
                self.group.name = name;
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
                    Deed::CutOff(computer) if computer == device(ME) => {
                        self.stand(Standing::CutOff);
                    }
                    Deed::CutOff(computer) => {
                        let mine = &mut self.group.computers;
                        mine.retain(|other| other.device != computer);
                        self.tell(Update::Group(self.group.clone()));
                    }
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
            Command::AskFirewall if std::env::args().any(|arg| arg == "--wall") => {
                self.tell(Update::Firewall(Firewall::TurnsAway));
            }
            Command::PassFirewall => self.tell(Update::Firewall(Firewall::LetsIn)),
            Command::CheckNetwork => self.tell(Update::Network(Check {
                verdict: "Обычный домашний интернет".into(),
                about: "Напрямую получится почти со всеми. Если у друга строгий роутер, это \
                        может занять несколько секунд, а пока вас соединяет ретранслятор."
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
            // A made-up model, so that the note can be seen without Ollama.
            Command::SumUpTheDay(_) => self.tell(Update::Bot(Said::Answer(
                "Утром спорили, брать ли билеты на девять или на одиннадцать, и взяли на \
                 девять. Потом Боря прислал три снимка с прошлой поездки, и все вспомнили, \
                 что палатку так никто и не починил. Договорились встретиться в субботу у \
                 Васи и заодно посмотреть, что с ней."
                    .into(),
            ))),
            Command::AskBot { question, .. } => match std::env::args().any(|arg| arg == "--mute") {
                true => self.tell(Update::Bot(Said::Trouble(
                    "Модель на этом компьютере молчит. Похоже, Ollama сейчас не запущена.".into(),
                ))),
                false => self.tell(Update::Bot(Said::Answer(format!(
                    "Ты спросил «{question}». В этой переписке об этом ничего нет."
                )))),
            },
            _ => {}
        }
    }
}
