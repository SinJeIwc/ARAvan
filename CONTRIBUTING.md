# Как участвовать

## Сборка и тесты

Нужен Rust (rustup подхватит версию из `rust-toolchain.toml`).

```sh
cargo test --workspace --all-features
```

## Правила

- Код попадает в `main` только через pull request, и его смотрит ещё один человек.
- Любое изменение формата протокола (`crates/protocol`) сопровождается правкой `docs/protocol.md`. Если упал тест `wire_format`, вы изменили сами байты: старые истории перестанут читаться. Ломающие изменения возможны только со сменой мажорной версии протокола.
- Коммиты — в стиле [Conventional Commits](https://www.conventionalcommits.org/ru/v1.0.0/): `feat(core): …`, `fix(protocol): …`, `docs: …`. Подробнее в [AGENTS.md](AGENTS.md).
- Документы пишем простыми словами, как объясняли бы другу. Комментарий в коде нужен, только когда не видно «почему».
- Перед PR должны проходить `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings` и `cargo test --workspace --all-features`.
