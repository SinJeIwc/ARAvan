use std::path::Path;

use aravan_ui::link::{News, Step};
use semver::Version;

use self::github::{FILE, Github, HERE, PROGRAM, RUNNING, download, promised};
use super::*;

#[path = "../../../../../crates/updates/tests/common/github.rs"]
#[allow(dead_code, reason = "we need only a part of it")]
mod github;

const OLD: &[u8] = b"the program that is running";

struct Stand {
    home: Home,
    github: Github,
}

impl Stand {
    async fn new() -> Stand {
        let stand = Stand {
            home: Home::new(),
            github: Github::open().await,
        };
        std::fs::write(stand.place(), OLD).unwrap();
        stand
    }

    fn place(&self) -> PathBuf {
        self.home.dir.path().join("aravan.exe")
    }

    fn source(&self) -> Source {
        Source {
            shop: self.github.shop(),
            shelf: self.home.dir.path().join("update"),
            place: Some(self.place()),
            target: HERE,
            running: RUNNING,
            first_look: Duration::ZERO,
        }
    }

    fn start(&self) -> (Program, Link) {
        self.start_with(self.source())
    }

    fn start_with(&self, source: Source) -> (Program, Link) {
        let program = start_from(&self.home, Some(source));
        let link = program.engine.attach();
        (program, link)
    }

    /// The version is here and waits.
    async fn fetched(&self) -> (Program, Link) {
        self.github.releases("0.2.0");
        let (program, mut link) = self.start();
        news(&mut link, Step::Offered).await;
        order(&link, Command::FetchNews);
        news(&mut link, Step::Ready).await;
        (program, link)
    }
}

async fn news(link: &mut Link, step: Step) -> News {
    hear(link, |update| match update {
        Update::News(news) => (news.step == step).then_some(news),
        _ => None,
    })
    .await
}

async fn trouble(link: &mut Link) -> String {
    hear(link, |update| match update {
        Update::Trouble(text) => Some(text),
        _ => None,
    })
    .await
}

async fn errand(program: &mut Program) -> Errand {
    let next = timeout(PATIENCE, program.errands.recv());
    next.await.expect("there was no errand").unwrap()
}

fn is_here(place: &Path, program: &[u8]) -> bool {
    std::fs::read(place).unwrap() == program
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_fetched_without_asking() {
    let stand = Stand::new().await;
    stand.github.releases("0.2.0");
    let (_program, mut link) = stand.start();
    let offered = news(&mut link, Step::Offered).await;
    assert_eq!(offered.version, "0.2.0");
    assert_eq!(offered.about, "Верблюды научились петь");
    // The next window hears about it, too.
    let mut link = _program.engine.attach();
    news(&mut link, Step::Offered).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!stand.github.asked().contains(&download("0.2.0")));
    assert!(is_here(&stand.place(), OLD));
}

#[tokio::test(flavor = "multi_thread")]
async fn fetched_version_waits_for_a_restart() {
    let stand = Stand::new().await;
    let (mut program, link) = stand.fetched().await;
    assert!(is_here(&stand.place(), OLD));
    assert!(program.errands.try_recv().is_err());
    order(&link, Command::Restart);
    let Errand::Restart(place) = errand(&mut program).await else {
        panic!("something else was asked for");
    };
    assert_eq!(place, stand.place());
    assert!(is_here(&place, PROGRAM));
}

#[tokio::test(flavor = "multi_thread")]
async fn next_start_puts_it_on() {
    let stand = Stand::new().await;
    let (program, link) = stand.fetched().await;
    drop(link);
    program.engine.stop();
    assert!(is_here(&stand.place(), OLD));
    let place = stand.place();
    assert_eq!(stand.source().put_on().unwrap(), Some(&*place));
    assert!(is_here(&place, PROGRAM));
    // The version that runs from now on finds nothing more to do.
    let new = Source {
        running: Version::new(0, 2, 0),
        ..stand.source()
    };
    assert_eq!(new.put_on().unwrap(), None);
    assert!(!new.shelf.exists());
}

/// It may not even start, and then the person brings the old one back.
#[tokio::test(flavor = "multi_thread")]
async fn version_is_put_on_only_once() {
    let stand = Stand::new().await;
    let (program, link) = stand.fetched().await;
    drop(link);
    program.engine.stop();
    assert!(stand.source().put_on().unwrap().is_some());
    std::fs::write(stand.place(), OLD).unwrap();
    assert_eq!(stand.source().put_on().unwrap(), None);
    assert!(is_here(&stand.place(), OLD));
}

