//! A small GitHub on this computer.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use aravan_updates::{Part, Release, Shop, Trouble, seal};
use ed25519_dalek::SigningKey;
use semver::Version;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};

const HERE: &str = "windows-x86_64";
const PROGRAM: &[u8] = &[7; 100_000];
const RUNNING: Version = Version::new(0, 1, 0);

type Answers = Arc<Mutex<HashMap<String, Vec<u8>>>>;

struct Github {
    page: String,
    answers: Answers,
}

impl Github {
    async fn open() -> Github {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let page = format!("http://{}", listener.local_addr().unwrap());
        let answers = Answers::default();
        let known = answers.clone();
        tokio::spawn(async move {
            while let Ok((visitor, _)) = listener.accept().await {
                tokio::spawn(answer(visitor, known.clone()));
            }
        });
        Github { page, answers }
    }

    fn says(&self, path: &str, answer: Vec<u8>) {
        self.answers.lock().unwrap().insert(path.into(), answer);
    }

    /// Everything that comes with a release, with the last word of its author.
    fn releases(&self, version: &str) {
        let part = Part::of(HERE, "aravan.exe.gz", PROGRAM);
        let release = Release {
            version: version.parse().unwrap(),
            news: "Верблюды научились петь".into(),
            parts: vec![part],
        };
        let sealed = seal(&release, &key());
        self.says("/releases/latest/download/aravan.update", ok(&sealed));
        let path = format!("/releases/download/v{version}/aravan.exe.gz");
        self.says(&path, ok(PROGRAM));
    }

    fn shop(&self) -> Shop {
        Shop::at(self.page.clone(), vec![key().verifying_key()]).unwrap()
    }
}

fn key() -> SigningKey {
    SigningKey::from_bytes(&[1; 32])
}

fn ok(body: &[u8]) -> Vec<u8> {
    promised(body.len(), body)
}

fn promised(length: usize, body: &[u8]) -> Vec<u8> {
    let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n");
    [head.as_bytes(), body].concat()
}

async fn answer(mut visitor: TcpStream, answers: Answers) {
    let (read, mut write) = visitor.split();
    let mut lines = BufReader::new(read).lines();
    let first = lines.next_line().await.unwrap().unwrap_or_default();
    while lines
        .next_line()
        .await
        .unwrap()
        .is_some_and(|l| !l.is_empty())
    {}
    let path = first.split(' ').nth(1).unwrap_or_default();
    let answer = answers.lock().unwrap().get(path).cloned();
    let nothing = b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
    let _ = write
        .write_all(&answer.unwrap_or_else(|| nothing.to_vec()))
        .await;
}

#[tokio::test]
async fn news_is_found_and_fetched() {
    let github = Github::open().await;
    let shop = github.shop();
    assert!(shop.look(&RUNNING).await.unwrap().is_none());
    github.releases("0.2.0");
    let found = shop.look(&RUNNING).await.unwrap().unwrap();
    assert_eq!(found.release.version, Version::new(0, 2, 0));
    let (part, most) = (found.release.part(HERE).unwrap(), Cell::new(0));
    let bytes = shop.fetch(&found, part, |bytes| most.set(bytes)).await;
    assert_eq!(bytes.unwrap(), PROGRAM);
    assert_eq!(most.get(), PROGRAM.len() as u64);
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
    github.says("/releases/download/v0.2.0/aravan.exe.gz", ok(&endless));
    assert!(matches!(fetch(&github).await, Err(Trouble::NotThat)));
}

#[tokio::test]
async fn broken_download_is_a_trouble() {
    let github = Github::open().await;
    github.releases("0.2.0");
    let path = "/releases/download/v0.2.0/aravan.exe.gz";
    github.says(path, promised(PROGRAM.len(), &PROGRAM[..500]));
    assert!(matches!(fetch(&github).await, Err(Trouble::Network(_))));
    // As long as it should be, but not what it should be.
    github.says(path, ok(&vec![8; PROGRAM.len()]));
    assert!(matches!(fetch(&github).await, Err(Trouble::NotThat)));
    github.answers.lock().unwrap().remove(path);
    assert!(matches!(fetch(&github).await, Err(Trouble::Network(_))));
}

async fn fetch(github: &Github) -> Result<Vec<u8>, Trouble> {
    let shop = github.shop();
    let found = shop.look(&RUNNING).await.unwrap().unwrap();
    let part = found.release.part(HERE).unwrap();
    shop.fetch(&found, part, |_| {}).await
}
