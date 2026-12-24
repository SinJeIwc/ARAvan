# Как участвовать

## Сборка и тесты

Нужен Rust (rustup подхватит версию из `rust-toolchain.toml`).

```sh
cargo test --workspace
```

## Правила

- Код попадает в `main` только через pull request, и его смотрит ещё один человек.
- Любое изменение формата протокола (`crates/protocol`) сопровождается правкой `docs/protocol.md`. Ломающие изменения возможны только со сменой мажорной версии протокола.
- Перед PR должны проходить `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` и `cargo test --workspace --all-features`.
