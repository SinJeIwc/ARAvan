//! ARAvan with a window. The window comes and goes, the program stays near the
//! clock, keeps the connection and tells about new messages.
#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod autostart;
mod diary;
mod engine;
mod fingers;
mod notices;
mod program;
mod single;
mod taste;
mod tray;

use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser as _;
use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::watch;

use crate::args::Args;
use crate::diary::Diary;
use crate::engine::{Engine, Reports};
use crate::fingers::Keyboard;
use crate::program::Start;
use crate::single::Claim;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args = Args::parse();
    let background = args.background;
    let autostart = args.autostart();
    let downloads = args.downloads();
    let config = args.config()?;
    let calls = match single::claim(&config.data_dir, !background) {
        Ok(Claim::Second) => return Ok(()),
        Ok(Claim::First(calls)) => Some(calls),
        // Two programs cannot open one history anyway, the core sees to it.
        Err(_) => None,
    };
    let diary = Diary::begin();
    diary.expect_the_worst(config.data_dir.clone());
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
    let keyboard = Arc::new(Keyboard);
    let engine = Engine::start(config, autostart, keyboard, downloads, diary, reports);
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
