//! What cargo knows about this project.

use std::path::{Path, PathBuf};
use std::process::Command;

use semver::Version;
use serde_json::Value;

/// The program that people get.
pub const PROGRAM: &str = "aravan-desktop";

pub fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    here.ancestors().nth(2).unwrap_or(here).into()
}

pub fn metadata(args: &[&str]) -> Result<Value, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let answer = Command::new(cargo)
        .current_dir(root())
        .args(["metadata", "--format-version", "1", "--locked"])
        .args(args)
        .output()
        .map_err(|e| format!("cargo не запускается: {e}"))?;
    if !answer.status.success() {
        return Err(String::from_utf8_lossy(&answer.stderr).into());
    }
    serde_json::from_slice(&answer.stdout).map_err(|e| format!("cargo ответил непонятно: {e}"))
}

pub fn packages(metadata: &Value) -> impl Iterator<Item = &Value> {
    metadata["packages"].as_array().into_iter().flatten()
}

pub fn version() -> Result<Version, String> {
    let metadata = metadata(&["--no-deps"])?;
    let program = packages(&metadata).find(|package| package["name"] == PROGRAM);
    let version = program.and_then(|program| program["version"].as_str());
    let version = version.and_then(|version| version.parse().ok());
    version.ok_or_else(|| format!("У {PROGRAM} нет версии"))
}
