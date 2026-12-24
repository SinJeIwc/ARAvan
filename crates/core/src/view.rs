//! What a person sees: channels, people and messages.

use std::collections::HashMap;

use aravan_protocol::{
    BlobHash, Body, ChannelId, ChannelKind, EventId, Hlc, InviteId, OrderKey, Role, UserId,
    VerifiedEvent,
};
use rusqlite::params;

use crate::journal::{Journal, JournalError};
use crate::store::{RARE, Stored, pos};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Channel {
    pub id: ChannelId,
    pub name: String,
    pub kind: ChannelKind,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Person {
    pub user: UserId,
    /// Chosen by the person. Two people may have the same one.
    pub name: String,
    pub avatar: Option<BlobHash>,
    pub role: Role,
    pub suspended: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Message {
    pub id: EventId,
    pub author: UserId,
    pub at: Hlc,
    /// `None` if the message was deleted.
    pub text: Option<String>,
    pub edited: bool,
    pub reply_to: Option<EventId>,
}

/// An invite made on this computer that somebody can still come in with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OpenInvite {
    pub id: InviteId,
    pub issued_ms: u64,
    pub expires_ms: u64,
}

const ACCEPTED: i64 = Stored::Accepted as i64;

/// Longer than any position, so it comes after all of them.
const END: [u8; 45] = [0xFF; 45];

impl Journal {
    pub fn group_name(&self) -> Result<String, JournalError> {
        let created =
            format!("{RARE} AND kind = 'group.create' AND status = ?1 ORDER BY pos LIMIT 1");
        let found = self.store().select(&created, [ACCEPTED])?;
        Ok(match found.first().map(|(event, _)| event.body()) {
            Some(Ok(Body::GroupCreate { name, .. })) => clean_line(&name),
            _ => String::new(),
        })
    }

    /// Channels in the order they were created, without the deleted ones.
    pub fn channels(&self) -> Result<Vec<Channel>, JournalError> {
        let mut channels = vec![];
        let created = format!("{RARE} AND kind = 'channel.create' AND status = ?1 ORDER BY pos");
        for (event, _) in self.store().select(&created, [ACCEPTED])? {
            let id = ChannelId(event.id);
            let Ok(Body::ChannelCreate { mut name, kind }) = event.body() else {
                continue;
            };
            if self.last_about(&id, "channel.delete")?.is_some() {
                continue;
            }
            if let Some(Body::ChannelRename { name: newer }) =
                self.last_about(&id, "channel.rename")?
            {
                name = newer;
            }
            let name = clean_line(&name);
            channels.push(Channel { id, name, kind });
        }
        Ok(channels)
    }

    /// The last accepted event of this kind in a channel.
    fn last_about(&self, channel: &ChannelId, kind: &str) -> Result<Option<Body>, JournalError> {
        let rest = format!(
            "{RARE} AND channel = ?1 AND kind = ?2 AND status = ?3
             ORDER BY pos DESC LIMIT 1"
        );
        let found = self
            .store()
            .select(&rest, params![&channel.0.0[..], kind, ACCEPTED])?;
        Ok(found.first().and_then(|(event, _)| event.body().ok()))
    }

    /// The members of the group.
    pub fn people(&self) -> Result<Vec<Person>, JournalError> {
        let updated = format!("{RARE} AND kind = 'profile.update' AND status = ?1 ORDER BY pos");
        let mut profiles = HashMap::new();
        for (event, _) in self.store().select(&updated, [ACCEPTED])? {
            if let Ok(Body::ProfileUpdate { name, avatar }) = event.body() {
                profiles.insert(event.content.author, (clean_line(&name), avatar));
            }
        }
        let mut people = vec![];
        for (&user, member) in self.timeline().members() {
            let (name, avatar) = profiles.remove(&user).unwrap_or_default();
            people.push(Person {
                user,
                name: if name.is_empty() {
                    short_id(&user)
                } else {
                    name
                },
                avatar,
                role: member.role,
                suspended: member.suspended,
            });
        }
        Ok(people)
    }

    fn avatars(&self) -> Result<Vec<BlobHash>, JournalError> {
        let people = self.people()?.into_iter();
        Ok(people.filter_map(|person| person.avatar).collect())
    }

    pub fn picture(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, JournalError> {
        Ok(self.store().picture(hash)?)
    }

    /// Avatars that people have chosen and we have not got yet.
    pub fn missing_pictures(&self) -> Result<Vec<BlobHash>, JournalError> {
        let mut missing = vec![];
        for hash in self.avatars()? {
            if !self.store().has_picture(&hash)? && !missing.contains(&hash) {
                missing.push(hash);
            }
        }
        Ok(missing)
    }

    pub fn keep_picture(&self, data: &[u8]) -> Result<BlobHash, JournalError> {
        let hash = BlobHash::of(data);
        self.store().keep_picture(&hash, data)?;
        Ok(hash)
    }

    /// Avatars that nobody has any more are only a waste of space.
    pub fn forget_old_pictures(&self) -> Result<(), JournalError> {
        Ok(self.store().keep_only(&self.avatars()?)?)
    }

    /// From the oldest to the newest. Those that are over are forgotten.
    pub fn open_invites(&self, now_ms: u64) -> Result<Vec<OpenInvite>, JournalError> {
        let mut open = vec![];
        for (id, issued_ms, expires_ms) in self.store().invites()? {
            if now_ms > expires_ms || !self.timeline().is_invite_open(&id) {
                self.store().forget_invite(&id)?;
                continue;
            }
            open.push(OpenInvite {
                id,
                issued_ms,
                expires_ms,
            });
        }
        Ok(open)
    }

    /// Up to `limit` last messages of a channel, from old to new. For the page
    /// before that, pass the time and the id of the first one as `before`.
    pub fn messages(
        &self,
        channel: &ChannelId,
        before: Option<OrderKey>,
        limit: usize,
    ) -> Result<Vec<Message>, JournalError> {
        let rest = "WHERE channel = ?1 AND kind = 'message.create' AND status = ?2 AND pos < ?3
                    ORDER BY pos DESC LIMIT ?4";
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let found = self.store().select(
            rest,
            params![
                &channel.0.0[..],
                ACCEPTED,
                before.map_or(END.to_vec(), |key| pos(&key)),
                limit
            ],
        )?;
        let mut messages = vec![];
        for (event, _) in found.into_iter().rev() {
            messages.extend(self.shown(&event)?);
        }
        Ok(messages)
    }

    /// One message and the channel it is in.
    pub fn message(&self, id: &EventId) -> Result<Option<(ChannelId, Message)>, JournalError> {
        let Some((event, Stored::Accepted)) = self.store().event(id)? else {
            return Ok(None);
        };
        let shown = self.shown(&event)?;
        Ok(event.content.channel.zip(shown))
    }

    /// `None` if it is not a message at all.
    fn shown(&self, event: &VerifiedEvent) -> Result<Option<Message>, JournalError> {
        let (text, reply_to) = match event.body() {
            Ok(Body::MessageCreate { text, reply_to, .. }) => (Some(text), reply_to),
            Ok(Body::Erased) if event.content.kind == "message.create" => (None, None),
            _ => return Ok(None),
        };
        let edit = self.change_of(&event.id, "message.edit")?;
        let deleted = self.change_of(&event.id, "message.delete")?.is_some();
        let edited = edit.is_some();
        let text = match edit {
            Some(Body::MessageEdit { text, .. }) => Some(text),
            Some(_) => None,
            None => text,
        };
        Ok(Some(Message {
            id: event.id,
            author: event.content.author,
            at: event.content.hlc,
            text: text.filter(|_| !deleted).map(|text| clean(&text)),
            edited,
            reply_to,
        }))
    }

    /// How many messages of others have come to each channel since it was read.
    /// Channels without news are not here.
    pub fn unread(&self, me: &UserId) -> Result<HashMap<ChannelId, usize>, JournalError> {
        let mut unread = HashMap::new();
        for channel in self.channels()? {
            let count = self.store().unread(&channel.id, me)?;
            if count > 0 {
                unread.insert(channel.id, count);
            }
        }
        Ok(unread)
    }

    /// The person has seen everything in this channel.
    pub fn mark_read(&self, channel: &ChannelId) -> Result<(), JournalError> {
        Ok(self.store().mark_read(channel)?)
    }

    /// For someone who has just come: what was said before them is not news.
    pub fn mark_all_read(&self) -> Result<(), JournalError> {
        for channel in self.channels()? {
            self.mark_read(&channel.id)?;
        }
        Ok(())
    }

    /// The last accepted edit or deletion of a message.
    fn change_of(&self, message: &EventId, kind: &str) -> Result<Option<Body>, JournalError> {
        let rest = "WHERE target = ?1 AND kind = ?2 AND status = ?3 ORDER BY pos DESC LIMIT 1";
        let found = self
            .store()
            .select(rest, params![&message.0[..], kind, ACCEPTED])?;
        Ok(found.first().and_then(|(event, _)| event.body().ok()))
    }
}

/// How to call a person who has not chosen a name.
pub fn short_id(user: &UserId) -> String {
    user.0[..4].iter().map(|b| format!("{b:02x}")).collect()
}

/// Removes what can deceive the reader or the terminal: control characters and
/// the marks that change the direction of the text around them.
pub fn clean(text: &str) -> String {
    let deceives = |c: char| {
        c.is_control() && !matches!(c, '\n' | '\t')
            || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
    };
    text.chars().filter(|&c| !deceives(c)).collect()
}

/// The same for names, which take one line.
fn clean_line(text: &str) -> String {
    let words = clean(text);
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use aravan_protocol::testkit::{Actor, two_member_group};
    use aravan_protocol::{Body, DeviceId, VerifiedEvent};

    const NOW: u64 = 1_000_000;
    const CHANNEL: ChannelId = ChannelId(EventId([7; 32]));

    struct Chat {
        group: aravan_protocol::GroupId,
        anya: Actor,
        borya: Actor,
        journal: Journal,
        now: u64,
    }

    impl Chat {
        fn new() -> Chat {
            let (group, anya, borya, events) = two_member_group();
            let store = crate::store::Store::open_in_memory().unwrap();
            let journal = Journal::empty(store, group, DeviceId([0xEE; 32])).unwrap();
            let mut chat = Chat {
                group,
                anya,
                borya,
                journal,
                now: 10_000,
            };
            chat.give(&events);
            chat
        }

        fn give(&mut self, events: &[VerifiedEvent]) {
            let raws = events.iter().map(|e| e.raw.clone()).collect();
            self.journal.receive(raws, NOW).unwrap();
        }

        fn emit(&mut self, by_anya: bool, channel: Option<ChannelId>, body: Body) -> EventId {
            self.now += 10;
            let actor = if by_anya {
                &mut self.anya
            } else {
                &mut self.borya
            };
            let event = actor.emit(self.group, channel, body, self.now);
            self.give(std::slice::from_ref(&event));
            event.id
        }

        fn say(&mut self, by_anya: bool, text: &str) -> EventId {
            let body = Body::MessageCreate {
                text: text.into(),
                reply_to: None,
                mentions: vec![],
                attachments: vec![],
            };
            self.emit(by_anya, Some(CHANNEL), body)
        }

        fn texts(&self) -> Vec<Option<String>> {
            let messages = self.journal.messages(&CHANNEL, None, 100).unwrap();
            messages.into_iter().map(|m| m.text).collect()
        }
    }

    fn some(texts: &[&str]) -> Vec<Option<String>> {
        texts.iter().map(|t| Some(t.to_string())).collect()
    }

    #[test]
    fn messages_come_in_order_with_their_authors() {
        let mut chat = Chat::new();
        let question = chat.say(true, "как дела?");
        let body = Body::MessageCreate {
            text: "ок".into(),
            reply_to: Some(question),
            mentions: vec![],
            attachments: vec![],
        };
        chat.emit(false, Some(CHANNEL), body);
        let other = ChannelId(EventId([8; 32]));
        chat.emit(false, Some(other), Body::ChannelRename { name: "x".into() });
        let messages = chat.journal.messages(&CHANNEL, None, 100).unwrap();
        assert_eq!(chat.texts(), some(&["как дела?", "ок"]));
        assert_eq!(messages[0].id, question);
        assert_eq!(messages[0].author, chat.anya.user.id());
        assert_eq!(messages[1].author, chat.borya.user.id());
        assert_eq!(messages[1].reply_to, Some(question));
        assert!(!messages[0].edited);
        assert!(chat.journal.messages(&other, None, 100).unwrap().is_empty());
    }

    #[test]
    fn last_edit_wins() {
        let mut chat = Chat::new();
        let target = chat.say(false, "превет");
        let edit = |text: &str| Body::MessageEdit {
            target,
            text: text.into(),
        };
        let first = chat
            .borya
            .emit(chat.group, Some(CHANNEL), edit("привет"), 20_000);
        let second = chat
            .borya
            .emit(chat.group, Some(CHANNEL), edit("привет!"), 21_000);
        chat.give(&[first, second]);
        assert_eq!(chat.texts(), some(&["привет!"]));
        let messages = chat.journal.messages(&CHANNEL, None, 100).unwrap();
        assert!(messages[0].edited);
    }

    /// Someone may have the message without its text and without the reason.
    #[test]
    fn message_without_its_text_looks_deleted() {
        let mut chat = Chat::new();
        let body = Body::MessageCreate {
            text: "раз".into(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![],
        };
        let said = chat.borya.emit(chat.group, Some(CHANNEL), body, 20_000);
        let raw = aravan_protocol::SignedEvent {
            body: None,
            ..said.raw.clone()
        };
        chat.give(&[raw.verify().unwrap()]);
        let messages = chat.journal.messages(&CHANNEL, None, 10).unwrap();
        let shown: Vec<_> = messages.into_iter().map(|m| (m.id, m.text)).collect();
        assert_eq!(shown, [(said.id, None)]);
    }

    #[test]
    fn deletion_beats_a_later_edit() {
        let mut chat = Chat::new();
        let target = chat.say(false, "секрет");
        chat.emit(false, Some(CHANNEL), Body::MessageDelete { target });
        let text = "снова тут".into();
        chat.emit(false, Some(CHANNEL), Body::MessageEdit { target, text });
        assert_eq!(chat.texts(), [None]);
    }

    #[test]
    fn hidden_and_rejected_events_are_not_shown() {
        let mut chat = Chat::new();
        let target = chat.say(true, "моё");
        let text = "чужая правка".into();
        chat.emit(false, Some(CHANNEL), Body::MessageEdit { target, text });
        chat.emit(false, Some(CHANNEL), Body::ChannelDelete);
        let user = chat.borya.user.id();
        chat.emit(true, None, Body::MemberRemove { user });
        chat.say(false, "я ещё тут");
        assert_eq!(chat.texts(), some(&["моё"]));
    }

    #[test]
    fn renamed_and_deleted_channels() {
        let mut chat = Chat::new();
        let create = |name: &str| Body::ChannelCreate {
            name: name.into(),
            kind: ChannelKind::Text,
        };
        let games = ChannelId(chat.emit(true, None, create("игры")));
        let films = ChannelId(chat.emit(false, None, create("кино")));
        let voice = Body::ChannelCreate {
            name: "голос".into(),
            kind: ChannelKind::Voice,
        };
        let voice = ChannelId(chat.emit(true, None, voice));
        let name = "сериалы".into();
        chat.emit(false, Some(films), Body::ChannelRename { name });
        chat.emit(true, Some(games), Body::ChannelDelete);
        let channel = |id, name: &str, kind| Channel {
            id,
            name: name.into(),
            kind,
        };
        assert_eq!(
            chat.journal.channels().unwrap(),
            [
                channel(films, "сериалы", ChannelKind::Text),
                channel(voice, "голос", ChannelKind::Voice),
            ]
        );
    }

    #[test]
    fn paging_returns_each_message_once() {
        let mut chat = Chat::new();
        for i in 0..10 {
            chat.say(i % 2 == 0, &i.to_string());
        }
        let mut before = None;
        let mut pages: Vec<Vec<String>> = vec![];
        loop {
            let page = chat.journal.messages(&CHANNEL, before, 4).unwrap();
            let Some(first) = page.first() else { break };
            before = Some((first.at, first.id));
            pages.push(page.into_iter().filter_map(|m| m.text).collect());
        }
        let expected = [
            vec!["6", "7", "8", "9"],
            vec!["2", "3", "4", "5"],
            vec!["0", "1"],
        ];
        assert_eq!(pages, expected);
    }

    #[test]
    fn new_messages_are_unread_until_read() {
        let mut chat = Chat::new();
        let create = Body::ChannelCreate {
            name: "игры".into(),
            kind: ChannelKind::Text,
        };
        let games = ChannelId(chat.emit(true, None, create));
        let me = chat.anya.user.id();
        let unread = |chat: &Chat, channel| {
            let unread = chat.journal.unread(&me).unwrap();
            unread.get(&channel).copied().unwrap_or(0)
        };
        let body = |text: &str| Body::MessageCreate {
            text: text.into(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![],
        };
        let first = chat.emit(false, Some(games), body("раз"));
        chat.emit(false, Some(games), body("два"));
        chat.emit(true, Some(games), body("своё"));
        assert_eq!(unread(&chat, games), 2);
        chat.emit(false, Some(games), Body::MessageDelete { target: first });
        assert_eq!(unread(&chat, games), 1, "a deleted message is not news");

        chat.journal.mark_read(&games).unwrap();
        assert_eq!(unread(&chat, games), 0);
        chat.emit(false, Some(games), body("три"));
        assert_eq!(unread(&chat, games), 1);
    }

    /// Borya wrote it without a connection, while the others went on talking.
    #[test]
    fn message_that_comes_late_is_unread() {
        let mut chat = Chat::new();
        let name = "игры".into();
        let kind = ChannelKind::Text;
        let games = ChannelId(chat.emit(true, None, Body::ChannelCreate { name, kind }));
        let body = Body::MessageCreate {
            text: "пишу из поезда".into(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![],
        };
        let late = chat
            .borya
            .emit(chat.group, Some(games), body.clone(), chat.now + 1);
        chat.now += 1_000;
        chat.emit(true, Some(games), body);
        chat.journal.mark_read(&games).unwrap();
        chat.give(&[late]);
        let unread = chat.journal.unread(&chat.anya.user.id()).unwrap();
        assert_eq!(unread.get(&games), Some(&1));
    }

    #[test]
    fn message_is_found_with_its_edit() {
        let mut chat = Chat::new();
        let target = chat.say(false, "превет");
        let text = "привет".into();
        chat.emit(false, Some(CHANNEL), Body::MessageEdit { target, text });
        let (channel, message) = chat.journal.message(&target).unwrap().unwrap();
        assert_eq!(channel, CHANNEL);
        assert_eq!(message.text.as_deref(), Some("привет"));
        assert_eq!(chat.journal.message(&EventId([1; 32])).unwrap(), None);
    }

    #[test]
    fn latest_profile_name_is_used() {
        let mut chat = Chat::new();
        let profile = |name: &str| Body::ProfileUpdate {
            name: name.into(),
            avatar: None,
        };
        chat.emit(false, None, profile("Боря"));
        chat.emit(false, None, profile("Борис"));
        let people = chat.journal.people().unwrap();
        let person = |actor: &Actor| {
            let id = actor.user.id();
            people.iter().find(|p| p.user == id).unwrap()
        };
        assert_eq!(person(&chat.borya).name, "Борис");
        assert_eq!(person(&chat.borya).role, Role::Member);
        assert_eq!(person(&chat.anya).name, "8a88e3dd");
        assert_eq!(person(&chat.anya).role, Role::Admin);
        assert_eq!(people.len(), 2);

        chat.emit(false, None, profile("\u{202E}\u{7}"));
        let people = chat.journal.people().unwrap();
        let borya = people.iter().find(|p| p.role == Role::Member).unwrap();
        assert_eq!(borya.name, "8139770e", "a name must not be empty");
    }

    /// U+202E makes `fdp.exe` look like `exe.pdf`.
    #[test]
    fn direction_overrides_and_control_characters_are_removed() {
        let mut chat = Chat::new();
        chat.say(true, "a\u{202E}b\u{2066}c\u{1B}[31m\r\nстрока\t2 👨‍👩‍👧");
        assert_eq!(chat.texts(), some(&["abc[31m\nстрока\t2 👨‍👩‍👧"]));
        let name = "и\nм\u{202A}я".into();
        chat.emit(true, None, Body::ProfileUpdate { name, avatar: None });
        let people = chat.journal.people().unwrap();
        assert!(people.iter().any(|p| p.name == "и мя"));
    }
}
