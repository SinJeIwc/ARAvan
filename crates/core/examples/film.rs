//! How fast a large file goes from one friend to another when the network is
//! not what holds it up. The numbers go to `docs/measurements.md`.

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aravan_core::files::{Choice, FileState};
use aravan_core::identity::MemoryKeyStore;
use aravan_core::net::{NetConfig, Network};
use aravan_core::speech::Deafness;
use aravan_core::{Config, Core};

const MIB: usize = 1024 * 1024;

type Failure = Box<dyn std::error::Error>;

fn config(folder: std::path::PathBuf, known: &[&Core]) -> Config {
    Config {
        data_dir: folder,
        keys: Arc::new(MemoryKeyStore::default()),
        sound: Arc::new(aravan_core::sound::NoSound),
        speech: Arc::new(Deafness),
        screens: aravan_core::screen::Screens::none(),
        computer: "Windows".into(),
        net: NetConfig {
            network: Network::Local,
            known: known.iter().map(|core| core.node().addr()).collect(),
            ..NetConfig::default()
        },
    }
}

fn speed(what: &str, megabytes: usize, begin: Instant) {
    let seconds = begin.elapsed().as_secs_f64();
    println!(
        "{what}: {seconds:.1} s, {:.0} MiB/s",
        megabytes as f64 / seconds
    );
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Failure> {
    let megabytes: usize = std::env::args().nth(1).map_or(Ok(1024), |n| n.parse())?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("film.mkv");
    let mut film = std::fs::File::create(&path)?;
    let mut piece = vec![0; MIB];
    for _ in 0..megabytes {
        getrandom::fill(&mut piece).map_err(|e| e.to_string())?;
        film.write_all(&piece)?;
    }
    drop(film);

    let anya = Core::create(config(dir.path().join("a"), &[]), "Друзья", "Аня").await?;
    let link = anya.invite().await?;
    let borya = Core::join(config(dir.path().join("b"), &[&anya]), &link, "Боря").await?;
    let channel = anya.channels().await?[0].id;

    let begin = Instant::now();
    anya.send_files(channel, "", None, vec![path]).await?;
    speed("copy and hash", megabytes, begin);
    let file = loop {
        let messages = borya.messages(channel, None, 1).await?;
        if let Some(message) = messages.first() {
            break message.files[0].hash;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };

    let begin = Instant::now();
    borya.choose_file(file, Choice::Asked).await?;
    let mut slowest = Duration::ZERO;
    while borya.file(file) != FileState::Here {
        // Friends keep talking while the film comes.
        let sent = Instant::now();
        let id = anya.send(channel, "ну что, скачалось?", None).await?;
        while borya.messages(channel, None, 1).await?.last().map(|m| m.id) != Some(id) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        slowest = slowest.max(sent.elapsed());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    speed("download", megabytes, begin);
    println!("slowest message meanwhile: {} ms", slowest.as_millis());
    borya.stop().await;
    anya.stop().await;
    Ok(())
}
