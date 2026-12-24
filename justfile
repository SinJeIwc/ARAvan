set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

# Show what is here
default:
    @just --list

# Run this before opening a pull request
check: fmt lint test wasm

# All tests, or only those with NAME in their name
test NAME="":
    cargo test --workspace --all-features {{ NAME }}

lint:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

fmt:
    cargo fmt --all

# Install the chat in the terminal; after that run it as aravan-cli
install:
    cargo install --path apps/cli --locked

# The protocol has to build for the browser too
wasm:
    cargo build -p aravan-protocol --target wasm32-unknown-unknown

# Feed random bytes to a parser for a minute (Linux and macOS, needs cargo-fuzz)
[unix]
[working-directory: "crates/protocol"]
fuzz TARGET="content":
    cargo +nightly fuzz run {{ TARGET }} -- -max_total_time=60
