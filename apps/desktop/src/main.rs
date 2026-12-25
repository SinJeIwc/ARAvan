//! ARAvan with a window. The window comes and goes, the program stays near the
//! clock, keeps the connection and tells about new messages.
#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod args;
mod autostart;
mod engine;
mod notices;
mod program;
mod single;
mod theme;
mod tray;

use std::process::ExitCode;

use clap::Parser as _;
use tokio::sync::mpsc::unbounded_channel;

use crate::args::Args;
use crate::engine::Engine;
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
    let config = args.config()?;
    let calls = match single::claim(&config.data_dir, !background) {
        Ok(Claim::Second) => return Ok(()),
        Ok(Claim::First(calls)) => Some(calls),
        // Two programs cannot open one history anyway, the core sees to it.
        Err(_) => None,
    };
    let scheme = theme::read(&config.data_dir);
    let (send, notices) = unbounded_channel();
    let engine = Engine::start(config, autostart, send).map_err(|e| e.to_string())?;
    program::run(Start {
        scheme,
        engine,
        notices,
        calls,
        background,
    });
    Ok(())
}
