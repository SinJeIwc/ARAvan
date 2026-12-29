# ARAvan

A Discord replacement for one group of friends, 5 to 10 people. There is no server: devices talk to each other directly and everyone keeps the whole history.

## Layout

`crates/protocol` is the rules, `crates/media` turns a voice or a screen into packets and back, `crates/core` is the engine that runs on every computer, `crates/words` says in plain Russian what went wrong in it, `crates/ui` is the screens, `crates/updates` finds and puts on new versions, `apps/*` is the programs that people start. `apps/release` and `pack` are for making releases. `vendor` is a library that we had to change; its README says how. Dependencies only point one way: apps use the core and the screens, the core uses the protocol and the media. The screens know nothing about the core or its files. They only read and write what the person has picked: a picture or a look.

Read `docs/architecture/README.md` before moving anything between them, `docs/architecture/core` before working on the core, `docs/architecture/window.md` before working on the window, `docs/architecture/updates.md` before touching updates or releases, and `docs/protocol` before touching formats or rules. The specification is in `docs/superpowers/specs`, the plans are in `docs/superpowers/plans`.

## Commands

They live in the `justfile`: `just` lists them, `just check` is for before a pull request, `just test NAME` runs some of the tests. When calling cargo directly, pass `--all-features`, or some tests are silently skipped.

## Things that are easy to break

- If `wire_format` fails, you changed the bytes themselves, and old histories can no longer be read. That needs a new major protocol version.
- Every peer must come to the same conclusion about who is in the group. Be careful with `group.*`, `device.*`, `member.*`, `role.*` and `invite.*` events and check `docs/protocol`.
- Whatever comes from the network is untrusted. Check the size and the signature before parsing. No input may cause a panic.
- An event goes to the disk first and to the network second.
- Text in the window has to be readable over any landscape, picture and colour. Screens contain no colours of their own, they take them from the theme.
- Keys, the recovery phrase, invite secrets and message texts never go to the logs.
- Nothing is put in the place of the program unless its signature, size and hash fit. Only the owner makes the release key, and its closed half is never in the repository.

## How we work

- Write a failing test first, then the code.
- `main` changes only through pull requests, and the owner merges them.
- No `unsafe`.
- A new dependency needs a reason in the pull request.
- When the code changes, the docs change with it. A new layer or a new app also goes into `docs/architecture`.

## Writing

- Docs are in Russian, comments and commits in English.
- Write the way you would explain it to a friend. Full sentences, no buzzwords, no bold label at the start of every line. Use a table only for data that is really a table.
- Comment only when the code cannot say why. If a name needs a comment, find a better name.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/): `type(scope): summary`, imperative, up to 72 characters. Types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `chore`, `ci`. Scopes: `protocol`, `media`, `core`, `words`, `updates`, `cli`, `ui`, `desktop`, `release`, `spec`. One commit is one finished thought; if the reason is not obvious, explain it in the body.
