//! How friends are connected and what the program writes about itself.

use aravan_protocol::ProtocolVersion;
use aravan_ui::link::{self, Automatic, Path, Space};
use tokio::time::sleep;

use super::*;
use crate::diary::Diary;

#[tokio::test(flavor = "multi_thread")]
async fn ways_to_friends_are_told() {
    let home = Home::new();
    let (_program, mut link, borya, _) = two_friends(&home).await;
    let paths = async |link: &mut Link| {
        order(link, Command::AskPaths);
        hear(link, |update| match update {
            Update::Paths(paths) => Some(paths),
            _ => None,
        })
        .await
    };
    let path = loop {
        if let [path] = &paths(&mut link).await[..] {
            break path.clone();
        }
        sleep(Duration::from_millis(20)).await;
    };
    let Path { user, direct, .. } = path;
    assert!(user == borya.user() && direct);
    borya.stop().await;
    let gone = async { while !paths(&mut link).await.is_empty() {} };
    timeout(PATIENCE, gone).await.expect("Borya is not here");
}

#[tokio::test(flavor = "multi_thread")]
async fn network_is_checked() {
    let home = Home::new();
    let (_program, mut link, ..) = two_friends(&home).await;
    order(&link, Command::CheckNetwork);
    let check = hear(&mut link, |update| match update {
        Update::Network(check) => Some(check),
        _ => None,
    });
    assert_eq!(check.await.verdict, "Проверить не вышло");
}

#[tokio::test(flavor = "multi_thread")]
async fn firewall_is_passed_when_the_person_wants_it() {
    let home = Home::new();
    let wall = Arc::new(Wall {
        is_shut: true.into(),
        answers: vec![Passed::Refused, Passed::Failed, Passed::Yes].into(),
    });
    let computer = Computer {
        firewall: wall.clone(),
        ..computer(&home)
    };
    let program = launch(home.config(&[]), &home, computer, None);
    let mut link = program.engine.attach();
    // What the window hears, and whether something was wrong.
    let answer = async |link: &mut Link, command| {
        order(link, command);
        let mut trouble = false;
        let firewall = hear(link, |update| match update {
            Update::Firewall(firewall) => Some(firewall),
            Update::Trouble(_) => {
                trouble = true;
                None
            }
            _ => None,
        });
        (firewall.await, trouble)
    };
    use link::Firewall::{LetsIn, TurnsAway};
    let told = answer(&mut link, Command::AskFirewall).await;
    assert_eq!(told, (TurnsAway, false));
    assert_eq!(wall.answers.lock().unwrap().len(), 3, "only looking");
    for expected in [(TurnsAway, false), (TurnsAway, true), (LetsIn, false)] {
        assert_eq!(answer(&mut link, Command::PassFirewall).await, expected);
    }
    let told = answer(&mut link, Command::AskFirewall).await;
    assert_eq!(told, (LetsIn, false));
}

#[tokio::test(flavor = "multi_thread")]
async fn place_for_files_is_told_and_changed() {
    let home = Home::new();
    let (_program, mut link, ..) = two_friends(&home).await;
    let space = async |link: &mut Link, command| {
        order(link, command);
        let space = hear(link, |update| match update {
            Update::Space(Space {
                taken,
                limit,
                automatic,
                ..
            }) => Some((taken, limit, automatic)),
            _ => None,
        });
        space.await
    };
    let told = space(&mut link, Command::AskSpace).await;
    assert_eq!(told, (0, 10 << 30, Automatic::Nothing));
    let told = space(&mut link, Command::GiveSpace(5 << 30)).await;
    assert_eq!(told, (0, 5 << 30, Automatic::Nothing));
    for what in [Automatic::Pictures, Automatic::Small] {
        let told = space(&mut link, Command::LoadByItself(what)).await;
        assert_eq!(told, (0, 5 << 30, what));
    }
    let told = space(&mut link, Command::AskSpace).await;
    let kept = (0, 5 << 30, Automatic::Small);
    assert_eq!(told, kept, "it is remembered");
}

