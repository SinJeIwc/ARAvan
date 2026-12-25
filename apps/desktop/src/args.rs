use std::path::PathBuf;
use std::sync::Arc;

use aravan_core::identity::{KeyStore, OsKeyStore};
use aravan_core::net::{NetConfig, Network};
use aravan_core::sound::{NoSound, Sound};
use aravan_core::{Config, local};
use clap::Parser;

use crate::autostart::Autostart;

#[derive(Parser)]
#[command(name = "aravan", about = "ARAvan", version)]
pub struct Args {
    /// Имя профиля. Разные профили — это разные люди на одном компьютере
    #[arg(long, default_value = "main")]
    profile: String,
    /// Папка с историей
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Только этот компьютер, для тестов
    #[arg(long, hide = true, requires = "data_dir")]
    local: bool,
    /// Адрес другого устройства, для тестов
    #[arg(long, hide = true)]
    known: Vec<String>,
    /// Не открывать окно, остаться возле часов
    #[arg(long)]
    pub background: bool,
}

impl Args {
    pub fn autostart(&self) -> Autostart {
        match self.data_dir {
            // The next start would not know where this folder is.
            Some(_) => Autostart::none(),
            None => Autostart::of(&self.profile),
        }
    }

    /// Where files go when a person opens or saves them.
    pub fn downloads(&self) -> PathBuf {
        let dirs = directories::UserDirs::new();
        let folder = dirs.as_ref().and_then(|dirs| dirs.download_dir());
        folder.map_or_else(std::env::temp_dir, PathBuf::from)
    }

    pub fn config(self) -> Result<Config, String> {
        let data_dir = match self.data_dir {
            Some(dir) => dir,
            None => directories::BaseDirs::new()
                .ok_or("Не удалось найти папку для данных. Укажи её сам: --data-dir ПАПКА")?
                .data_local_dir()
                .join("ARAvan")
                .join(&self.profile),
        };
        let keys: Arc<dyn KeyStore> = match self.local {
            true => Arc::new(local::FileKeys(data_dir.join("keys"))),
            false => Arc::new(OsKeyStore {
                profile: self.profile,
            }),
        };
        let mut known = vec![];
        for text in &self.known {
            known.push(local::parse(text).ok_or_else(|| format!("Непонятный адрес: {text}"))?);
        }
        // Tests must not listen to the room they run in.
        let sound: Arc<dyn Sound> = match self.local {
            true => Arc::new(NoSound),
            false => Arc::new(aravan_media::System),
        };
        Ok(Config {
            data_dir,
            keys,
            sound,
            // Nobody sees them until the person shows one.
            screens: aravan_media::screen::Screens::system(),
            net: NetConfig {
                network: match self.local {
                    true => Network::Local,
                    false => Network::Internet { relay: None },
                },
                app: env!("CARGO_PKG_VERSION").into(),
                known,
                ..NetConfig::default()
            },
        })
    }
}
