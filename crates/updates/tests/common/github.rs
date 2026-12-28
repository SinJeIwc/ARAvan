//! A small GitHub on this computer.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use aravan_updates::{Part, Release, Shop, seal};
use ed25519_dalek::SigningKey;
use semver::Version;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};

pub const HERE: &str = "windows-x86_64";
/// Not packed, so it lands on the disk as it is.
pub const FILE: &str = "aravan.AppImage";
pub const PROGRAM: &[u8] = &[7; 100_000];
pub const RUNNING: Version = Version::new(0, 1, 0);

#[derive(Default)]
pub struct Memory {
    answers: HashMap<String, Vec<u8>>,
    asked: Vec<String>,
}

pub struct Github {
    pub page: String,
    memory: Arc<Mutex<Memory>>,
}

impl Github {
    pub async fn open() -> Github {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let page = format!("http://{}", listener.local_addr().unwrap());
        let memory = Arc::<Mutex<Memory>>::default();
        let known = memory.clone();
        tokio::spawn(async move {
            while let Ok((visitor, _)) = listener.accept().await {
                tokio::spawn(answer(visitor, known.clone()));
            }
        });
        Github { page, memory }
    }

    pub fn says(&self, path: &str, answer: Vec<u8>) {
        let mut memory = self.memory.lock().unwrap();
        memory.answers.insert(path.into(), answer);
    }

    pub fn forgets(&self, path: &str) {
        self.memory.lock().unwrap().answers.remove(path);
    }

    /// Every page that somebody has asked for.
    // Not every test that shares this file needs it.
    #[allow(dead_code)]
    pub fn asked(&self) -> Vec<String> {
        self.memory.lock().unwrap().asked.clone()
    }

    /// Everything that comes with a release.
    pub fn releases(&self, version: &str) {
        let part = Part::of(HERE, FILE, PROGRAM);
        let release = Release {
            version: version.parse().unwrap(),
            news: "Верблюды научились петь".into(),
            parts: vec![part],
        };
        let sealed = seal(&release, &key());
        self.says("/releases/latest/download/aravan.update", ok(&sealed));
        self.says(&download(version), ok(PROGRAM));
    }

    /// Trusts whoever signs the releases here.
    pub fn shop(&self) -> Shop {
        Shop::at(self.page.clone(), vec![key().verifying_key()]).unwrap()
    }
}

/// Where the program of this release lies.
pub fn download(version: &str) -> String {
    format!("/releases/download/v{version}/{FILE}")
}

pub fn key() -> SigningKey {
    SigningKey::from_bytes(&[1; 32])
}

pub fn ok(body: &[u8]) -> Vec<u8> {
    promised(body.len(), body)
}

pub fn promised(length: usize, body: &[u8]) -> Vec<u8> {
    let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n");
    [head.as_bytes(), body].concat()
}

async fn answer(mut visitor: TcpStream, memory: Arc<Mutex<Memory>>) {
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
    let answer = {
        let mut memory = memory.lock().unwrap();
        memory.asked.push(path.into());
        memory.answers.get(path).cloned()
    };
    let nothing = b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
    let _ = write
        .write_all(&answer.unwrap_or_else(|| nothing.to_vec()))
        .await;
}
