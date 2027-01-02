//! What a person sees: channels, people and messages.

use std::collections::HashMap;

use aravan_protocol::{
    BlobHash, Body, ChannelId, ChannelKind, ChannelLook, DeviceId, EventId, Hlc, Look, OrderKey,
    Role, UserId, VerifiedEvent,
};
use rusqlite::params;

use crate::files::Attached;
use crate::journal::{Journal, JournalError};
use crate::store::{PINS_OF, RARE, Stored, pos};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Channel {
    pub id: ChannelId,
    pub name: String,
    pub kind: ChannelKind,
    pub look: ChannelLook,
    pub muted: bool,
}

/// A computer of a member that is not cut off.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KnownComputer {
    pub device: DeviceId,
    /// `None` until the computer has said it.
    pub name: Option<String>,
    pub added_ms: u64,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Person {
    pub user: UserId,
    /// Chosen by the person. Two people may have the same one.
    pub name: String,
    pub avatar: Option<BlobHash>,
    /// `None` until the person chooses something.
    pub look: Option<Look>,
    pub role: Role,
    pub suspended: bool,
}

/// What a person says about themselves.
#[derive(Default)]
struct Profile {
    name: String,
    avatar: Option<BlobHash>,
    look: Option<Look>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reaction {
    pub emoji: String,
    pub by: Vec<UserId>,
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
    pub files: Vec<Attached>,
    /// In the order they have appeared.
    pub reactions: Vec<Reaction>,
    /// Whom it is for. The author of the message it answers is here too.
    pub mentions: Vec<UserId>,
    /// It is held at the top of its channel for everybody.
    pub pinned: bool,
}

impl Message {
    fn react(&mut self, user: UserId, emoji: &str) {
        let emoji = clean_line(emoji);
        match self.reactions.iter_mut().find(|r| r.emoji == emoji) {
            Some(same) if same.by.contains(&user) => {}
            Some(same) => same.by.push(user),
            None if emoji.is_empty() => {}
            None => self.reactions.push(Reaction {
                emoji,
                by: vec![user],
            }),
        }
    }

    fn unreact(&mut self, user: UserId, emoji: &str) {
        let emoji = clean_line(emoji);
        for reaction in &mut self.reactions {
            if reaction.emoji == emoji {
                reaction.by.retain(|other| *other != user);
            }
        }
        self.reactions.retain(|reaction| !reaction.by.is_empty());
    }
}

/// An invite that somebody can still come in with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct OpenInvite {
    pub id: EventId,
    pub author: UserId,
    pub issued_ms: u64,
    pub expires_ms: u64,
}

/// Something that was decided about the group.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Decision {
    pub id: EventId,
    pub author: UserId,
    pub device: DeviceId,
    /// The place in the log of that computer: it can be cut off before this.
    pub seq: u64,
    pub at_ms: u64,
    pub what: Body,
    /// The names of those it is about.
    pub about: Vec<String>,
}

const ACCEPTED: i64 = Stored::Accepted as i64;

/// Longer than any position, so it comes after all of them.
pub(crate) const END: [u8; 45] = [0xFF; 45];

impl Journal {
    pub fn group_name(&self) -> Result<String, JournalError> {
        let called = format!(
            "{RARE} AND kind IN ('group.create', 'group.rename') AND status = ?1
             ORDER BY pos DESC"
        );
        let called = self.store().select(&called, [ACCEPTED])?.into_iter();
        let mut names = called.filter_map(|(event, _)| match event.body() {
            Ok(Body::GroupCreate { name, .. } | Body::GroupRename { name }) => {
                Some(clean_line(&name)).filter(|name| !name.is_empty())
            }
            _ => None,
        });
        Ok(names.next().unwrap_or_default())
    }

    /// Channels in the order they were created, without the deleted ones. The
    /// album is not here: see [`Journal::album`].
    pub fn channels(&self) -> Result<Vec<Channel>, JournalError> {
        self.places(|kind| kind != ChannelKind::Stories)
    }

