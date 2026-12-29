use super::*;

/// The files of the history, as a curious person would read them.
fn is_in_files(home: &Home, text: &str) -> bool {
    let files = std::fs::read_dir(home.dir.path()).unwrap();
    let paths = files.map(|file| file.unwrap().path());
    let mut paths = paths.filter(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        matches!(&*name, "history.db" | "history.db-wal")
    });
    paths.any(|path| {
        let bytes = std::fs::read(path).unwrap();
        let mut parts = bytes.windows(text.len());
        parts.any(|part| part == text.as_bytes())
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn friend_who_was_offline_erases_it_too() {
    let (at_anya, at_borya) = (Home::new(), Home::new());
    let anya = at_anya.create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let games = anya
        .add_channel("игры", ChannelKind::Text, ChannelLook::default())
        .await
        .unwrap();
    eventually("the channel", || async {
        borya.channels().await.unwrap().len() == 2
    })
    .await;
    for (core, text) in [(&borya, "тайна Бори"), (&anya, "тайна Ани")] {
        core.send(games, text, None).await.unwrap();
    }
    eventually("the messages", || async {
        let (at_anya, at_borya) = (
            anya.messages(games, None, 10).await.unwrap(),
            borya.messages(games, None, 10).await.unwrap(),
        );
        at_anya.len() == 2 && at_borya.len() == 2
    })
    .await;
    borya.stop().await;
    assert!(is_in_files(&at_borya, "тайна Ани"));

    anya.delete_channel(games).await.unwrap();
    let borya = at_borya.open(&[&anya]).await;
    eventually("the deletion", || async {
        borya.channels().await.unwrap().len() == 1
    })
    .await;
    for home in [&at_anya, &at_borya] {
        for secret in ["тайна Бори", "тайна Ани"] {
            assert!(!is_in_files(home, secret), "{secret}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn channel_has_a_look() {
    let at_borya = Home::new();
    let anya = Home::new().create().await;
    let borya = at_borya.join(&anya, "Боря").await;
    let look = ChannelLook {
        icon: 4,
        colour: 2,
        place: 3,
    };
    let films = anya.add_channel(" кино ", ChannelKind::Text, look);
    let films = films.await.unwrap();
    let nameless = anya.add_channel(" ", ChannelKind::Text, look).await;
    assert!(matches!(nameless, Err(CoreError::NoName)));
    eventually("the channel", || async {
        let channels = borya.channels().await.unwrap();
        let found = channels.iter().find(|channel| channel.id == films);
        found.is_some_and(|c| c.look == look && c.name == "кино")
    })
    .await;
    assert_eq!(
        anya.channels().await.unwrap()[0].look,
        ChannelLook::default()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_differs_is_written() {
    let anya = Home::new().create().await;
    let usual = ChannelLook::default();
    let games = anya.add_channel("игры", ChannelKind::Text, usual);
    let games = games.await.unwrap();
    let written = async || {
        let me = (anya.user(), anya.node().device());
        let last = move |journal: &mut Journal| journal.last_seq(&me.0, &me.1);
        anya.node().journal(last).await.unwrap()
    };
    let start = written().await;
    anya.change_channel(games, " игры ", usual).await.unwrap();
    assert_eq!(written().await, start);
    anya.change_channel(games, "кино", usual).await.unwrap();
    assert_eq!(written().await, start + 1);
    let look = ChannelLook { icon: 1, ..usual };
    anya.change_channel(games, "кино", look).await.unwrap();
    assert_eq!(written().await, start + 2);
    anya.change_channel(games, "игры", usual).await.unwrap();
    assert_eq!(written().await, start + 4);
    let games = anya.channels().await.unwrap().remove(1);
    assert_eq!((&games.name[..], games.look), ("игры", usual));

    anya.delete_channel(games.id).await.unwrap();
    let late = anya.change_channel(games.id, "кино", usual).await;
    assert!(matches!(late, Err(CoreError::Unknown)));
}
