//! What was written in a channel goes with it.

use super::*;
use aravan_protocol::{Attachment, BlobHash, Right, Rights, RoleCard, RoleId};

fn channel(name: &str) -> Body {
    let (name, kind) = (name.into(), ChannelKind::Text);
    Body::ChannelCreate { name, kind }
}

fn with_file(text: &str, name: &str) -> Body {
    let file = Attachment {
        hash: BlobHash([5; 32]),
        size: 10,
        name: name.into(),
        mime: "text/plain".into(),
        preview: None,
        pixels: None,
    };
    Body::MessageCreate {
        text: text.into(),
        reply_to: None,
        mentions: vec![],
        attachments: vec![file],
    }
}

#[test]
fn texts_go_with_the_channel() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("history.db")).unwrap();
    let (mut journal, anya) = founded(store);
    let write = |journal: &mut Journal, channel, body| {
        let written = journal.write(&anya, channel, body, NOW);
        written.unwrap()
    };
    let old = Some(ChannelId(write(&mut journal, None, channel("старое")).id));
    let other = Some(ChannelId(write(&mut journal, None, channel("новое")).id));
    let said = write(&mut journal, old, message("пароль от сейфа"));
    write(&mut journal, old, edit(&said, "другой пароль"));
    write(&mut journal, old, with_file("смотри", "тайный план.txt"));
    write(&mut journal, old, message(&"длинная тайна ".repeat(300)));
    let kept = write(&mut journal, other, message("сосед"));
    write(&mut journal, other, edit(&kept, "сосед дома"));
    let secrets = [
        "пароль от сейфа",
        "другой пароль",
        "тайный план",
        "длинная тайна",
        "сейфа",
        "другой",
    ];
    for secret in secrets {
        assert!(is_in_files(dir.path(), secret), "{secret}");
    }

    write(&mut journal, old, Body::ChannelDelete);
    for secret in secrets {
        assert!(!is_in_files(dir.path(), secret), "{secret}");
    }
    let found = journal.search("сосед", None, None, 10).unwrap();
    assert_eq!(found[0].1.text.as_deref(), Some("сосед дома"));
    assert_judged(&journal);
    // The search has to forget single messages as thoroughly as before.
    for n in 0..50 {
        write(&mut journal, other, message(&format!("прохожий {n}")));
    }
    let last = write(&mut journal, other, message("последняя тайна"));
    write(&mut journal, other, delete(&last));
    for secret in ["последняя тайна", "последняя"] {
        assert!(!is_in_files(dir.path(), secret), "{secret}");
    }
}

/// Somebody was writing there without a connection.
#[test]
fn message_that_comes_later_is_erased_too() {
    let (group, mut anya, mut borya, events) = two_member_group();
    let said = borya.emit(group, CHANNEL, message("раз"), 4_000);
    let edited = borya.emit(group, CHANNEL, edit(&said, "два"), 5_000);
    let after = borya.emit(group, CHANNEL, message("три"), 9_000);
    let elsewhere = borya.emit(
        group,
        Some(ChannelId(EventId([8; 32]))),
        message("четыре"),
        9_500,
    );
    let deleted = anya.emit(group, CHANNEL, Body::ChannelDelete, 6_000);
    let theirs = vec![
        said.clone(),
        edited.clone(),
        after.clone(),
        elsewhere.clone(),
    ];
    let erased = [&said, &edited, &after];
    for deletion_first in [true, false] {
        for one_by_one in [true, false] {
            let mut journal = watcher(group);
            give(&mut journal, &events);
            let mut order = [theirs.clone(), vec![deleted.clone()]];
            if deletion_first {
                order.reverse();
            }
            let size = if one_by_one { 1 } else { 10 };
            let mut last = Received::default();
            for part in order.concat().chunks(size) {
                last = give(&mut journal, part);
            }
            for event in erased {
                assert!(!has_text(&journal, event), "{event:?}");
            }
            assert!(has_text(&journal, &elsewhere));
            // The text must not go further from here.
            let passed_on = last.new.iter().filter(|e| e.id != elsewhere.id);
            let passed_on = passed_on.filter(|e| e.id != deleted.id);
            assert!(passed_on.into_iter().all(|e| e.raw.body.is_none()));
            assert_judged(&journal);
        }
    }
}

