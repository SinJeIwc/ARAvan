//! A history that version 0.1.0 has written, with protocol 3. Whoever updates
//! must find everything where it was.
//!
//! Anya has founded the group. Borya, who is not an admin, has made a channel
//! and a room, and has moved to a new computer. Vera has become an admin and
//! has removed Gena, whose channel stays. A channel was deleted, an invite was
//! cancelled, and two of them are still open.

use super::*;
use crate::view::Message;
use aravan_protocol::{ChannelKind, Right, Rights, Role};

const WRITTEN_BY_0_1_0: &[u8] = include_bytes!("old/0.1.0.db");

struct Old {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
    /// The computer of Anya, whose history it is.
    own: DeviceId,
    /// When the last event was written.
    now_ms: u64,
}

impl Old {
    fn new() -> Old {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        std::fs::write(&path, WRITTEN_BY_0_1_0).unwrap();
        let all = events(&Store::open(&path).unwrap());
        let last = all.iter().map(|(event, _)| event.content.hlc.ms).max();
        Old {
            _dir: dir,
            path,
            own: all[0].0.content.device,
            now_ms: last.unwrap(),
        }
    }

    fn store(&self) -> Store {
        Store::open(&self.path).unwrap()
    }

    fn open(&self) -> Journal {
        let journal = Journal::open(self.store(), self.own, self.now_ms);
        journal.unwrap().unwrap()
    }
}

fn events(store: &Store) -> Vec<(VerifiedEvent, Stored)> {
    let mut all = vec![];
    store
        .for_each(|event, status| all.push((event, status)))
        .unwrap();
    all
}

fn said(journal: &Journal, channel: &str) -> Vec<Message> {
    let channels = journal.channels().unwrap();
    let channel = channels.iter().find(|c| c.name == channel).unwrap();
    journal.messages(&channel.id, None, 100).unwrap()
}

fn texts(journal: &Journal, channel: &str) -> Vec<Option<String>> {
    let messages = said(journal, channel).into_iter();
    messages.map(|message| message.text).collect()
}

#[test]
fn history_of_0_1_0_opens_whole() {
    let old = Old::new();
    let before = events(&old.store());
    let journal = old.open();

    let channels = journal.channels().unwrap();
    let channels: Vec<_> = channels.iter().map(|c| (&c.name[..], c.kind)).collect();
    let expected = [
        ("общий", ChannelKind::Text),
        ("кино", ChannelKind::Text),
        ("костёр", ChannelKind::Voice),
        ("от Гены", ChannelKind::Text),
    ];
    assert_eq!(channels, expected);

    let some = |text: &str| Some(text.to_string());
    let general = [
        some("Кто идёт в поход?"),
        None,
        some("Я с нового компьютера"),
    ];
    assert_eq!(texts(&journal, "общий"), general);
    let film = [some("Что смотрим вечером?"), None, some("Про горы и море")];
    assert_eq!(texts(&journal, "кино"), film);
    assert_eq!(texts(&journal, "от Гены"), [some("Я сделал канал")]);
    let film = said(&journal, "кино");
    assert_eq!(film[0].reactions[0].emoji, "👍");
    assert_eq!((film[2].edited, film[2].reply_to), (true, Some(film[0].id)));

    assert_eq!(journal.group_name().unwrap(), "Поход");
    let people = journal.people().unwrap();
    let people: Vec<_> = people.iter().map(|p| (&p.name[..], p.role)).collect();
    let expected = [
        ("Аня", Role::Admin),
        ("Вера", Role::Admin),
        ("Боря", Role::Member),
    ];
    assert_eq!(people, expected);
    assert_eq!(journal.open_invites(old.now_ms).len(), 2);

    let verdicts = |all: Vec<(VerifiedEvent, Stored)>| -> Vec<_> {
        let verdict = |(event, status): (VerifiedEvent, Stored)| (event.id, status);
        all.into_iter().map(verdict).collect()
    };
    assert_eq!(verdicts(events(journal.store())), verdicts(before));
}

/// There were no roles then, and everybody could make channels.
#[test]
fn old_group_stays_as_it_was() {
    let old = Old::new();
    let journal = old.open();
    let roles = journal.roles();
    assert_eq!(roles.everyone, Rights::OF_EVERYONE);
    assert_eq!(roles.own, []);
    let people = journal.people().unwrap();
    let user = |name| people.iter().find(|p| p.name == name).unwrap().user;
    assert_eq!(roles.founder, Some(user("Аня")));
    let borya = journal.timeline().rights(&user("Боря"));
    assert!(borya.has(Right::MakePlaces) && !borya.has(Right::DropPlaces));
    assert_eq!(journal.timeline().rights(&user("Вера")), Rights::ALL);
}

/// 0.1.0 has only stopped showing what was written in a deleted channel.
#[test]
fn old_history_is_cleaned_once() {
    let old = Old::new();
    let is_in_file = |text: &str| {
        let bytes = std::fs::read(&old.path).unwrap();
        let mut parts = bytes.windows(text.len());
        parts.any(|part| part == text.as_bytes())
    };
    let secrets = ["Секретный план побега", "План был отличный"];
    for secret in secrets {
        assert!(is_in_file(secret), "{secret}");
    }
    drop(old.open());
    for secret in secrets {
        assert!(!is_in_file(secret), "{secret}");
    }
    assert!(is_in_file("Кто идёт в поход?"));
}

/// There were no photos then, so there was no place for them either.
#[test]
fn history_of_0_1_0_gets_a_place_for_photos() {
    let schema = |store: &Store| -> Vec<Option<String>> {
        let sql = "SELECT sql FROM sqlite_schema ORDER BY name";
        let mut query = store.db.prepare(sql).unwrap();
        let rows = query.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    let old = Old::new();
    let updated = schema(&old.store());
    assert_eq!(updated, schema(&Store::open_in_memory().unwrap()));
    // The second time there is nothing to do.
    assert_eq!(schema(&old.store()), updated);
    assert_eq!(old.open().album(&UserId([1; 32])).unwrap(), None);
}
