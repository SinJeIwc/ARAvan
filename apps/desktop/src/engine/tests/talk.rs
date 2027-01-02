//! What friends do in a channel besides writing.

use aravan_ui::link::{Part, Unread};

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn reaction_changes_the_message_and_is_no_news() {
    let home = Home::new();
    let (mut program, mut link, borya, channel) = two_friends(&home).await;
    let id = borya.send(channel, "едем, @Аня?", None).await.unwrap();
    let first = message(&mut link).await;
    assert!(first.to_me && first.text.unwrap()[first.names[0].clone()] == *"@Аня");
    assert_eq!(notice(&mut program).await.count, 1);
    borya.react(id, "🔥", true).await.unwrap();
    let fire = || String::from("🔥");
    order(
        &link,
        Command::React {
            message: id,
            emoji: fire(),
            put: true,
        },
    );
    let by = loop {
        let changed = hear(&mut link, |update| match update {
            Update::Message { message, new, .. } => Some((message, new)),
            _ => None,
        });
        let (message, new) = changed.await;
        assert!(!new);
        assert_eq!(message.reactions[0].emoji, "🔥");
        if message.reactions[0].by.len() == 2 {
            break message.reactions[0].by.clone();
        }
    };
    assert!(by.contains(&borya.user()));
    order(
        &link,
        Command::React {
            message: id,
            emoji: fire(),
            put: false,
        },
    );
    while message(&mut link).await.reactions[0].by.len() == 2 {}
    borya.send(channel, "конец", None).await.unwrap();
    let news = notice(&mut program).await;
    assert_eq!((&*news.text, news.count), ("конец", 1));
}