#[tokio::test(flavor = "multi_thread")]
async fn impatient_person_restarts_once() {
    let stand = Stand::new().await;
    let (mut program, mut link) = stand.fetched().await;
    for _ in 0..3 {
        order(&link, Command::Restart);
    }
    news(&mut link, Step::Changing).await;
    assert!(matches!(errand(&mut program).await, Errand::Restart(_)));
    let more = hear(&mut link, |update| match update {
        Update::News(_) | Update::Trouble(_) => Some(()),
        _ => None,
    });
    let more = timeout(Duration::from_millis(500), more).await;
    assert!(more.is_err() && program.errands.try_recv().is_err());
    assert!(is_here(&stand.place(), PROGRAM));
}

#[tokio::test(flavor = "multi_thread")]
async fn trouble_is_called_by_its_name() {
    let mut stand = Stand::new().await;
    stand.github.releases("0.2.0");
    let mut other = PROGRAM.to_vec();
    other[3] ^= 1;
    let path = download("0.2.0");
    stand.github.says(&path, promised(other.len(), &other));
    let (_program, mut link) = stand.start();
    news(&mut link, Step::Offered).await;
    order(&link, Command::FetchNews);
    assert_eq!(trouble(&mut link).await, words::news::NOT_THAT);

    stand.home = Home::new();
    std::fs::write(stand.place(), OLD).unwrap();
    stand.github.releases("0.2.0");
    let (_program, mut link) = stand.start_with(Source {
        // Nothing can be written there.
        shelf: stand.place().join("update"),
        ..stand.source()
    });
    news(&mut link, Step::Offered).await;
    order(&link, Command::FetchNews);
    assert_eq!(trouble(&mut link).await, words::news::NOT_KEPT);
}

#[tokio::test(flavor = "multi_thread")]
async fn broken_download_is_offered_again() {
    let stand = Stand::new().await;
    stand.github.releases("0.2.0");
    let path = download("0.2.0");
    let half = promised(PROGRAM.len(), &PROGRAM[..PROGRAM.len() / 2]);
    stand.github.says(&path, half);
    let (_program, mut link) = stand.start();
    news(&mut link, Step::Offered).await;
    order(&link, Command::FetchNews);
    news(&mut link, Step::Coming(0)).await;
    assert_eq!(trouble(&mut link).await, words::news::NOT_FETCHED);
    news(&mut link, Step::Offered).await;
    stand.github.releases("0.2.0");
    order(&link, Command::FetchNews);
    news(&mut link, Step::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn silence_of_github_is_not_a_trouble() {
    let stand = Stand::new().await;
    // Nobody is behind this door.
    let shop = aravan_updates::Shop::at("http://127.0.0.1:1".into(), vec![]).unwrap();
    let (_program, mut link) = stand.start_with(Source {
        shop,
        ..stand.source()
    });
    let complaint = hear(&mut link, |update| match update {
        Update::News(_) | Update::Trouble(_) | Update::Failed { .. } => Some(()),
        _ => None,
    });
    // Three seconds are enough for a door on this computer to stay closed.
    assert!(timeout(Duration::from_secs(3), complaint).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn program_that_must_not_change_itself_shows_the_page() {
    let stand = Stand::new().await;
    stand.github.releases("0.2.0");
    let (mut program, mut link) = stand.start_with(Source {
        place: None,
        ..stand.source()
    });
    news(&mut link, Step::ByHand).await;
    order(&link, Command::FetchNews);
    order(&link, Command::Restart);
    order(&link, Command::ReleasePage);
    let Errand::Browse(page) = errand(&mut program).await else {
        panic!("something else was asked for");
    };
    assert!(page.starts_with("https://github.com/"));
    assert!(page.ends_with("/v0.2.0"));
    assert!(!stand.github.asked().contains(&download("0.2.0")));
}

#[tokio::test(flavor = "multi_thread")]
async fn spoiled_version_is_not_put_on() {
    let stand = Stand::new().await;
    let (mut program, mut link) = stand.fetched().await;
    let kept = stand.source().shelf.join(FILE);
    let mut bytes = std::fs::read(&kept).unwrap();
    bytes[500] ^= 1;
    std::fs::write(&kept, bytes).unwrap();
    order(&link, Command::Restart);
    assert_eq!(trouble(&mut link).await, words::news::NOT_PUT_ON);
    news(&mut link, Step::ByHand).await;
    assert!(is_here(&stand.place(), OLD));
    assert!(program.errands.try_recv().is_err());
}
