//! One person, several computers.

use super::*;
use aravan_core::{Computer, Others};

/// Nobody explains it to a computer that was cut off: friends stop talking to it.
async fn is_refused(events: &mut Receiver<CoreEvent>) {
    let refused = async { while !matches!(events.recv().await, Ok(CoreEvent::NotWelcome(_))) {} };
    let limit = Duration::from_secs(10);
    tokio::time::timeout(limit, refused).await.expect("refused");
}

/// Borya sits down at one more computer.
async fn another(home: &Home, system: &str, borya: &Core, anya: &Core, others: Others) -> Core {
    let link = borya.device_link().await.unwrap();
    let config = Config {
        computer: system.into(),
        ..home.config(&[anya, borya])
    };
    let words = phrase(borya);
    let another = Core::recover(config, &words, &link, others);
    another.await.unwrap()
}

async fn computers(core: &Core) -> Vec<Computer> {
    core.computers().await.unwrap()
}

async fn events_of(core: &Core) -> usize {
    let me = core.node().device();
    let count = move |journal: &mut Journal| {
        let mut count = 0;
        let mut add = |event: VerifiedEvent, _| count += usize::from(event.content.device == me);
        journal.store().for_each(&mut add).unwrap();
        count
    };
    core.node().journal(count).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn second_computer_leaves_the_first_alone() {
    let (at_anya, desk, laptop) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let first = desk.join(&anya, "Боря").await;
    say(&first, "я дома").await;
    let second = another(&laptop, "Mac", &first, &anya, Others::Kept).await;
    assert_eq!(second.user(), first.user());
    assert_eq!(texts(&second).await, ["я дома"]);

    say(&second, "а теперь в кафе").await;
    eventually("the second message", || async {
        texts(&first).await.len() == 2 && texts(&anya).await.len() == 2
    })
    .await;
    say(&first, "и снова дома").await;
    for core in [&anya, &second] {
        eventually("the third message", || async {
            texts(core).await.len() == 3
        })
        .await;
    }
    assert_eq!(first.standing().await.unwrap(), Standing::Member);
    assert_eq!(anya.people().await.unwrap().len(), 2);
}

/// The old computer is stolen, and the thief is using it right now.
#[tokio::test(flavor = "multi_thread")]
async fn gone_computer_is_cut_off_at_once() {
    let (at_anya, stolen, new) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let old = stolen.join(&anya, "Боря").await;
    let mut events = old.subscribe();
    let borya = another(&new, "Mac", &old, &anya, Others::Gone).await;
    let lost = old.node().device();
    for core in [&anya, &borya] {
        eventually("the end of the old one", || async {
            let is_welcome = move |journal: &mut Journal| journal.is_welcome(&lost);
            !core.node().journal(is_welcome).await.unwrap()
        })
        .await;
    }
    is_refused(&mut events).await;
    let left = computers(&borya).await;
    assert_eq!(left.len(), 1);
    assert!(left[0].is_this);
}

#[tokio::test(flavor = "multi_thread")]
async fn computers_are_listed_with_names_and_days() {
    let (at_anya, desk, laptop) = (Home::new(), Home::new(), Home::new());
    let start = real();
    let anya = at_anya.create().await;
    let mine = computers(&anya).await;
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].name.as_deref(), Some("Windows"));
    assert!(mine[0].is_this && mine[0].is_online);
    assert!((start..=real()).contains(&mine[0].added_ms));

    let first = desk.join(&anya, "Боря").await;
    let second = another(&laptop, "Mac", &first, &anya, Others::Kept).await;
    let (one, other) = (first.node().device(), second.node().device());
    eventually("both of them", || async {
        let known = computers(&first).await.into_iter();
        let known = known.map(|c| (c.device, c.name, c.is_this, c.is_online));
        let expected = [
            (one, Some("Windows".into()), true, true),
            (other, Some("Mac".into()), false, true),
        ];
        known.collect::<Vec<_>>() == expected
    })
    .await;
    // This one comes first.
    assert_eq!(computers(&second).await[0].device, other);
    assert_eq!(computers(&anya).await.len(), 1);

    second.stop().await;
    eventually("the second one is off", || async {
        !computers(&first).await[1].is_online
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cutting_one_off_needs_the_words() {
    let (at_anya, desk, laptop) = (Home::new(), Home::new(), Home::new());
    let anya = at_anya.create().await;
    let first = desk.join(&anya, "Боря").await;
    let second = another(&laptop, "Mac", &first, &anya, Others::Kept).await;
    let old = first.node().device();
    let mut events = first.subscribe();
    let without = second.revoke(old, None).await;
    assert!(matches!(without, Err(CoreError::PhraseNeeded)));
    assert_eq!(computers(&second).await.len(), 2);
    second.revoke(old, Some(&phrase(&first))).await.unwrap();
    assert_eq!(computers(&second).await.len(), 1);
    is_refused(&mut events).await;
}

/// A history of 0.1.0 says nothing about the computer.
#[tokio::test(flavor = "multi_thread")]
async fn name_is_written_once_after_an_update() {
    let home = Home::new();
    let config = |computer: &str| Config {
        computer: computer.into(),
        ..home.config(&[])
    };
    let anya = Core::create(config(""), "Друзья", "Аня").await.unwrap();
    assert_eq!(computers(&anya).await[0].name, None);
    let before = events_of(&anya).await;
    anya.stop().await;
    for _ in 0..2 {
        let anya = Core::open(config("Windows")).await.unwrap().unwrap();
        let name = computers(&anya).await.remove(0).name;
        assert_eq!(name.as_deref(), Some("Windows"));
        assert_eq!(events_of(&anya).await, before + 1);
        anya.stop().await;
    }
}
