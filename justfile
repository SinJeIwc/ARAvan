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

# Tidy up our code; --all would go through vendor too
fmt:
    cargo fmt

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

# How fast the core is after years of talking; the numbers go to docs/measurements.md
years EVENTS="100000":
    cargo run --release -p aravan-core --features testkit --example years -- {{ EVENTS }}

# How fast a large file goes from one core to another; also for docs/measurements.md
film MEGABYTES="1024":
    cargo run --release -p aravan-core --features testkit --example film -- {{ MEGABYTES }}

# How long a voice goes from one friend to another; also for docs/measurements.md
talk:
    cargo run --release -p aravan-core --features testkit --example talk

# What a call costs the processor; also for docs/measurements.md
call:
    cargo run --release -p aravan-media --example call

# How long a picture goes from one screen to another; also for docs/measurements.md
show:
    cargo run --release -p aravan-media --features devices --example screen

# The same from friend to friend, over a line of so many megabits and with so many frames
cinema MEGABITS="" FPS="":
    cargo run --release -p aravan-core --features testkit --example cinema -- {{ MEGABITS }} {{ FPS }}

# The program itself; `just run --profile another` is another person
run *ARGS:
    cargo run --release -p aravan-desktop -- {{ ARGS }}

# The window with made-up friends, for working on how it looks; `--years` gives them a large album
look *ARGS:
    cargo run --release -p aravan-ui --example look -- {{ ARGS }}

# Make the key that releases are signed with; its closed half goes to FILE
release-key FILE:
    cargo run -p aravan-release -- key "{{ FILE }}"

# Is everything ready for a release? TAG is like v0.2.0
release-check TAG:
    cargo run -p aravan-release -- check {{ TAG }}
