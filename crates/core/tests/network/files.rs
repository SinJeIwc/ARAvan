//! Files from friends who do not have all of it, or say what is not true.

use std::collections::HashMap;
use std::path::Path;

use aravan_core::files::Automatic;
use iroh::endpoint::Connection;

use super::*;

/// Answers questions about files like a peer that has these pieces.
fn serve(connection: Connection, stock: Stock, hashes: Vec<u8>, pieces: HashMap<u64, Vec<u8>>) {
    let answer = move |question| match question {
        Ask::Picture(_) | Ask::Screen { .. } => vec![],
        Ask::Stock(_) => stock.encode(),
        Ask::Hashes(_) => hashes.clone(),
        Ask::Piece { number, .. } => pieces.get(&number).cloned().unwrap_or_default(),
    };
    tokio::spawn(async move {
        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
            let question = recv.read_to_end(100).await.unwrap();
            let answer = answer(Ask::decode(&question[4..]).unwrap());
            let len = (answer.len() as u32).to_le_bytes();
            let _ = send.write_all(&[&len, &answer[..]].concat()).await;
            let _ = send.finish();
        }
    });
}

/// Lets a member say hello by hand and stay connected.
async fn greet(to: &Node, member: &Member) -> Connection {
    let connection = raw_connection(to, &member.identity).await;
    let (mut send, recv) = connection.open_bi().await.unwrap();
    let hello = SyncMsg::Hello {
        version: PROTOCOL_VERSION,
        group: member.journal.group(),
        app: "x".into(),
        now_ms: now_ms(),
    };
    for message in [hello, have(member.journal.have().clone())] {
        let bytes = message.encode().unwrap();
        let len = (bytes.len() as u32).to_le_bytes();
        send.write_all(&[&len, &bytes[..]].concat()).await.unwrap();
    }
    // Dropping them would end the conversation.
    std::mem::forget((send, recv));
    connection
}

/// Three members who know about a message with this file. The first one is
/// running, wants to have it and keeps files in `folder`.
async fn group_with(file: Attachment, folder: &Path) -> (Node, Vec<Member>) {
    let mut members = group_of(3);
    let text = message("держи");
    let Body::MessageCreate { text, .. } = text else {
        unreachable!()
    };
    let body = Body::MessageCreate {
        text,
        reply_to: None,
        mentions: vec![],
        attachments: vec![file],
    };
    let mut first = members.remove(0);
    let (name, kind) = ("общий".into(), ChannelKind::Text);
    let channel = Body::ChannelCreate { name, kind };
    let mut write = |channel, body| {
        let journal = &mut first.journal;
        journal
            .write(&first.identity, channel, body, now_ms())
            .unwrap()
            .id
    };
    let channel = write(None, channel);
    write(Some(ChannelId(channel)), body);
    first.journal.set_automatic(Automatic::Small).unwrap();
    for member in &mut members {
        copy(&first.journal, &mut member.journal);
    }
    let config = NetConfig {
        patience: Duration::from_millis(500),
        ..config()
    };
    let node = Node::start(
        first.journal,
        first.identity,
        folder.into(),
        Arc::new(NoSound),
        Screens::none(),
        config,
    );
    (node.await.unwrap(), members)
}

fn attachment(hash: BlobHash, size: u64) -> Attachment {
    Attachment {
        hash,
        name: "кино.mp4".into(),
        size,
        mime: "video/mp4".into(),
        preview: None,
        pixels: None,
    }
}

fn whole_files(folder: &Path) -> Vec<Vec<u8>> {
    let Ok(folder) = std::fs::read_dir(folder) else {
        return vec![];
    };
    let paths = folder.map(|entry| entry.unwrap().path());
    let whole = paths.filter(|path| path.extension().is_none());
    whole.map(|path| std::fs::read(path).unwrap()).collect()
}

fn film_of(pieces: usize) -> (Vec<u8>, Pieces) {
    let bytes = 0..PIECE_BYTES * pieces - 9;
    let film: Vec<u8> = bytes.map(|i| (i / 999) as u8).collect();
    let mut hasher = PieceHasher::default();
    hasher.update(&film);
    (film, hasher.finish())
}

