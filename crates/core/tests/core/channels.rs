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
    let games = anya.add_channel("игры", ChannelKind::Text).await.unwrap();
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