    pub(crate) fn places(
        &self,
        is_wanted: impl Fn(ChannelKind) -> bool,
    ) -> Result<Vec<Channel>, JournalError> {
        let mut channels = vec![];
        let created = format!("{RARE} AND kind = 'channel.create' AND status = ?1 ORDER BY pos");
        for (event, _) in self.store().select(&created, [ACCEPTED])? {
            let id = ChannelId(event.id);
            let Ok(Body::ChannelCreate { mut name, kind }) = event.body() else {
                continue;
            };
            if !is_wanted(kind) || self.last_about(&id, "channel.delete")?.is_some() {
                continue;
            }
            if let Some(Body::ChannelRename { name: newer }) =
                self.last_about(&id, "channel.rename")?
            {
                name = newer;
            }
            let look = match self.last_about(&id, "channel.look")? {
                Some(Body::ChannelLook(look)) => look,
                _ => ChannelLook::default(),
            };
            channels.push(Channel {
                id,
                name: clean_line(&name),
                kind,
                look,
                muted: self.store().is_muted(&id)?,
            });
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
        let mut profiles = self.profiles()?;
        let roles = self.roles_of_members();
        let members = self.timeline().members().iter();
        let people = members.map(|(&user, member)| {
            let Profile { name, avatar, look } = profiles.remove(&user).unwrap_or_default();
            Person {
                user,
                name: or_id(name, &user),
                avatar,
                look,
                role: roles[&user],
                suspended: member.suspended,
            }
        });
        Ok(people.collect())
    }

    /// The names of the members and then of those who have left the group: what
    /// they decided still counts, and one may want to look at it.
    pub fn everyone(&self) -> Result<Vec<(UserId, String)>, JournalError> {
        let people = self.people()?.into_iter();
        let mut everyone: Vec<_> = people.map(|person| (person.user, person.name)).collect();
        let is_member = |user: &UserId| self.timeline().members().contains_key(user);
        let profiles = self.profiles()?.into_iter();
        let left = profiles.filter(|(user, _)| !is_member(user));
        let left = left.map(|(user, profile)| (user, or_id(profile.name, &user)));
        let mut left: Vec<_> = left.collect();
        left.sort();
        everyone.extend(left);
        Ok(everyone)
    }

    /// Also of those who are not in the group any more.
    fn profiles(&self) -> Result<HashMap<UserId, Profile>, JournalError> {
        let updated = format!(
            "{RARE} AND kind IN ('profile.update', 'profile.look') AND status = ?1 ORDER BY pos"
        );
        let mut profiles: HashMap<_, Profile> = HashMap::new();
        for (event, _) in self.store().select(&updated, [ACCEPTED])? {
            let profile = profiles.entry(event.content.author).or_default();
            match event.body() {
                Ok(Body::ProfileUpdate { name, avatar }) => {
                    (profile.name, profile.avatar) = (clean_line(&name), avatar);
                }
                Ok(Body::ProfileLook(look)) => {
                    let status = clean_line(&look.status);
                    profile.look = Some(Look { status, ..look });
                }
                _ => {}
            }
        }
        Ok(profiles)
    }

    pub fn computers(&self, user: &UserId) -> Result<Vec<KnownComputer>, JournalError> {
        let mut names = self.names_of_computers(user)?;
        let member = self.timeline().members().get(user);
        let devices = member.map(|member| &member.devices).into_iter().flatten();
        let active = devices.filter(|(_, last_valid_seq)| last_valid_seq.is_none());
        let computers = active.map(|(&device, _)| KnownComputer {
            device,
            name: names.remove(&device),
            added_ms: self.added_ms(user, &device).unwrap_or_default(),
        });
        Ok(computers.collect())
    }

    /// What the computers of this person say about themselves.
    pub(crate) fn names_of_computers(
        &self,
        user: &UserId,
    ) -> Result<HashMap<DeviceId, String>, JournalError> {
        let named = format!(
            "{RARE} AND kind = 'profile.device' AND status = ?1 AND author = ?2 ORDER BY pos"
        );
        let mut names = HashMap::new();
        for (event, _) in self
            .store()
            .select(&named, params![ACCEPTED, &user.0[..]])?
        {
            if let Ok(Body::ProfileDevice { name }) = event.body() {
                names.insert(event.content.device, clean_line(&name));
            }
        }
        names.retain(|_, name| !name.is_empty());
        Ok(names)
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

    /// See [`Core::decisions_of`](crate::Core::decisions_of).
    pub fn decisions_of(&self, author: &UserId) -> Result<Vec<Decision>, JournalError> {
        let profiles = self.profiles()?;
        let name = |user: &UserId| match profiles.get(user) {
            Some(profile) => or_id(profile.name.clone(), user),
            None => short_id(user),
        };
        let decisions = self.control_elsewhere(author).filter_map(|event| {
            let what = event.body().ok()?;
            let about: Vec<UserId> = match &what {
                Body::MemberAdd { user, .. }
                | Body::MemberRemove { user, .. }
                | Body::MemberRole { user, .. }
                | Body::MemberSuspend { user, .. }
                | Body::MemberSeen { user, .. }
                | Body::DeviceRevoke { user, .. } => vec![*user],
                Body::InviteSeen { invites } | Body::InviteClose { invites } => {
                    let doors = invites.iter().filter_map(|(_, door)| door.as_ref());
                    doors.filter_map(|door| self.guest_of(door)).collect()
                }
                _ => vec![],
            };
            Some(Decision {
                id: event.id,
                author: *author,
                about: about.iter().map(name).collect(),
                device: event.content.device,
                seq: event.content.seq,
                at_ms: event.content.hlc.ms,
                what,
            })
        });
        let mut decisions: Vec<_> = decisions
            .filter(|d| !matches!(d.what, Body::GroupCreate { .. } | Body::DeviceAdd { .. }))
            .collect();
        decisions.sort_by_key(|decision| (decision.at_ms, decision.device, decision.seq));
        Ok(decisions)
    }

    /// From the oldest to the newest.
    pub fn open_invites(&self, now_ms: u64) -> Vec<OpenInvite> {
        let timeline = self.timeline();
        let invites = timeline.invites().iter();
        let is_open = |id, expires_ms| now_ms <= expires_ms && timeline.check_invite(id).is_ok();
        let open = invites.filter(|(id, invite)| is_open(id, invite.expires_ms));
        let mut open: Vec<_> = open
            .map(|(id, invite)| OpenInvite {
                id: *id,
                author: invite.author,
                issued_ms: invite.issued_ms,
                expires_ms: invite.expires_ms,
            })
            .collect();
        open.sort_by_key(|invite| (invite.issued_ms, invite.id));
        open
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

    /// Up to `limit` messages of a channel that come after this one, from old
    /// to new.
    pub fn messages_after(
        &self,
        channel: &ChannelId,
        after: OrderKey,
        limit: usize,
    ) -> Result<Vec<Message>, JournalError> {
        let rest = "WHERE channel = ?1 AND kind = 'message.create' AND status = ?2 AND pos > ?3
                    ORDER BY pos LIMIT ?4";
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let found = self.store().select(
            rest,
            params![&channel.0.0[..], ACCEPTED, pos(&after), limit],
        )?;
        let mut messages = vec![];
        for (event, _) in found {
            messages.extend(self.shown(&event)?);
        }
        Ok(messages)
    }

    /// The messages that are pinned in a channel, in the order they were
    /// written. One that has not arrived yet is not among them.
    pub fn pinned(&self, channel: &ChannelId) -> Result<Vec<Message>, JournalError> {
        let said = format!("{PINS_OF} AND channel = ?1 AND status = ?2 ORDER BY pos");
        let said = self
            .store()
            .select(&said, params![&channel.0.0[..], ACCEPTED])?;
        let mut held: Vec<EventId> = vec![];
        for (event, _) in said {
            let Some(target) = event.content.target else {
                continue;
            };
            // The last word about a message is the only one that counts.
            held.retain(|pinned| *pinned != target);
            if event.content.kind == "message.pin" {
                held.push(target);
            }
        }
        let mut pinned = vec![];
        for id in held {
            if let Some((place, message)) = self.message(&id)?
                && place == *channel
            {
                pinned.push(message);
            }
        }
        pinned.sort_by_key(|message| (message.at, message.id));
        Ok(pinned)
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
    pub(crate) fn shown(&self, event: &VerifiedEvent) -> Result<Option<Message>, JournalError> {
        let (text, reply_to, mentions, files) = match event.body() {
            Ok(Body::MessageCreate {
                text,
                reply_to,
                mentions,
                attachments,
            }) => (Some(text), reply_to, mentions, attachments),
            Ok(Body::Erased) if event.content.kind == "message.create" => {
                (None, None, vec![], vec![])
            }
            _ => return Ok(None),
        };
        let mut message = Message {
            id: event.id,
            author: event.content.author,
            at: event.content.hlc,
            text: text.map(|text| clean(&text)),
            edited: false,
            reply_to,
            mentions,
            files: self.attached(files)?,
            reactions: vec![],
            pinned: false,
        };
        let changes = "WHERE target = ?1 AND status = ?2 ORDER BY pos";
        let changes = self
            .store()
            .select(changes, params![&event.id.0[..], ACCEPTED])?;
        let mut deleted = false;
        for (change, _) in changes {
            let author = change.content.author;
            match (change.content.kind.as_str(), change.body()) {
                ("message.delete", _) => deleted = true,
                ("message.edit", body) => {
                    message.edited = true;
                    message.text = match body {
                        Ok(Body::MessageEdit { text, .. }) => Some(clean(&text)),
                        _ => None,
                    };
                }
                // The body of a pin may be gone, and the kind says everything.
                ("message.pin", _) => message.pinned = true,
                ("message.unpin", _) => message.pinned = false,
                (_, Ok(Body::ReactionAdd { emoji, .. })) => message.react(author, &emoji),
                (_, Ok(Body::ReactionRemove { emoji, .. })) => message.unreact(author, &emoji),
                _ => {}
            }
        }
        if deleted {
            message.text = None;
            message.files.clear();
            message.reactions.clear();
        }
        Ok(Some(message))
    }
}

/// How to call a person who has not chosen a name.
pub fn short_id(user: &UserId) -> String {
    user.0[..4].iter().map(|b| format!("{b:02x}")).collect()
}

fn or_id(name: String, user: &UserId) -> String {
    match name.is_empty() {
        true => short_id(user),
        false => name,
    }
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
pub fn clean_line(text: &str) -> String {
    let words = clean(text);
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use crate::testchat::{CHANNEL, Chat, NOW, message};
    use aravan_protocol::testkit::{Actor, two_member_group};
    use aravan_protocol::{GroupId, RoleCard, SignedEvent};
    use proptest::prelude::*;

    fn some(texts: &[&str]) -> Vec<Option<String>> {
        texts.iter().map(|t| Some(t.to_string())).collect()
    }

    /// The texts of the pinned messages of the channel, from old to new.
    fn pinned(journal: &Journal) -> Vec<Option<String>> {
        let pinned = journal.pinned(&CHANNEL).unwrap();
        pinned.into_iter().map(|message| message.text).collect()
    }

    /// Whoever pins has no say about the message, so any friend may.
    #[test]
    fn last_word_about_a_message_decides_whether_it_is_pinned() {
        let mut chat = Chat::new();
        let first = chat.say(true, "раз");
        let second = chat.say(false, "два");
        let pin = |target| Body::MessagePin { target };
        let unpin = |target| Body::MessageUnpin { target };
        assert!(pinned(&chat.journal).is_empty());
        // Nobody has pinned it, and nothing happens.
        chat.emit(true, Some(CHANNEL), unpin(second));
        assert!(pinned(&chat.journal).is_empty());
        chat.emit(false, Some(CHANNEL), pin(second));
        chat.emit(true, Some(CHANNEL), pin(first));
        // Twice is the same as once.
        chat.emit(true, Some(CHANNEL), pin(first));
        assert_eq!(pinned(&chat.journal), some(&["раз", "два"]));
        let (_, message) = chat.journal.message(&first).unwrap().unwrap();
        assert!(message.pinned);
        chat.emit(false, Some(CHANNEL), unpin(first));
        assert_eq!(pinned(&chat.journal), some(&["два"]));
        assert!(!chat.journal.message(&first).unwrap().unwrap().1.pinned);
        // A deleted message stays pinned, there is only nothing left in it.
        chat.emit(false, Some(CHANNEL), Body::MessageDelete { target: second });
        assert_eq!(pinned(&chat.journal), [None]);
    }

    /// Pinning is not about a message of ours, so it may come before it.
    #[test]
    fn message_that_is_not_here_yet_can_be_pinned_already() {
        let mut chat = Chat::new();
        let said = chat
            .borya
            .emit(chat.group, Some(CHANNEL), message("раз"), 20_000);
        let pin = Body::MessagePin { target: said.id };
        chat.emit(true, Some(CHANNEL), pin);
        assert!(pinned(&chat.journal).is_empty());
        chat.give(std::slice::from_ref(&said));
        assert_eq!(pinned(&chat.journal), some(&["раз"]));
    }

    fn fresh(group: GroupId) -> Journal {
        let store = Store::open_in_memory().unwrap();
        Journal::empty(store, group, DeviceId([0xEE; 32])).unwrap()
    }

    /// Two messages, and everything that was said about pinning them. The last
    /// word is «pin» about the first one and «unpin» about the second.
    fn pinning_group() -> (GroupId, Vec<VerifiedEvent>) {
        let (group, mut anya, mut borya, mut all) = two_member_group();
        let first = anya.emit(group, Some(CHANNEL), message("раз"), 20_000);
        let second = borya.emit(group, Some(CHANNEL), message("два"), 21_000);
        let (one, two) = (first.id, second.id);
        all.extend([first, second]);
        for (by_anya, pins, target, now) in [
            (false, true, one, 22_000),
            (true, true, two, 23_000),
            (true, false, one, 24_000),
            (false, false, two, 25_000),
            (true, true, one, 26_000),
        ] {
            let body = match pins {
                true => Body::MessagePin { target },
                false => Body::MessageUnpin { target },
            };
            let actor: &mut Actor = match by_anya {
                true => &mut anya,
                false => &mut borya,
            };
            all.push(actor.emit(group, Some(CHANNEL), body, now));
        }
        (group, all)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]
        /// Events come as they please, in any order and more than once. The
        /// messages that are pinned in the end have to be the same for everyone.
        #[test]
        fn pinning_converges_in_any_delivery_order(
            order in Just((0..pinning_group().1.len()).collect::<Vec<_>>()).prop_shuffle(),
        ) {
            let (group, all) = pinning_group();
            let mut in_order = fresh(group);
            let raws: Vec<SignedEvent> = all.iter().map(|e| e.raw.clone()).collect();
            in_order.receive(raws.clone(), NOW).unwrap();

            let shuffled: Vec<SignedEvent> = order.iter().map(|&i| raws[i].clone()).collect();
            let mut journal = fresh(group);
            // An event after a gap is dropped, so the same batch comes again
            // until nothing is missing.
            for _ in 0..shuffled.len() {
                journal.receive(shuffled.clone(), NOW).unwrap();
            }
            prop_assert_eq!(journal.have(), in_order.have());
            prop_assert_eq!(pinned(&journal), pinned(&in_order));
            prop_assert_eq!(pinned(&journal).len(), 1);
        }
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
        let (user, seen) = (chat.borya.user.id(), chat.borya.seen());
        let removed = Body::MemberRemove {
            user,
            seen,
            owner_sig: None,
        };
        chat.emit(true, None, removed);
        chat.say(false, "я ещё тут");
        assert_eq!(chat.texts(), some(&["моё"]));
    }

    #[test]
    fn group_is_called_what_it_was_called_last() {
        let mut chat = Chat::new();
        let first = chat.journal.group_name().unwrap();
        let called = |name: &str| Body::GroupRename { name: name.into() };
        chat.emit(false, None, called("Чужая"));
        assert_eq!(chat.journal.group_name().unwrap(), first);
        chat.emit(true, None, called("Поход"));
        chat.emit(true, None, called(" Поход \n на Алай "));
        assert_eq!(chat.journal.group_name().unwrap(), "Поход на Алай");
    }

    /// A program of a friend may have written nothing readable, or a friend with
    /// protocol 4.0 has passed it on without its body.
    #[test]
    fn name_that_cannot_be_read_does_not_count() {
        let mut chat = Chat::new();
        let called = |name: &str| Body::GroupRename { name: name.into() };
        chat.emit(true, None, called("Поход"));
        chat.emit(true, None, called(" \u{202E}"));
        let lost = chat.anya.emit(chat.group, None, called("Горы"), 90_000);
        let raw = aravan_protocol::SignedEvent {
            body: None,
            ..lost.raw.clone()
        };
        chat.give(&[raw.verify().unwrap()]);
        assert_eq!(chat.journal.group_name().unwrap(), "Поход");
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
            look: ChannelLook::default(),
            muted: false,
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
    fn last_look_wins_and_the_name_stays() {
        let mut chat = Chat::new();
        let create = Body::ChannelCreate {
            name: "игры".into(),
            kind: ChannelKind::Text,
        };
        let games = ChannelId(chat.emit(true, None, create));
        let look = |icon| ChannelLook {
            icon,
            // A number that this version does not know.
            colour: 200,
            place: 1,
        };
        let shown = |chat: &Chat| {
            let channel = chat.journal.channels().unwrap().remove(0);
            (channel.name, channel.look)
        };
        for icon in [3, 7] {
            chat.emit(false, Some(games), Body::ChannelLook(look(icon)));
            assert_eq!(shown(&chat), ("игры".into(), look(icon)));
        }
        let name = "кино".into();
        chat.emit(true, Some(games), Body::ChannelRename { name });
        assert_eq!(shown(&chat), ("кино".into(), look(7)));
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
    fn messages_after_a_message() {
        let mut chat = Chat::new();
        for i in 0..5 {
            chat.say(i % 2 == 0, &i.to_string());
        }
        let page = chat.journal.messages(&CHANNEL, None, 5).unwrap();
        let after = |n: usize, limit| -> Vec<_> {
            let key = (page[n].at, page[n].id);
            let after = chat.journal.messages_after(&CHANNEL, key, limit).unwrap();
            after.into_iter().filter_map(|m| m.text).collect()
        };
        assert_eq!(after(1, 2), ["2", "3"]);
        assert_eq!(after(1, 9), ["2", "3", "4"]);
        assert!(after(4, 9).is_empty());
    }

    #[test]
    fn reactions_are_counted_by_people() {
        let mut chat = Chat::new();
        let target = chat.say(true, "смотрите");
        let add = |emoji: &str| Body::ReactionAdd {
            target,
            emoji: emoji.into(),
        };
        let remove = |emoji: &str| Body::ReactionRemove {
            target,
            emoji: emoji.into(),
        };
        let shown = |chat: &Chat| {
            let (_, message) = chat.journal.message(&target).unwrap().unwrap();
            let reactions = message.reactions.into_iter();
            reactions.map(|r| (r.emoji, r.by)).collect::<Vec<_>>()
        };
        let (anya, borya) = (chat.anya.user.id(), chat.borya.user.id());
        for (by_anya, body) in [
            (false, add("🔥")),
            (false, add("🔥")),
            (true, add("👍")),
            (true, add("🔥")),
            (true, remove("👀")),
            (true, add("\u{202E}\n")),
        ] {
            chat.emit(by_anya, Some(CHANNEL), body);
        }
        let expected = [
            ("🔥".to_string(), vec![borya, anya]),
            ("👍".to_string(), vec![anya]),
        ];
        assert_eq!(shown(&chat), expected);
        chat.emit(false, Some(CHANNEL), remove("🔥"));
        chat.emit(true, Some(CHANNEL), remove("👍"));
        assert_eq!(shown(&chat), [("🔥".to_string(), vec![anya])]);
        chat.emit(false, Some(CHANNEL), add("🔥"));
        assert_eq!(shown(&chat), [("🔥".to_string(), vec![anya, borya])]);
        chat.emit(true, Some(CHANNEL), Body::MessageDelete { target });
        assert_eq!(shown(&chat), []);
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

    #[test]
    fn last_look_counts() {
        let mut chat = Chat::new();
        let look = |frame, status: &str| {
            Body::ProfileLook(Look {
                frame,
                status: status.into(),
                ..Look::default()
            })
        };
        let name = "Боря".into();
        chat.emit(false, None, look(1, "сплю"));
        chat.emit(false, None, Body::ProfileUpdate { name, avatar: None });
        chat.emit(false, None, look(700, "в \u{202E}пути\n"));
        let people = chat.journal.people().unwrap();
        let person = |actor: &Actor| {
            let id = actor.user.id();
            people.iter().find(|p| p.user == id).unwrap()
        };
        let borya = person(&chat.borya);
        let look = borya.look.as_ref().unwrap();
        assert_eq!((look.frame, look.status.as_str()), (700, "в пути"));
        assert_eq!(borya.name, "Боря");
        assert_eq!(person(&chat.anya).look, None);
    }

    #[test]
    fn those_who_have_left_still_have_a_name() {
        let mut chat = Chat::new();
        let (name, avatar) = ("Боря".to_string(), None);
        chat.emit(false, None, Body::ProfileUpdate { name, avatar });
        let (anya, borya) = (chat.anya.user.id(), chat.borya.user.id());
        let everyone = [(anya, "8a88e3dd".into()), (borya, "Боря".into())];
        let mut names = chat.journal.everyone().unwrap();
        names.sort_by_key(|(user, _)| *user != anya);
        assert_eq!(names, everyone);
        let removal = Body::MemberRemove {
            user: borya,
            seen: chat.borya.seen(),
            owner_sig: None,
        };
        chat.emit(true, None, removal);
        assert_eq!(chat.journal.people().unwrap().len(), 1);
        assert_eq!(chat.journal.everyone().unwrap(), everyone);
    }

    #[test]
    fn decisions_name_everybody_they_are_about() {
        let mut chat = Chat::new();
        let (anya, user) = (chat.anya.user.id(), chat.borya.user.id());
        let (name, avatar) = ("Боря".to_string(), None);
        chat.emit(false, None, Body::ProfileUpdate { name, avatar });
        let seen = chat.borya.seen();
        chat.emit(true, None, Body::MemberSeen { user, seen });
        let card = RoleCard {
            name: "\u{202E}Помощник\n".into(),
            ..RoleCard::default()
        };
        chat.emit(true, None, Body::RoleCreate(card));
        let decisions = chat.journal.decisions_of(&anya).unwrap();
        let about: Vec<_> = decisions.iter().map(|d| d.about.join(", ")).collect();
        assert_eq!(about[about.len() - 2..], ["Боря", ""]);
        assert_eq!(chat.journal.roles().own[0].1.name, "Помощник");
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
