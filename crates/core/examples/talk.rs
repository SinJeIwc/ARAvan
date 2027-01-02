//! How long a sound goes from the mouth of one friend to the ear of another,
//! without the microphone, the speakers and the internet between them. The
//! numbers go to `docs/measurements.md`.

use std::sync::Arc;
use std::time::Duration;

use aravan_core::files::{Choice as FileChoice, FileState};
use aravan_core::identity::MemoryKeyStore;
use aravan_core::net::{NetConfig, Network};
use aravan_core::room::VoiceSettings;
use aravan_core::speech::Deafness;
use aravan_core::{Config, Core};
use aravan_protocol::{ChannelKind, ChannelLook};
use common::{Beeper, forget, report};

mod common;

type Failure = Box<dyn std::error::Error>;

fn config(folder: std::path::PathBuf, sound: &Beeper, known: &[&Core]) -> Config {
    Config {
        data_dir: folder,
        keys: Arc::new(MemoryKeyStore::default()),
        sound: Arc::new(sound.clone()),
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

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Failure> {
    let dir = tempfile::tempdir()?;
    let mouth = Beeper {
        beeps: true,
        ..Beeper::default()
    };
    let ear = Beeper::default();
    let anya = config(dir.path().join("a"), &mouth, &[]);
    let anya = Core::create(anya, "Друзья", "Аня").await?;
    let link = anya.invite().await?;
    let borya = config(dir.path().join("b"), &ear, &[&anya]);
    let borya = Core::join(borya, &link, "Боря").await?;
    let text = anya.channels().await?[0].id;
    let room = anya
        .add_channel("болталка", ChannelKind::Voice, ChannelLook::default())
        .await?;
    while !borya
        .channels()
        .await?
        .iter()
        .any(|channel| channel.id == room)
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    anya.join_room(room).await?;
    borya.join_room(room).await?;
    let settle = Duration::from_secs(2);

    for music in [false, true] {
        let settings = VoiceSettings {
            music,
            ..VoiceSettings::default()
        };
        anya.set_voice_settings(settings).await?;
        tokio::time::sleep(settle).await;
        forget(&mouth, &ear);
        tokio::time::sleep(Duration::from_secs(15)).await;
        report(if music { "music" } else { "speech" }, &mouth, &ear);
    }

    let path = dir.path().join("film.mkv");
    std::fs::write(&path, vec![7; 1 << 30])?;
    anya.send_files(text, "", None, vec![path]).await?;
    let file = loop {
        if let Some(message) = borya.messages(text, None, 1).await?.first() {
            break message.files[0].hash;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    forget(&mouth, &ear);
    borya.choose_file(file, FileChoice::Asked).await?;
    while borya.file(file) != FileState::Here {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    report("music while a file of 1 GiB comes", &mouth, &ear);
    borya.stop().await;
    anya.stop().await;
    Ok(())
}
