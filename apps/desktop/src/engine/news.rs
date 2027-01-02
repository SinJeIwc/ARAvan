//! What has happened in the group, and what of it a person should hear about.

use std::collections::{HashMap, HashSet};

use aravan_core::unread::names;
use aravan_core::view::{self, Message as Said};
use aravan_core::{Core, CoreError, CoreEvent};
use aravan_protocol::{ChannelId, EventId, UserId};
use aravan_ui::link::{Message, Reaction, Reply, Unread, Update};
use aravan_words::{explain, trouble};
use tokio::sync::broadcast::{self, error::RecvError};

use super::{Notice, State, Subject, Worker, files};

/// How many events to handle at once: after a month away there are thousands,
/// and the window needs only the outcome.
const BATCH: usize = 500;

impl Worker {
    pub(super) async fn react(&mut self, first: Result<CoreEvent, RecvError>) {
        let Some(core) = self.core() else {
            return;
        };
        let mut next = Some(first);
        let mut said = vec![];
        let (mut people, mut presence, mut everything) = (false, false, false);
        let (mut viewers, mut album) = (false, false);
        let (mut files, mut all_files) = (HashSet::new(), false);
        for _ in 0..BATCH {
            let Some(event) = next else { break };
            match event {
                Ok(CoreEvent::Message(id)) => remember(&mut said, id, true),
                Ok(CoreEvent::MessageChanged(id)) => remember(&mut said, id, false),
                Ok(CoreEvent::GroupChanged) => everything = true,
                Ok(CoreEvent::PeerConnected(friend)) => {
                    self.refused_by.remove(&friend);
                    people = true;
                }
                Ok(CoreEvent::PeerDisconnected(_)) => people = true,
                Ok(CoreEvent::NotWelcome(friend)) => {
                    self.refused_by.insert(friend);
                    people = true;
                }
                Ok(CoreEvent::Presence) => presence = true,
                Ok(CoreEvent::Viewers) => viewers = true,
                Ok(CoreEvent::File(file)) => {
                    files.insert(file);
                }
                Ok(CoreEvent::Files) => all_files = true,
                Ok(CoreEvent::Album) => {
                    self.gallery.hear();
                    album = true;
                }
                Ok(CoreEvent::RoomTakenOver) => self.tell(Update::RoomTakenOver),
                Ok(CoreEvent::Failed(e)) => {
                    let why = trouble(&CoreEvent::Failed(e), "").unwrap_or_default();
                    drop(core);
                    self.leave().await;
                    self.state = State::Broken(why);
                    return self.tell_everything().await;
                }
                Ok(event @ CoreEvent::SoundTrouble(_)) => {
                    // The person would wait for nothing.
                    self.end_trial(core.clone());
                    self.warn(&core, &event).await;
                }
                Ok(event) => self.warn(&core, &event).await,
                Err(RecvError::Lagged(_)) => everything = true,
                Err(RecvError::Closed) => return,
            }
            let events = self.events.as_mut();
            next = events.and_then(|events| match events.try_recv() {
                Ok(event) => Some(Ok(event)),
                Err(broadcast::error::TryRecvError::Lagged(n)) => Some(Err(RecvError::Lagged(n))),
                Err(_) => None,
            });
        }
        if people || everything {
            self.tell_group().await;
        }
        if everything {
            self.tell(Update::Stale);
            self.gallery.hear();
        }
        // The window shows the whole channel anew.
        let is_shown_anew = everything || album && self.seen == self.gallery.channel;
        if let Err(e) = self.spread(&core, said, is_shown_anew).await {
            self.tell(Update::Trouble(explain(&e)));
        }
        if (!files.is_empty() || all_files || everything)
            && let Err(e) = self.put_away(&core).await
        {
            self.tell(Update::Trouble(explain(&e)));
        }
        let seats = presence || people || everything;
        if seats && let Err(e) = self.tell_voice(&core).await {
            self.tell(Update::Trouble(explain(&e)));
        }
        if self.window.is_none() {
            return;
        }
        // Whoever has just written is not writing any more.
        if seats {
            self.tell_who_types(&core).await;
        }
        if (viewers || everything)
            && let Err(e) = self.tell_viewers(&core).await
        {
            self.tell(Update::Trouble(explain(&e)));
        }
        // After the messages, or the window would not know what they are.
        let mut told = self.files_moved(&core, files).await;
        if all_files || everything {
            told = told.and(self.look_at_files(&core).await);
        }
        if let Err(e) = told {
            self.tell(Update::Trouble(explain(&e)));
        }
    }