/// The texts of what is held at the top of the channel.
async fn pinned(link: &mut Link) -> Vec<String> {
    hear(link, |update| match update {
        Update::Pinned { messages, .. } => {
            Some(messages.into_iter().filter_map(|said| said.text).collect())
        }
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn pinned_messages_are_told_to_the_window() {
    let home = Home::new();
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let id = borya
        .send(channel, "в субботу в шесть", None)
        .await
        .unwrap();
    assert!(!message(&mut link).await.pinned);
    // The channel is opened, and nothing is held at its top yet.
    order(&link, Command::Load { channel, count: 1 });
    assert!(pinned(&mut link).await.is_empty());

    let pin = |pinned| Command::Pin {
        message: id,
        pinned,
    };
    order(&link, pin(true));
    assert!(message(&mut link).await.pinned);
    assert_eq!(pinned(&mut link).await, ["в субботу в шесть"]);

    // A friend lets it go, and the window hears about it as well.
    borya.pin(id, false).await.unwrap();
    while message(&mut link).await.pinned {}
    assert!(pinned(&mut link).await.is_empty());
}

fn quiet(link: &Link, channel: ChannelId, muted: bool) {
    order(link, Command::Mute { channel, muted });
}

async fn counted(link: &mut Link, channel: ChannelId) -> Unread {
    hear(link, |update| match update {
        Update::Unread(unread) => Some(unread.get(&channel).copied().unwrap_or_default()),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn muted_channel_is_silent_unless_called() {
    let home = Home::new();
    let (mut program, mut link, borya, channel) = two_friends(&home).await;
    quiet(&link, channel, true);
    assert!(group(&mut link).await.channels[0].muted);
    borya.send(channel, "ску-у-чно", None).await.unwrap();
    borya.send(channel, "@Аня, ты где?", None).await.unwrap();
    borya.send(channel, "ладно", None).await.unwrap();
    let news = notice(&mut program).await;
    assert_eq!((&*news.text, news.count), ("@Аня, ты где?", 1));
    assert!(news.called);
    // The numbers may be ahead of what the window is told.
    while message(&mut link).await.text.as_deref() != Some("ладно") {}
    quiet(&link, channel, false);
    assert!(!group(&mut link).await.channels[0].muted);
    borya.send(channel, "ау", None).await.unwrap();
    let news = notice(&mut program).await;
    assert_eq!((&*news.text, news.count, news.called), ("ау", 1, false));
}

/// The person may have muted it another day.
#[tokio::test(flavor = "multi_thread")]
async fn channel_stays_muted_after_a_restart() {
    let home = Home::new();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;
    quiet(&link, channel, true);
    group(&mut link).await;
    program.engine.stop();
    let program = start(&home, &[]);
    let mut link = program.engine.attach();
    assert!(group(&mut link).await.channels[0].muted);
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_are_counted_and_an_answer_is_one() {
    let home = Home::new();
    let (mut program, mut link, borya, channel) = two_friends(&home).await;
    send(&link, channel, "кто едет?");
    let asked = message(&mut link).await;
    assert!(!asked.to_me && asked.names.is_empty());
    while borya.message(asked.id).await.unwrap().is_none() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    borya.send(channel, "я", Some(asked.id)).await.unwrap();
    assert!(message(&mut link).await.to_me);
    let unread = counted(&mut link, channel).await;
    assert_eq!((unread.messages, unread.mentions), (1, 1));
    assert!(notice(&mut program).await.called);
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_friend_is_told_and_forgotten() {
    let home = Home::new();
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let typing = |update| match update {
        Update::Typing(who) => Some(who),
        _ => None,
    };
    borya.typing(channel);
    assert!(hear(&mut link, typing).await == [(channel, borya.user())]);
    borya.send(channel, "вот", None).await.unwrap();
    assert!(hear(&mut link, typing).await.is_empty());

    order(&link, Command::Typing(channel));
    let sees = async {
        while borya.who_types().await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(PATIENCE, sees).await.unwrap();
}

struct Found {
    texts: Vec<String>,
    last: Option<OrderKey>,
    more: bool,
    first: bool,
}

async fn found(link: &mut Link) -> Found {
    hear(link, |update| match update {
        Update::Found {
            messages,
            more,
            first,
            ..
        } => Some(Found {
            last: messages.last().map(|(_, message)| message.order()),
            texts: messages.into_iter().filter_map(|(_, m)| m.text).collect(),
            more,
            first,
        }),
        _ => None,
    })
    .await
}

/// A group of one, where so many messages have been written.
async fn alone(home: &Home, count: usize) -> (Program, Link, ChannelId) {
    let program = start(home, &[]);
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;
    for n in 0..count {
        send(&link, channel, &format!("шашлык {n}"));
    }
    (program, link, channel)
}

#[tokio::test(flavor = "multi_thread")]
async fn search_goes_page_by_page() {
    let home = Home::new();
    let (_program, mut link, channel) = alone(&home, 100).await;
    send(&link, channel, "а это другое");
    let mut before = None;
    let mut all = vec![];
    for (count, is_more) in [(40, true), (40, true), (20, false)] {
        let words = "ШАШЛ".into();
        order(
            &link,
            Command::Search {
                words,
                channel: Some(channel),
                before,
            },
        );
        let page = found(&mut link).await;
        assert_eq!((page.texts.len(), page.more), (count, is_more));
        assert_eq!(page.first, before.is_none());
        (before, all) = (page.last, [all, page.texts].concat());
    }
    let expected: Vec<_> = (0..100).rev().map(|n| format!("шашлык {n}")).collect();
    assert_eq!(all, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn page_around_an_old_message() {
    let home = Home::new();
    let (_program, mut link, channel) = alone(&home, 500).await;
    let part = |update| match update {
        Update::Page {
            messages,
            whole,
            part,
            ..
        } => Some((messages, whole, part)),
        _ => None,
    };
    order(
        &link,
        Command::Load {
            channel,
            count: 500,
        },
    );
    let (all, _, _) = hear(&mut link, part).await;
    assert_eq!(all.len(), 500);
    let mut around = async |n: usize| {
        let message = all[n].id;
        order(&link, Command::Around { channel, message });
        let (page, whole, part) = hear(&mut link, part).await;
        let Part::Around { message: id, last } = part else {
            panic!("another page");
        };
        assert!(id == message);
        let start = all.iter().position(|message| message.id == page[0].id);
        let start = start.unwrap();
        assert!(page[..] == all[start..start + page.len()], "with holes");
        (start, start + page.len(), whole, last)
    };
    let (start, end, whole, last) = around(250).await;
    assert!(start + 20 < 250 && 270 < end && !whole && !last);
    assert!(around(0).await.2);
    let (_, end, whole, last) = around(499).await;
    assert_eq!((end, whole, last), (500, false, true));

    // And on to the end.
    let after = all[440].order();
    order(&link, Command::Newer { channel, after });
    let (page, _, newer) = hear(&mut link, part).await;
    assert!(page[..] == all[441..] && newer == Part::Newer { after, last: true });
    let after = all[100].order();
    order(&link, Command::Newer { channel, after });
    let (page, _, newer) = hear(&mut link, part).await;
    assert!(page[..] == all[101..201] && newer == Part::Newer { after, last: false });
}

/// Nobody can be led to a message that this computer does not have.
#[tokio::test(flavor = "multi_thread")]
async fn page_around_nothing_is_the_last_one() {
    let home = Home::new();
    let (_program, mut link, channel) = alone(&home, 3).await;
    let message = EventId([9; 32]);
    order(&link, Command::Around { channel, message });
    let part = hear(&mut link, |update| match update {
        Update::Page { part, messages, .. } => Some((part, messages.len())),
        _ => None,
    });
    assert!(part.await == (Part::Last, 3));
}

#[tokio::test(flavor = "multi_thread")]
async fn file_without_words_has_a_notice() {
    let (home, table) = (Home::new(), Home::new());
    let (mut program, _link, borya, channel) = two_friends(&home).await;
    let photo = files::write(&table, "дача.png", &files::png(20));
    let song = files::write(&table, "песня.mp3", b"la la la");
    let mut say = async |files: Vec<std::path::PathBuf>, expected: &str| {
        borya.send_files(channel, "", None, files).await.unwrap();
        assert_eq!(notice(&mut program).await.text, expected);
    };
    say(vec![photo.clone()], "Фото").await;
    say(vec![song.clone()], "Файл «песня.mp3»").await;
    say(vec![photo, song], "Файлы: 2").await;
}