/// People send it to each other.
#[tokio::test(flavor = "multi_thread")]
async fn saved_diary_tells_about_the_computer_and_not_about_friends() {
    let mut home = Home::new();
    home.diary = Diary::begin();
    let (mut program, link, borya, channel) = two_friends(&home).await;
    let invite = borya.invite().await.unwrap();
    borya
        .send(channel, "встретимся у фонтана", None)
        .await
        .unwrap();
    notice(&mut program).await;
    order(&link, Command::SaveDiary);
    let errand = timeout(PATIENCE, program.errands.recv()).await;
    let Some(Errand::Show(path)) = errand.expect("nothing is saved") else {
        panic!("it has to be shown");
    };
    assert_eq!(path.parent(), Some(&*home.downloads()));
    let text = std::fs::read_to_string(path).unwrap();
    for told in [
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        "Проверить не вышло",
        "1. напрямую",
        "session has begun",
    ] {
        assert!(text.contains(told), "nothing about {told} in\n{text}");
    }
    let words = borya.phrase().unwrap().unwrap();
    let words: Vec<_> = words.split(' ').take(3).collect();
    let words = words.join(" ");
    let invite = &invite["aravan://join/".len()..][..40];
    for private in ["фонтан", "Аня", "Боря", "Наши", invite, &words] {
        assert!(!text.contains(private), "found {private}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn crash_is_told_the_next_time() {
    let home = Home::new();
    let (program, ..) = two_friends(&home).await;
    program.engine.stop();
    std::fs::write(home.dir.path().join("crash.txt"), "panicked at src/a.rs:1").unwrap();

    let mut program = start(&home, &[]);
    let told = async |link: &mut Link| {
        order(link, Command::AskPaths);
        hear(link, |update| match update {
            Update::Failed { text, .. } => Some(Some(text)),
            Update::Paths(_) => Some(None),
            _ => None,
        })
        .await
    };
    let mut link = program.engine.attach();
    assert!(told(&mut link).await.unwrap().contains("сохрани журнал"));
    order(&link, Command::SaveDiary);
    let errand = timeout(PATIENCE, program.errands.recv()).await;
    let Some(Errand::Show(path)) = errand.expect("nothing is saved") else {
        panic!("it has to be shown");
    };
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains("src/a.rs:1"));
    // The next log is about something else.
    order(&link, Command::SaveDiary);
    let errand = timeout(PATIENCE, program.errands.recv()).await;
    let Some(Errand::Show(path)) = errand.expect("nothing is saved") else {
        panic!("it has to be shown");
    };
    let text = std::fs::read_to_string(path).unwrap();
    assert!(!text.contains("src/a.rs:1"));
    assert_eq!(
        told(&mut program.engine.attach()).await,
        None,
        "once is enough"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn window_tells_once_that_a_friend_has_to_update() {
    let (anya, borya) = (Home::new(), Home::new());
    let core = Core::create(borya.config(&[]), "Наши", "Боря")
        .await
        .unwrap();
    let program = start(&anya, &[&core]);
    let mut link = program.engine.attach();
    let (invite, name) = (core.invite().await.unwrap(), "Аня".into());
    order(&link, Command::Join { link: invite, name });
    group(&mut link).await;
    program.engine.stop();
    core.stop().await;

    let mut old = borya.config(&[]);
    old.net.version = ProtocolVersion { major: 3, minor: 0 };
    let core = Core::open(old).await.unwrap().unwrap();
    let program = start(&anya, &[&core]);
    let warning = |update| match update {
        Update::Trouble(text) => Some(text),
        _ => None,
    };
    let mut link = program.engine.attach();
    let text = hear(&mut link, warning).await;
    assert_eq!(text, "Боря: старая версия ARAvan, там нужно обновиться.");
    // The programs go on calling each other all this time.
    sleep(Duration::from_secs(1)).await;
    let more = std::iter::from_fn(|| link.updates.try_recv().ok()).find_map(warning);
    assert_eq!(more, None);

    // Whoever has closed the window may have forgotten it.
    let mut link = program.engine.attach();
    assert_eq!(hear(&mut link, warning).await, text);
}
