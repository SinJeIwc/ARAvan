//! Everything that a window shows when it comes.

use aravan_core::{Core, CoreError};
use aravan_protocol::{BlobHash, ChannelKind, UserId};
use aravan_ui::link::{Avatar, Channel, Computer, Group, Person, Room, Update};
use aravan_words::explain;

use super::{State, Worker, household};

impl Worker {
    pub(super) async fn tell_everything(&mut self) {
        match &self.state {
            State::Inside(core) => {
                let core = core.clone();
                self.tell_words();
                self.tell_group().await;
                self.tell_album(&core).await;
                self.tell_what_is_being_added();
                self.tell(Update::Unread(self.unread.clone()));
                self.tell_autostart();
                self.tell_what_to_show();
                self.tell_what_is_owed();
                self.tell_who_types(&core).await;
                if let Err(e) = self.tell_about_rooms(&core).await {
                    self.tell(Update::Trouble(explain(&e)));
                }
            }
            State::Outside(trouble) => self.tell(Update::Outside {
                trouble: trouble.clone(),
                has_group: self.has_group,
            }),
            State::Entering => self.tell(Update::Busy),
            State::Broken(why) => self.tell(Update::Broken(why.clone())),
        }
    }

    async fn tell_about_rooms(&mut self, core: &Core) -> Result<(), CoreError> {
        self.tell_sound(core).await?;
        self.tell_volumes(core).await?;
        self.tell_viewers(core).await?;
        self.tell_voice(core).await
    }

    pub(super) fn tell_what_is_owed(&mut self) {
        if self.window.is_some() {
            for text in std::mem::take(&mut self.owed) {
                self.tell(Update::Failed { draft: None, text });
            }
        }
    }

    pub(super) async fn tell_who_types(&mut self, core: &Core) {
        // It is not worth a complaint.
        let typing = core.who_types().await.unwrap_or_default();
        if typing != self.typing {
            self.tell(Update::Typing(typing.clone()));
            self.typing = typing;
        }
    }

    /// Comes before the group, or the person would see the group for a moment.
    fn tell_words(&self) {
        let Some(core) = self.core().filter(|_| !self.words_wait) else {
            return;
        };
        match core.phrase() {
            Ok(Some(words)) => self.tell(Update::Words(words)),
            Ok(None) => {}
            Err(e) => self.tell(Update::Trouble(explain(&e))),
        }
    }

    pub(super) fn tell_autostart(&self) {
        if let Some(on) = self.autostart.is_on() {
            self.tell(Update::Autostart(on));
        }
    }

    pub(super) fn tell_what_to_show(&mut self) {
        if self.window.is_some()
            && let Some(channel) = self.show.take()
        {
            self.tell(Update::Show(channel));
        }
    }

    pub(super) async fn tell_group(&mut self) {
        let Some(core) = self.core().filter(|_| self.window.is_some()) else {
            return;
        };
        match self.group(&core).await {
            Ok(group) => self.tell(Update::Group(group)),
            Err(e) => self.tell(Update::Trouble(explain(&e))),
        }
    }

    async fn group(&mut self, core: &Core) -> Result<Group, CoreError> {
        let online: Vec<UserId> = core.peers().await?.iter().map(|peer| peer.user).collect();
        let mut people = vec![];
        self.people = core.people().await?;
        let juniors = core.juniors().await?;
        for person in self.people.clone() {
            let avatar = match person.avatar {
                Some(hash) => self.avatar(core, hash).await?,
                None => None,
            };
            people.push(Person {
                id: person.user,
                name: person.name,
                role: person.role,
                is_under_us: juniors.contains(&person.user),
                suspended: person.suspended,
                online: person.user == core.user() || online.contains(&person.user),
                avatar,
                look: person.look,
            });
        }
        let (mut channels, mut rooms) = (vec![], vec![]);
        for channel in core.channels().await? {
            let (id, name, look) = (channel.id, channel.name, channel.look);
            match channel.kind {
                ChannelKind::Text => channels.push(Channel {
                    id,
                    name,
                    look,
                    muted: channel.muted,
                }),
                ChannelKind::Voice => rooms.push(Room { id, name, look }),
                // The album is told about on its own.
                ChannelKind::Stories => {}
            }
        }
        let roles = core.roles().await?;
        let computers = core.computers().await?.into_iter();
        let computers = computers.map(|computer| Computer {
            device: computer.device,
            name: computer.name,
            added_ms: computer.added_ms,
            is_this: computer.is_this,
            is_online: computer.is_online,
        });
        Ok(Group {
            name: core.group_name().await?,
            me: core.user(),
            channels,
            rooms,
            people,
            gone: household::gone(core).await?,
            standing: self.standing(core).await?,
            can: core.rights().await?,
            roles: roles.own,
            everyone: roles.everyone,
            founder: roles.founder,
            computers: computers.collect(),
        })
    }

    async fn avatar(&mut self, core: &Core, hash: BlobHash) -> Result<Option<Avatar>, CoreError> {
        if !self.avatars.contains_key(&hash)
            && let Some(data) = core.picture(hash).await?
        {
            self.avatars.insert(hash, data.into());
        }
        let data = self.avatars.get(&hash).cloned();
        Ok(data.map(|data| Avatar { hash, data }))
    }
}