fn all_pieces(film: &[u8]) -> HashMap<u64, Vec<u8>> {
    let pieces = film.chunks(PIECE_BYTES).map(<[u8]>::to_vec);
    (0..).zip(pieces).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn two_friends_with_half_a_file_each_are_enough() {
    let (film, pieces) = film_of(4);
    let dir = tempfile::tempdir().unwrap();
    let file = attachment(pieces.file(), pieces.size());
    let (anya, friends) = group_with(file, dir.path()).await;
    let piece = |n: u64| {
        let pieces = film.chunks(PIECE_BYTES);
        pieces.into_iter().nth(n as usize).unwrap().to_vec()
    };
    let mut wrong = piece(0);
    wrong[7] ^= 1;
    // The disk of this one is damaged.
    let first = HashMap::from([(0, wrong), (2, piece(2)), (3, piece(3))]);
    let second = HashMap::from([(0, piece(0)), (1, piece(1))]);
    for (friend, pieces_there) in friends.iter().zip([first, second]) {
        let mut numbers: Vec<u64> = pieces_there.keys().copied().collect();
        numbers.sort();
        let stock = Stock::new(pieces.size(), numbers);
        let connection = greet(&anya, friend).await;
        serve(connection, stock, pieces.to_bytes(), pieces_there);
        let folder = || std::fs::read_dir(dir.path()).unwrap();
        eventually("a beginning", || async { folder().count() > 0 }).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    eventually("the whole film", || async {
        whole_files(dir.path()).contains(&film)
    })
    .await;
}

/// The message says ten bytes, so nobody can fill the disk with more.
#[tokio::test(flavor = "multi_thread")]
async fn file_larger_than_promised_is_not_taken() {
    let film = vec![7; PIECE_BYTES + 1];
    let mut hasher = PieceHasher::default();
    hasher.update(&film);
    let pieces = hasher.finish();
    let dir = tempfile::tempdir().unwrap();
    let file = attachment(pieces.file(), 10);
    let (anya, friends) = group_with(file, dir.path()).await;
    let there = film.chunks(PIECE_BYTES).map(<[u8]>::to_vec);
    let there: HashMap<_, _> = (0..).zip(there).collect();
    let stock = Stock::new(pieces.size(), 0..2);
    let connection = greet(&anya, &friends[0]).await;
    serve(connection.clone(), stock, pieces.to_bytes(), there);
    eventually("a conversation", || async { !anya.connected().is_empty() }).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// Another size would mean another last piece, and whoever says so cannot have
/// it.
#[tokio::test(flavor = "multi_thread")]
async fn friend_who_lies_about_the_size_is_in_nobodys_way() {
    let (film, pieces) = film_of(4);
    for size in [5, pieces.size() - 1] {
        let dir = tempfile::tempdir().unwrap();
        let file = attachment(pieces.file(), pieces.size());
        let (anya, friends) = group_with(file, dir.path()).await;
        let liar = greet(&anya, &friends[0]).await;
        let stock = Stock::new(size, 0..size.div_ceil(PIECE_BYTES as u64));
        serve(liar, stock, pieces.to_bytes(), all_pieces(&film));
        tokio::time::sleep(Duration::from_millis(500)).await;
        let honest = greet(&anya, &friends[1]).await;
        let stock = Stock::new(pieces.size(), 0..4);
        serve(honest, stock, pieces.to_bytes(), all_pieces(&film));
        eventually("the whole film", || async {
            whole_files(dir.path()).contains(&film)
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_has_come_survives_a_lie_about_the_size() {
    let (film, pieces) = film_of(4);
    let dir = tempfile::tempdir().unwrap();
    let file = attachment(pieces.file(), pieces.size());
    let (anya, friends) = group_with(file, dir.path()).await;
    let honest = greet(&anya, &friends[1]).await;
    let mut there = all_pieces(&film);
    there.remove(&1);
    let stock = Stock::new(pieces.size(), [0, 2, 3]);
    serve(honest.clone(), stock, pieces.to_bytes(), there);
    let has_come = || {
        let mut folder = std::fs::read_dir(dir.path()).ok()?;
        let part = folder.find_map(|entry| {
            let path = entry.unwrap().path();
            (path.extension()? == "part").then_some(path)
        });
        let part = std::fs::read(part?).ok()?;
        let mut good = part.chunks(PIECE_BYTES).zip(film.chunks(PIECE_BYTES));
        Some(good.by_ref().filter(|(come, piece)| come == piece).count())
    };
    eventually("three pieces", || async { has_come() == Some(3) }).await;
    honest.close(0u32.into(), b"");
    eventually("he is gone", || async { anya.connected().is_empty() }).await;
    let liar = greet(&anya, &friends[0]).await;
    serve(liar, Stock::new(5, 0..1), vec![], HashMap::new());
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(has_come(), Some(3));
}

/// Says that it has everything, but sends only these pieces. Of the others a
/// byte comes now and then.
fn trickle(connection: Connection, stock: Stock, hashes: Vec<u8>, there: HashMap<u64, Vec<u8>>) {
    tokio::spawn(async move {
        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
            let question = recv.read_to_end(100).await.unwrap();
            let answer = match Ask::decode(&question[4..]).unwrap() {
                Ask::Stock(_) => stock.encode(),
                Ask::Hashes(_) => hashes.clone(),
                Ask::Piece { number, .. } if there.contains_key(&number) => there[&number].clone(),
                Ask::Picture(_) | Ask::Piece { .. } | Ask::Screen { .. } => {
                    tokio::spawn(async move {
                        let len = (200 * 1024u32).to_le_bytes();
                        let _ = send.write_all(&len).await;
                        while send.write_all(&[1]).await.is_ok() {
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                    });
                    continue;
                }
            };
            let len = (answer.len() as u32).to_le_bytes();
            let _ = send.write_all(&[&len, &answer[..]].concat()).await;
            let _ = send.finish();
        }
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_friend_does_not_hold_up_a_fast_one() {
    for count in [1, 12] {
        let (film, pieces) = film_of(count);
        let dir = tempfile::tempdir().unwrap();
        let file = attachment(pieces.file(), pieces.size());
        let (anya, friends) = group_with(file, dir.path()).await;
        let stock = Stock::new(pieces.size(), 0..count as u64);
        let slow = greet(&anya, &friends[0]).await;
        let mut last = all_pieces(&film);
        last.retain(|number, _| *number > 0 && *number + 1 == pieces.count());
        trickle(slow, stock.clone(), pieces.to_bytes(), last);
        // It has been asked for everything that may be asked for.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let fast = greet(&anya, &friends[1]).await;
        serve(fast, stock, pieces.to_bytes(), all_pieces(&film));
        let start = Instant::now();
        eventually("the whole film", || async {
            whole_files(dir.path()).contains(&film)
        })
        .await;
        // We would give up waiting for the slow one after six seconds.
        assert!(start.elapsed() < Duration::from_secs(4));
    }
}

/// Borya has a new avatar. Two friends have it, and one of them is slow.
#[tokio::test(flavor = "multi_thread")]
async fn avatar_comes_from_whoever_is_faster() {
    let mut members = group_of(4);
    let picture = vec![3; 50_000];
    let hash = BlobHash::of(&picture);
    let profile = Body::ProfileUpdate {
        name: "Боря".into(),
        avatar: Some(hash),
    };
    let mut borya = members.pop().unwrap();
    let journal = &mut borya.journal;
    journal
        .write(&borya.identity, None, profile, now_ms())
        .unwrap();
    for member in &mut members {
        copy(&borya.journal, &mut member.journal);
    }
    let config = NetConfig {
        patience: Duration::from_millis(500),
        ..config()
    };
    let anya = members.remove(0).start_with(config).await;
    let slow = greet(&anya, &members[0]).await;
    trickle(slow, Stock::new(1, 0..1), vec![], HashMap::new());
    tokio::time::sleep(Duration::from_millis(300)).await;
    let fast = greet(&anya, &members[1]).await;
    tokio::spawn(async move {
        while let Ok((mut send, mut recv)) = fast.accept_bi().await {
            let _ = recv.read_to_end(100).await;
            let len = (picture.len() as u32).to_le_bytes();
            let _ = send.write_all(&[&len, &picture[..]].concat()).await;
            let _ = send.finish();
        }
    });
    eventually("the picture", || async {
        let find = anya.journal(move |journal| journal.picture(&hash).unwrap());
        find.await.unwrap().is_some()
    })
    .await;
}
