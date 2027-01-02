//! ARAvan with a window. The window comes and goes, the program stays near the
//! clock, keeps the connection and tells about new messages.
#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod autostart;
mod diary;
mod engine;
mod fingers;
mod firewall;
mod notices;
mod program;
mod single;
mod taste;
mod tray;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use aravan_updates::home;
use clap::Parser as _;
use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::watch;

use crate::args::Args;
use crate::diary::Diary;
use crate::engine::{Computer, Engine, Reports, Source};
use crate::fingers::Keyboard;
use crate::program::Start;
use crate::single::{Call, Claim};

/// Before a program ends, it sends the last files, closes the history and says
/// goodbye to friends.
const LAST_WORDS: Duration = Duration::from_secs(90);

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// The programs of all these folders, at the same time.
fn leave(homes: &[PathBuf]) -> Result<(), String> {
    let gone = std::thread::scope(|scope| {
        let asked = homes
            .iter()
            .map(|home| scope.spawn(|| single::leave(home, LAST_WORDS)));
        let asked: Vec<_> = asked.collect();
        let mut gone = asked.into_iter().map(|asked| asked.join());
        gone.all(|gone| matches!(gone, Ok(Ok(true))))
    });
    match gone {
        true => Ok(()),
        false => Err("ARAvan ещё работает".into()),
    }
}

fn run() -> Result<(), String> {
    let args = Args::parse();
    if args.leave {
        return leave(&args.homes());
    }
    let (background, after_update) = (args.background, args.after_update);
    let computer = Computer {
        autostart: args.autostart(),
        fingers: Arc::new(Keyboard),
        firewall: Arc::new(firewall::System),
        downloads: args.downloads(),
        mind: args.mind()?,
    };
    let config = args.config()?;
    let door = match after_update {
        true => single::wait(&config.data_dir, LAST_WORDS),
        false => single::claim(&config.data_dir, !background),
    };
    let mut calls = match door {
        Ok(Claim::Second) => return Ok(()),
        Ok(Claim::First(calls)) => Some(calls),
        // Two programs cannot open one history anyway, the core sees to it.
        Err(_) => None,
    };
    let diary = Diary::begin();
    diary.expect_the_worst(config.data_dir.clone());
    let versions = Source::here(&config.data_dir);
    // Whatever goes wrong, it is not tried again right after it was done.
    if let Some(versions) = versions.as_ref().filter(|_| !after_update)
        && let Ok(Some(place)) = versions.put_on()
    {
        // It has taken a moment, and somebody may have come to the door.
        let call = calls.as_mut().and_then(|calls| calls.try_recv().ok());
        let is_asked_for = call == Some(Call::Show);
        if call == Some(Call::Leave) || home::start(place, &args::next_start(is_asked_for)).is_ok()
        {
            return Ok(());
        }
    }
    let taste = taste::read(&config.data_dir);
    let (notice, notices) = unbounded_channel();
    let (errand, errands) = unbounded_channel();
    let air = watch::Sender::default();
    let on_air = air.subscribe();
    let reports = Reports {
        notices: notice,
        errands: errand,
        air,
    };
    let engine = Engine::start(config, computer, diary, versions, reports);
    program::run(Start {
        taste,
        engine: engine.map_err(|e| e.to_string())?,
        notices,
        errands,
        on_air,
        calls,
        background,
    });
    Ok(())
}
