use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use aravan_core::identity::{KeyStore, OsKeyStore};
use aravan_core::mind::{Mind, Ollama, USUAL_ADDRESS, USUAL_MODEL};
use aravan_core::net::{NetConfig, Network};
use aravan_core::sound::{NoSound, Sound};
use aravan_core::{Config, local, system_name};
use clap::Parser;

use crate::autostart::Autostart;

const AFTER_UPDATE: &str = "--after-update";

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
    /// Имя модели, которая делает сводку дня и отвечает на /bot
    #[arg(long, default_value = USUAL_MODEL)]
    model: String,
    /// Где на этом компьютере слушает Ollama с этой моделью
    #[arg(long, default_value = USUAL_ADDRESS)]
    model_address: String,
    /// Не открывать окно, остаться возле часов
    #[arg(long)]
    pub background: bool,
    /// Попросить программу закончить работу, в каком бы профиле она ни была
    #[arg(long)]
    pub leave: bool,
    /// Прошлая версия вот-вот закончит работу
    #[arg(long, hide = true)]
    pub after_update: bool,
}

/// What to start the next version with. The person is here if they have asked
/// for it.
pub fn next_start(is_asked_for: bool) -> Vec<OsString> {
    next(std::env::args_os().skip(1), is_asked_for)
}

fn next(args: impl Iterator<Item = OsString>, is_asked_for: bool) -> Vec<OsString> {
    let mut args: Vec<_> = args
        .filter(|arg| arg != AFTER_UPDATE && !(is_asked_for && arg == "--background"))
        .collect();
    args.push(AFTER_UPDATE.into());
    args
}

impl Args {
    pub fn autostart(&self) -> Autostart {
        match self.data_dir {
            // The next start would not know where this folder is.
            Some(_) => Autostart::none(),
            None => Autostart::of(&self.profile),
        }
    }

    /// The folders of all people on this computer, or the only one that was
    /// named.
    pub fn homes(&self) -> Vec<PathBuf> {
        if let Some(dir) = &self.data_dir {
            return vec![dir.clone()];
        }
        let folders = everybody().and_then(|all| std::fs::read_dir(all).ok());
        let folders = folders.into_iter().flatten().flatten();
        let folders = folders.map(|folder| folder.path());
        folders.filter(|path| path.is_dir()).collect()
    }

    /// Whoever answers the bot. The model is another program on this computer,
    /// and nothing of the talk leaves it.
    pub fn mind(&self) -> Result<Arc<dyn Mind>, String> {
        let ollama = Ollama::new(&self.model_address, &self.model);
        let ollama = ollama.ok_or_else(|| {
            format!(
                "Непонятный адрес модели: {}. Он должен начинаться с http:// и вести на этот \
                 компьютер, например {USUAL_ADDRESS}",
                self.model_address
            )
        })?;
        Ok(Arc::new(ollama))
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
            None => everybody()
                .ok_or("Не удалось найти папку для данных. Укажи её сам: --data-dir ПАПКА")?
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
            computer: system_name().into(),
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

/// Has a folder for every profile.
fn everybody() -> Option<PathBuf> {
    let dirs = directories::BaseDirs::new()?;
    Some(dirs.data_local_dir().join("ARAvan"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_version_is_started_like_this_one() {
        let after = |args: &[&str], is_asked_for| {
            let args = args.iter().map(OsString::from);
            let next = next(args, is_asked_for).into_iter();
            next.map(|arg| arg.into_string().unwrap())
                .collect::<Vec<_>>()
        };
        let by_itself = ["--background", "--profile", "main"];
        assert_eq!(
            after(&by_itself, false),
            ["--background", "--profile", "main", "--after-update"]
        );
        // The person sits before the window and waits for it to come back.
        assert_eq!(
            after(&by_itself, true),
            ["--profile", "main", "--after-update"]
        );
        assert_eq!(after(&["--after-update"], false), ["--after-update"]);
        // What we add can be read back.
        assert!(Args::parse_from(["aravan", AFTER_UPDATE]).after_update);
    }
}
