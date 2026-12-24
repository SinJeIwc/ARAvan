# Как участвовать

## Сборка и тесты

Нужен Rust (rustup подхватит версию из `rust-toolchain.toml`).

```sh
cargo test --workspace --all-features
```

## Правила

- Код попадает в `main` только через pull request, и его смотрит ещё один человек.
- Любое изменение формата протокола (`crates/protocol`) сопровождается правкой `docs/protocol.md`. Если упал тест `wire_format`, вы изменили сами байты: старые истории перестанут читаться. Ломающие изменения возможны только со сменой мажорной версии протокола.
- Перед PR должны проходить `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` и `cargo test --workspace --all-features`.
