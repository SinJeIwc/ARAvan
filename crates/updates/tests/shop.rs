//! What the program takes from GitHub and what it does not.

#[path = "common/github.rs"]
mod github;

use aravan_updates::{Shop, Trouble};
use ed25519_dalek::SigningKey;
use semver::Version;

use self::github::*;

#[tokio::test]
async fn news_is_found_and_fetched() {
    let github = Github::open().await;
    let shop = github.shop();
    assert!(shop.look(&RUNNING).await.unwrap().is_none());
    github.releases("0.2.0");
    let found = shop.look(&RUNNING).await.unwrap().unwrap();
    assert_eq!(found.release.version, Version::new(0, 2, 0));
    let (part, mut most) = (found.release.part(HERE).unwrap(), 0);
    let bytes = shop.fetch(&found, part, |bytes| most = bytes).await;
    assert_eq!(bytes.unwrap(), PROGRAM);
    assert_eq!(most, PROGRAM.len() as u64);
}

#[tokio::test]
async fn older_release_is_not_news() {
    let github = Github::open().await;
    for version in ["0.1.0", "0.0.9", "0.1.0-beta.1"] {
        github.releases(version);
        let found = github.shop().look(&RUNNING).await.unwrap();
        assert!(found.is_none(), "{version}");
    }
}

#[tokio::test]
async fn release_of_somebody_else_is_refused() {
    let github = Github::open().await;
    github.releases("0.2.0");
    let theirs = SigningKey::from_bytes(&[2; 32]).verifying_key();
    let shop = Shop::at(github.page.clone(), vec![theirs]).unwrap();
    let answer = shop.look(&RUNNING).await;
    assert!(matches!(answer, Err(Trouble::Refused(_))));
}

#[tokio::test]
async fn endless_answer_is_cut_off() {
    let github = Github::open().await;
    let endless = vec![b'a'; 4 << 20];
    github.says("/releases/latest/download/aravan.update", ok(&endless));
    let answer = github.shop().look(&RUNNING).await;
    assert!(matches!(answer, Err(Trouble::NotThat)));
    github.releases("0.2.0");
    github.says(&download("0.2.0"), ok(&endless));
    assert!(matches!(fetch(&github).await, Err(Trouble::NotThat)));
}

#[tokio::test]
async fn broken_download_is_a_trouble() {
    let github = Github::open().await;
    github.releases("0.2.0");
    let path = &download("0.2.0");
    github.says(path, promised(PROGRAM.len(), &PROGRAM[..500]));
    assert!(matches!(fetch(&github).await, Err(Trouble::Network(_))));
    // As long as it should be, but not what it should be.
    github.says(path, ok(&vec![8; PROGRAM.len()]));
    assert!(matches!(fetch(&github).await, Err(Trouble::NotThat)));
    github.forgets(path);
    assert!(matches!(fetch(&github).await, Err(Trouble::Network(_))));
}

async fn fetch(github: &Github) -> Result<Vec<u8>, Trouble> {
    let shop = github.shop();
    let found = shop.look(&RUNNING).await.unwrap().unwrap();
    let part = found.release.part(HERE).unwrap();
    shop.fetch(&found, part, |_| {}).await
}