    /// The history on the disk may be ahead of the events, so what is news and
    /// what has been seen follows from the events alone.
    async fn spread(
        &mut self,
        core: &Core,
        said: Vec<Heard>,
        is_shown_anew: bool,
    ) -> Result<(), CoreError> {
        let mut news: HashMap<ChannelId, News> = HashMap::new();
        let (seen, mut last_seen) = (self.read_at_once(core).await?, None);
        // The channel whose pinned messages are not what the window was told.
        let mut repinned = None;
        let channels = match said.is_empty() {
            true => vec![],
            false => core.channels().await?,
        };
        for Heard { id, is_new } in said {
            let Some((channel, message)) = core.message(id).await? else {
                continue;
            };
            if self.window.is_some() {
                if let Some((place, known)) = &self.pinned
                    && *place == channel
                    && message.pinned != known.contains(&id)
                {
                    repinned = Some(channel);
                }
                self.tell_files_of(core, std::slice::from_ref(&message));
                let message = shown(core, &self.people, message.clone()).await?;
                self.tell(Update::Message {
                    channel,
                    message,
                    new: is_new,
                });
            }
            if !is_new {
                continue;
            }
            if seen == Some(channel) {
                last_seen = Some(id);
                continue;
            }
            // The core has the same rule for its own notices.
            let called = message.mentions.contains(&core.user());
            let is_muted = channels.iter().any(|c| c.id == channel && c.muted);
            if message.author == core.user() || message.text.is_none() || is_muted && !called {
                continue;
            }
            let new = News {
                last: message,
                count: 1,
                called,
            };
            match news.remove(&channel) {
                None => news.insert(channel, new),
                Some(known) => news.insert(channel, known.and(new)),
            };
        }
        if let Some(channel) = repinned {
            self.tell_pinned(core, channel).await?;
        }
        match (seen, last_seen) {
            (Some(channel), _) if is_shown_anew => core.mark_read(channel).await?,
            (_, Some(message)) => core.mark_read_up_to(message).await?,
            _ => {}
        }
        // Their other computer has the same messages and calls them.
        let may_call = self.attention.may_call(core);
        for (id, news) in news.into_iter().filter(|_| may_call) {
            let name = channels.iter().find(|channel| channel.id == id);
            let _ = self.notices.send(Notice {
                channel: id,
                channel_name: name.map(|channel| channel.name.clone()).unwrap_or_default(),
                author: name_of(core, news.last.author).await?,
                text: files::in_words(&news.last),
                count: news.count,
                called: news.called,
                about: Subject::Words,
            });
        }
        self.count_unread(core).await
    }

    pub(super) async fn count_unread(&mut self, core: &Core) -> Result<(), CoreError> {
        let unread = unread(core).await?;
        if unread != self.unread {
            self.unread = unread;
            self.tell(Update::Unread(self.unread.clone()));
        }
        Ok(())
    }

    async fn warn(&mut self, core: &Core, event: &CoreEvent) {
        let friend = match event {
            CoreEvent::Incompatible { user, .. }
            | CoreEvent::WrongClock { user, .. }
            | CoreEvent::LogForked { user, .. } => Some(*user),
            _ => None,
        };
        let name = match friend {
            Some(user) => name_of(core, user).await.unwrap_or_default(),
            None => String::new(),
        };
        let Some(text) = trouble(event, &name) else {
            return;
        };
        if friend.is_none() || self.warned.insert(text.clone()) {
            self.tell(Update::Trouble(text));
        }
    }
}

/// A message that the core has told about.
struct Heard {
    id: EventId,
    is_new: bool,
}

/// What to tell a person about one channel.
struct News {
    last: Said,
    count: usize,
    called: bool,
}

impl News {
    /// A call is worth more than whatever was said after it.
    fn and(self, other: News) -> News {
        let count = self.count + other.count;
        let called = self.called || other.called;
        let value = |news: &News| (news.called, news.last.at);
        let last = match value(&self) < value(&other) {
            true => other.last,
            false => self.last,
        };
        News {
            last,
            count,
            called,
        }
    }
}

/// Remembers every message once, even if it was changed right away.
fn remember(said: &mut Vec<Heard>, id: EventId, is_new: bool) {
    match said.iter_mut().find(|heard| heard.id == id) {
        Some(heard) => heard.is_new |= is_new,
        None => said.push(Heard { id, is_new }),
    }
}

pub(super) async fn unread(core: &Core) -> Result<HashMap<ChannelId, Unread>, CoreError> {
    let unread = core.unread().await?.into_iter();
    let told = unread.map(|(id, unread)| {
        let unread = Unread {
            messages: unread.messages,
            mentions: unread.mentions,
        };
        (id, unread)
    });
    Ok(told.collect())
}

pub(super) async fn name_of(core: &Core, user: UserId) -> Result<String, CoreError> {
    let people = core.people().await?;
    let person = people.into_iter().find(|person| person.user == user);
    Ok(person.map_or_else(|| aravan_core::view::short_id(&user), |person| person.name))
}

pub(super) async fn shown(
    core: &Core,
    people: &[view::Person],
    said: Said,
) -> Result<Message, CoreError> {
    let reply = match said.reply_to {
        None => None,
        Some(to) => {
            let found = core.message(to).await?.map(|(_, message)| message);
            Some(Reply {
                to,
                author: found.as_ref().map(|message| message.author),
                text: found.and_then(|message| {
                    let is_there = message.text.is_some();
                    is_there.then(|| files::in_words(&message))
                }),
            })
        }
    };
    let called = said.text.as_deref().map(|text| names(text, people));
    let mut called: Vec<_> = called.into_iter().flatten().map(|(at, _)| at).collect();
    // Two friends may have one name.
    called.dedup();
    let reactions = said.reactions.into_iter().map(|reaction| Reaction {
        emoji: reaction.emoji,
        by: reaction.by,
    });
    Ok(Message {
        id: said.id,
        author: said.author,
        at: said.at,
        text: said.text,
        edited: said.edited,
        reply,
        files: said.files.into_iter().map(files::told).collect(),
        reactions: reactions.collect(),
        names: called,
        to_me: said.mentions.contains(&core.user()),
        pinned: said.pinned,
    })
}
