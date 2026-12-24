# ARAvan

A Discord replacement for one group of friends, 5 to 10 people. There is no server: devices talk to each other directly and everyone keeps the whole history.

## Layout

- `crates/protocol` – the rules: keys, events, who is in the group and what they may do. No network, disk or clock, and it builds to WASM.
- `crates/core` – key store, database, history, network. No window. Its layers, bottom to top: `identity`, `store`, `journal`, `view`, `net`, `api`. The journal knows nothing about the network, so its rules can be tested without one.
- `apps/cli` – a chat in the terminal, to try the network before there is a window.
- `docs/how-it-works.md` – the idea in plain words. Start here.
- `docs/protocol.md` – the exact format and rules.
- `docs/superpowers/specs` – what we are building and why.
- `docs/superpowers/plans` – the work, stage by stage.

## Commands

They live in the `justfile`: `just` lists them, `just check` is for before a pull request, `just test NAME` runs some of the tests. When calling cargo directly, pass `--all-features`, or some tests are silently skipped.

## Things that are easy to break

- If `wire_format` fails, you changed the bytes themselves, and old histories can no longer be read. That needs a new major protocol version.
- Every peer must come to the same conclusion about who is in the group. Be careful with `group.*`, `device.*` and `member.*` events and check `docs/protocol.md`.
- Whatever comes from the network is untrusted. Check the size and the signature before parsing. No input may cause a panic.
- An event goes to the disk first and to the network second.
- Keys, the recovery phrase, invite secrets and message texts never go to the logs.

## How we work

- Write a failing test first, then the code.
- `main` changes only through pull requests, and the owner merges them.
- No `unsafe`.
- A new dependency needs a reason in the pull request.
- When the code changes, the docs change with it.

## Writing

- Docs are in Russian, comments and commits in English.
- Write the way you would explain it to a friend. Full sentences, no buzzwords, no bold label at the start of every line. Use a table only for data that is really a table.
- Comment only when the code cannot say why. If a name needs a comment, find a better name.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/): `type(scope): summary`, imperative, up to 72 characters. Types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `chore`, `ci`. Scopes: `protocol`, `core`, `cli`, `ui`, `spec`. One commit is one finished thought; if the reason is not obvious, explain it in the body.
