//! People send logs to each other to find out what went wrong. There must be
//! nothing private in them.

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_core::identity::{KeyStore, MemoryKeyStore};
use aravan_core::mind::{Answered, Ask, Mind};
use aravan_core::net::{NetConfig, Network};
use aravan_core::{Config, Core};
use aravan_protocol::Ticket;
use data_encoding::HEXLOWER;

/// A model that hears the question and answers nothing.
struct Deaf;

impl Mind for Deaf {
    fn answer<'a>(&'a self, ask: Ask) -> Answered<'a> {
        assert!(ask.talk.contains("fountain"), "the talk really went there");
        Box::pin(std::future::ready(Err(
            aravan_core::mind::MindError::Silent,
        )))
    }

    fn model(&self) -> &str {
        "глухой"
    }
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn logs_hold_no_secrets_and_no_texts() {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();

    let dirs = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let keys = [
        Arc::new(MemoryKeyStore::default()),
        Arc::new(MemoryKeyStore::default()),
    ];
    let config = |i: usize, known| Config {
        data_dir: dirs[i].path().into(),
        keys: keys[i].clone(),
        sound: Arc::new(aravan_core::sound::NoSound),
        screens: aravan_core::screen::Screens::none(),
        computer: "Windows".into(),
        net: NetConfig {
            network: Network::Local,
            known,
            ..NetConfig::default()
        },
    };
    let anya = Core::create(config(0, vec![]), "Zoopark", "Anna-Maria")
        .await
        .unwrap();
    let link = anya.invite().await.unwrap();
    let known = vec![anya.node().addr()];
    let borya = Core::join(config(1, known), &link, "Boris-Leopold")
        .await
        .unwrap();
    let channel = borya.channels().await.unwrap()[0].id;
    borya
        .send(channel, "meet-me-at-the-fountain", None)
        .await
        .unwrap();
    for _ in 0..500 {
        if !anya.messages(channel, None, 1).await.unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // Asking a model about the day means handing it everything that was said.
    anya.day_summary(&Deaf, channel).await.unwrap_err();
    let phrase = borya.phrase().unwrap().unwrap();
    borya.stop().await;
    anya.stop().await;

    let log = String::from_utf8_lossy(&log.0.lock().unwrap()).into_owned();
    assert!(log.contains("session is over"), "our own log is empty");
    let secret = Ticket::from_link(&link).unwrap().secret;
    let words: Vec<&str> = phrase.split(' ').collect();
    let record = keys[1].load().unwrap().unwrap();
    let (device_seed, user_seed) = (&record[1..33], &record[record.len() - 32..]);
    let numbers = |bytes: &[u8]| format!("{:?}", &bytes[..6]).replace(['[', ']'], "");
    for private in [
        &HEXLOWER.encode(user_seed)[..16],
        &HEXLOWER.encode(device_seed)[..16],
        &numbers(user_seed),
        &numbers(device_seed),
        "fountain",
        "Leopold",
        "Zoopark",
        &link["aravan://join/".len()..][..40],
        &HEXLOWER.encode(&secret)[..16],
        &numbers(&secret),
        &words[..3].join(" "),
    ] {
        assert!(!log.contains(private), "found in the log: {private}");
    }
}
