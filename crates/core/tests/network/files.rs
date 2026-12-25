//! Files from friends who do not have all of it, or say what is not true.

use std::collections::HashMap;
use std::path::Path;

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
    for message in [hello, SyncMsg::Have(member.journal.have().clone())] {
        let bytes = message.encode().unwrap();
        let len = (bytes.len() as u32).to_le_bytes();
        send.write_all(&[&len, &bytes[..]].concat()).await.unwrap();
    }
    // Dropping them would end the conversation.
    std::mem::forget((send, recv));
    connection
}

/// Three members who know about a message with this file. The first one is
/// running and has the files in `folder`.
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

#[tokio::test(flavor = "multi_thread")]
async fn two_friends_with_half_a_file_each_are_enough() {
    let film: Vec<u8> = (0..PIECE_BYTES * 4 - 9).map(|i| (i / 999) as u8).collect();
    let mut hasher = PieceHasher::default();
    hasher.update(&film);
    let pieces = hasher.finish();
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
