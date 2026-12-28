//! Prepares releases. The owner makes a key with it, and GitHub checks, signs
//! and describes what it has built. See docs/guides/release.md.
#![forbid(unsafe_code)]

mod changes;
mod key;
mod licences;
mod page;
mod parcel;
mod project;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use semver::Version;

/// Where the closed half of the key is when a release is signed.
const KEY: &str = "ARAVAN_RELEASE_KEY";

#[derive(Parser)]
#[command(name = "aravan-release", about = "Готовит выпуски ARAvan")]
struct Args {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Сделать ключ, которым подписываются выпуски
    Key {
        /// Куда положить закрытую половину. Только не в репозиторий
        file: PathBuf,
    },
    /// Какая сейчас версия у программы
    Version,
    /// Всё ли готово к выпуску с таким тегом
    Check { tag: String },
    /// Текст для страницы выпуска: что скачать из этой папки и что нового
    Page { folder: PathBuf, version: Version },
    /// Подписать то, что лежит в папке. Ключ берётся из ARAVAN_RELEASE_KEY
    Seal { folder: PathBuf, version: Version },
    /// Собрать лицензии всего, из чего сделана программа
    Licences {
        /// Для какой системы, например x86_64-pc-windows-msvc
        #[arg(long)]
        platform: String,
        file: PathBuf,
    },
}

fn main() -> ExitCode {
    match run(Args::parse().task) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(task: Task) -> Result<(), String> {
    let root = project::root();
    let changes = || {
        let path = root.join("CHANGELOG.md");
        std::fs::read_to_string(path).map_err(|e| format!("CHANGELOG.md не прочитать: {e}"))
    };
    let keys = aravan_updates::keys::ours();
    match task {
        Task::Key { file } => {
            key::make(&file, &root)?;
            println!("{}", key::what_next(&file));
        }
        Task::Version => println!("{}", project::version()?),
        Task::Check { tag } => {
            changes::check(&tag, &project::version()?, &changes()?, &keys)?;
            println!("Всё готово к выпуску {tag}");
        }
        Task::Page { folder, version } => {
            let news = changes::news(&changes()?, &version)?;
            println!("{}", page::page(&folder, &news)?);
        }
        Task::Seal { folder, version } => {
            let key = std::env::var(KEY).map_err(|_| format!("В {KEY} нет ключа"))?;
            let news = changes::news(&changes()?, &version)?;
            parcel::seal(&folder, version, news, &key::read(&key)?, &keys)?;
        }
        Task::Licences { platform, file } => {
            let text = licences::gather(&platform)?;
            std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        }
    }
    Ok(())
}
