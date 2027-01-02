//! ARAvan without a window: a chat in the terminal, to try the network with a
//! friend before there is an interface.
#![forbid(unsafe_code)]

mod chat;
mod roles;
mod screen;
mod text;
mod voice;

use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use aravan_core::identity::{KeyStore, OsKeyStore};
use aravan_core::net::{NetConfig, Network};
use aravan_core::sound::{NoSound, Sound};
use aravan_core::{Config, Core, CoreError, Others, local, system_name};
use clap::{Parser, Subcommand};
use iroh::RelayUrl;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(about = "ARAvan в терминале", version)]
struct Args {
    /// Имя профиля. Разные профили — это разные люди на одном компьютере
    #[arg(long, default_value = "main")]
    profile: String,
    /// Папка с историей
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Куда сохранять файлы. По умолчанию в «Загрузки»
    #[arg(long, value_name = "ПАПКА")]
    save_to: Option<PathBuf>,
    /// Свой ретранслятор вместо публичных
    #[arg(long)]
    relay: Option<RelayUrl>,
    /// Только этот компьютер, для тестов
    #[arg(long, hide = true, requires = "data_dir")]
    local: bool,
    /// Адрес другого устройства, для тестов
    #[arg(long, hide = true)]
    known: Vec<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Создать группу
    Create {
        group: String,
        /// Как тебя зовут
        #[arg(long)]
        name: String,
    },
    /// Войти по приглашению
    Join {
        link: String,
        /// Как тебя зовут
        #[arg(long)]
        name: String,
    },
    /// Вернуться в группу на новом компьютере. Фразу спросят отдельно
    Recover {
        /// Ссылка, которую даёт друг командой /device
        link: String,
        /// Другие твои компьютеры остаются с тобой. Без этого они отключатся
        #[arg(long)]
        keep: bool,
    },
    /// Открыть чат
    Run,
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = Args::parse();
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("off"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(std::io::stderr().is_terminal())
        .with_writer(std::io::stderr)
        .init();
    match start(args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

async fn start(args: Args) -> Result<(), String> {
    let show_address = args.local;
    let mut input = chat::Input::new();
    let phrase = match &args.command {
        Command::Recover { .. } => {
            println!("Введи 24 слова в одну строку:");
            input.line().await.ok_or("Фраза не введена.")?
        }
        _ => String::new(),
    };
    let config = config(&args)?;
    let downloads = args.save_to.clone().unwrap_or_else(downloads);
    let started = match args.command {
        Command::Create { group, name } => Core::create(config, &group, &name).await.map(Some),
        Command::Join { link, name } => {
            println!("Ищу, кто сейчас в сети…");
            Core::join(config, &link, &name).await.map(Some)
        }
        Command::Recover { link, keep } => {
            println!("Ищу, кто сейчас в сети…");
            let others = match keep {
                true => Others::Kept,
                false => Others::Gone,
            };
            let core = Core::recover(config, &phrase, &link, others).await;
            core.map(Some)
        }
        Command::Run => Core::open(config).await,
    };
    let core = started
        .map_err(|e| text::explain(&e))?
        .ok_or(text::NO_GROUP)?;
    if show_address {
        println!("Адрес: {}", local::address(&core));
    }
    let result: Result<(), CoreError> = chat::run(&core, &mut input, downloads).await;
    core.stop().await;
    result.map_err(|e| text::explain(&e))
}

fn downloads() -> PathBuf {
    let dirs = directories::UserDirs::new();
    let folder = dirs.as_ref().and_then(|dirs| dirs.download_dir());
    folder.map_or_else(|| PathBuf::from("."), PathBuf::from)
}

fn config(args: &Args) -> Result<Config, String> {
    let data_dir = match &args.data_dir {
        Some(dir) => dir.clone(),
        None => directories::BaseDirs::new()
            .ok_or("Не удалось найти папку для данных. Укажи её сам: --data-dir ПАПКА")?
            .data_local_dir()
            .join("ARAvan")
            .join(&args.profile),
    };
    let keys: Arc<dyn KeyStore> = if args.local {
        Arc::new(local::FileKeys(data_dir.join("keys")))
    } else {
        Arc::new(OsKeyStore {
            profile: args.profile.clone(),
        })
    };
    let relay = args.relay.clone();
    let known: Result<_, _> = args
        .known
        .iter()
        .map(|text| local::parse(text).ok_or_else(|| format!("Непонятный адрес: {text}")))
        .collect();
    // Tests must not listen to the room they run in.
    let sound: Arc<dyn Sound> = match args.local {
        true => Arc::new(NoSound),
        false => Arc::new(aravan_media::System),
    };
    Ok(Config {
        data_dir,
        keys,
        sound,
        // Nobody sees them until the person shows one.
        screens: aravan_media::screen::Screens::system(),
        // The terminal looks for words only, so it does not spend the computer
        // on counting meanings. The window does that, and what it counts lies
        // in the same history.
        meaning: None,
        computer: system_name().into(),
        net: NetConfig {
            network: match args.local {
                true => Network::Local,
                false => Network::Internet { relay },
            },
            app: env!("CARGO_PKG_VERSION").into(),
            known: known?,
            ..NetConfig::default()
        },
    })
}