#[test]
fn refused_deletion_erases_nothing() {
    let (group, mut anya, mut borya, events) = two_member_group();
    let mut journal = watcher(group);
    give(&mut journal, &events);
    let said = anya.emit(group, CHANNEL, message("привет"), 4_000);
    let deleted = borya.emit(group, CHANNEL, Body::ChannelDelete, 6_000);
    give(&mut journal, &[said.clone(), deleted.clone()]);
    assert_eq!(status(&journal, &deleted), Some(Stored::Rejected));
    assert!(has_text(&journal, &said));
    // Borya was an admin at that time, but the news came late.
    let promoted = Body::MemberRole {
        user: borya.user.id(),
        role: Role::Admin,
        seen: borya.seen(),
        owner_sig: None,
    };
    let promoted = anya.emit(group, None, promoted, 5_000);
    give(&mut journal, &[promoted]);
    assert_eq!(status(&journal, &deleted), Some(Stored::Accepted));
    assert!(!has_text(&journal, &said));
}

/// Whoever comes later gets the logs without a hole, but not the texts.
#[test]
fn newcomer_does_not_get_the_texts_of_a_deleted_channel() {
    let (group, mut anya, mut borya, mut events) = two_member_group();
    let said = borya.emit(group, CHANNEL, message("раз"), 4_000);
    let edited = borya.emit(group, CHANNEL, edit(&said, "два"), 5_000);
    events.extend([said.clone(), edited.clone()]);
    events.push(anya.emit(group, CHANNEL, Body::ChannelDelete, 6_000));
    let (mut old, mut new) = (watcher(group), watcher(group));
    give(&mut old, &events);
    sync(&old, &mut new);
    assert_eq!(statuses(&new), statuses(&old));
    assert_eq!(new.have(), old.have());
    assert!(!has_text(&new, &said) && !has_text(&new, &edited));
}

fn may_drop(may: bool) -> RoleCard {
    RoleCard {
        name: "Проводник".into(),
        colour: 1,
        rights: Rights::default().with(Right::DropPlaces, may),
    }
}

/// Borya has deleted the channel when the right to do it was gone already. The
/// texts of the others stay, no matter how the news comes.
#[test]
fn deletion_without_the_right_erases_nothing_in_any_batch() {
    let (group, mut anya, mut borya, events) = two_member_group();
    let role = anya.emit(group, None, Body::RoleCreate(may_drop(true)), 3_000);
    let given = Body::MemberRole {
        user: borya.user.id(),
        role: Role::Own(RoleId(role.id)),
        seen: borya.seen(),
        owner_sig: None,
    };
    let given = anya.emit(group, None, given, 3_100);
    let said = anya.emit(group, CHANNEL, message("не потеряй"), 4_000);
    let edited = Body::RoleEdit {
        role: Some(RoleId(role.id)),
        card: may_drop(false),
    };
    let taken = anya.emit(group, None, edited, 5_000);
    let seen = Body::MemberSeen {
        user: borya.user.id(),
        seen: borya.seen(),
    };
    let seen = anya.emit(group, None, seen, 5_001);
    let deleted = borya.emit(group, CHANNEL, Body::ChannelDelete, 6_000);

    let before = [events, vec![role, given, said.clone()]].concat();
    let news = vec![taken, seen, deleted.clone()];
    let everything = [before.clone(), news.clone()].concat();
    let one_by_one = everything.iter().map(|event| vec![event.clone()]).collect();
    for batches in [one_by_one, vec![before, news], vec![everything]] {
        let mut journal = watcher(group);
        for batch in &batches {
            give(&mut journal, batch);
        }
        let batches = batches.len();
        assert_eq!(
            status(&journal, &deleted),
            Some(Stored::Rejected),
            "{batches}"
        );
        assert!(has_text(&journal, &said), "{batches}");
        assert_judged(&journal);
    }
}
