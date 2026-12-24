# ARAvan: фундамент и протокол — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Поднять репозиторий (Rust workspace, CI, проверки безопасности зависимостей) и написать crate `aravan-protocol`: события, подписи, часы, приглашения, правила состава группы и прав, синхронизация. Всё покрыто тестами и собирается в WASM.

**Architecture:** `aravan-protocol` — чистая библиотека без сети, диска и системного времени: время и случайные байты передаёт вызывающий код. Состав группы считается сверткой управляющих событий в порядке `(hlc, id)`, поэтому у всех участников при одинаковом наборе событий получается одинаковый результат. Обычные события проверяются против этой свертки чистой функцией.

**Tech Stack:** Rust (edition 2024), serde + postcard, ed25519-dalek 3, blake3, bip39 2, data-encoding, thiserror 2, proptest, cargo-fuzz; GitHub Actions, cargo-deny, Dependabot.

**Spec:** `docs/superpowers/specs/2026-12-08-aravan-design.md` (разделы 7.1–7.4, 7.12, 7.14, 7.15).

## Место в общей очереди

ТЗ охватывает несколько независимых частей, поэтому планы идут по одному. Следующий план пишется, когда закончен предыдущий:

1. **Этот план:** репозиторий, CI, `aravan-protocol`. Начинается сразу и ни от кого не зависит.
2. Прототипы рисков (этап 0): видео 1440p60 в окне GPUI на macOS и Linux, звонок WebRTC через симметричный NAT и TURN, память ядра, разрешения macOS. Для них нужны друзья с macOS и Linux и друг в другой сети. На протокол они не влияют, поэтому их можно вести параллельно.
3. Ядро и оболочка (остаток этапа 1): `aravan-core` с iroh, ключи в хранилище системы, окно GPUI с треем, CSP.
4. Дальше по разделу 8 ТЗ: чат, голос, экран, файлы, node, полировка, телефоны.

## Global Constraints

- `aravan-protocol` не зависит от системы, сети и диска и собирается в WASM (7.1): никаких `std::time`, `std::fs`, сети и генераторов случайных чисел внутри crate.
- `#![forbid(unsafe_code)]` во всём crate: «код разбора сетевых данных пишется без `unsafe`» (7.15).
- Поля события: `{ v, id = BLAKE3(содержимое), group, author, device, seq, hlc, channel, kind, body, signature }` (7.3).
- Имена типов событий — ровно как в ТЗ: `message.create`, `message.edit`, `message.delete`, `reaction.add`, `reaction.remove`, `channel.create`, `channel.rename`, `channel.delete`, `member.add`, `member.remove`, `member.role`, `member.suspend`, `device.add`, `device.revoke`, `profile.update`, `file.announce`, `file.block`. Плюс новое в этом плане: `group.create`.
- Порядок — по `(hlc, id)`. При противоречащих изменениях состава побеждает событие с меньшим `(hlc, id)` (7.2).
- «Удалить последнего админа нельзя» (7.2).
- Приглашение: подписано админом, одноразовый секрет, срок по умолчанию 7 дней (7.2).
- События неизвестного типа сохраняются и передаются дальше, но не показываются (7.4).
- Ломающие изменения формата — только при смене мажорной версии протокола, с описанием в `docs/protocol.md` (7.4). Каждая задача дописывает свой раздел в `docs/protocol.md`.
- Всё входящее: «сначала подпись и лимиты размера, потом разбор содержимого» (7.15).
- Фраза восстановления — 24 слова (7.2).
- CI на каждый PR: `cargo fmt`, `clippy`, тесты (7.12), `cargo-deny`, Dependabot (7.15).
- Код попадает в `main` только через PR (7.14, 7.15): вся работа идёт в ветке `feat/protocol-foundation`, в конце открывается PR.
- Каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **Часы у друга сбиты на часы или дни, либо изменённый клиент шлёт событие «из будущего».** Порядок должен остаться одинаковым у всех, а свои часы не должны «уехать» вперёд. Тесты: `observe_ignores_remote_far_in_future` (задача 3), `future_hlc_orders_the_same_everywhere` (задача 7).
2. **Одно и то же событие приходит дважды, в разном порядке и с пропусками `seq`.** Состояние у всех одинаковое, дубли игнорируются, пропуск виден. Тесты: `any_delivery_order_gives_same_timeline` (задача 7), `advance_detects_duplicate_and_gap` (задача 9).
3. **Два админа одновременно удаляют друг друга.** Остаётся ровно один админ, у всех один и тот же. Тест: `concurrent_mutual_removal_keeps_exactly_one_admin` (задача 7).
4. **Одно приглашение одновременно использовали двое.** Принят только первый по `(hlc, id)`. Тест: `invite_admits_only_once` (задача 7).
5. **Изменённый клиент шлёт мусор:** огромное событие, обрезанные байты, устройство в содержимом не совпадает с устройством в конверте, слишком длинный текст. Должен быть отказ без паники. Тесты: задачи 4, 6 и 9, плюс фаззинг.

---

## Файлы

```
Cargo.toml                         # workspace
rust-toolchain.toml
deny.toml
.gitattributes  .gitignore
README.md  CONTRIBUTING.md
.github/workflows/ci.yml
.github/dependabot.yml
docs/protocol.md                   # описание формата, растёт с каждой задачей
crates/protocol/Cargo.toml
crates/protocol/src/lib.rs         # модули и реэкспорт
crates/protocol/src/version.rs     # версия протокола и совместимость
crates/protocol/src/ids.rs         # GroupId, UserId, DeviceId, EventId, ChannelId, BlobHash
crates/protocol/src/keys.rs        # UserKey, DeviceKey, DeviceCert, фраза
crates/protocol/src/hlc.rs         # гибридные логические часы
crates/protocol/src/event.rs       # EventContent, SignedEvent, VerifiedEvent
crates/protocol/src/invite.rs      # Invite, SignedInvite, Ticket
crates/protocol/src/body.rs        # Body и тела всех типов, лимиты
crates/protocol/src/testkit.rs     # Actor для тестов (feature "testkit")
crates/protocol/src/timeline.rs    # состав группы: свёртка управляющих событий
crates/protocol/src/verdict.rs     # права на обычные события
crates/protocol/src/sync.rs        # VersionVector, SyncMsg, пакеты
crates/protocol/fuzz/              # цели cargo-fuzz (вне workspace)
```

Тесты лежат в тех же файлах в `#[cfg(test)] mod tests`. Исключение — `timeline.rs`: его тесты в `crates/protocol/tests/timeline.rs`, им нужен `testkit`.

---

### Task 1: Инструменты, workspace, CI

**Files:**
- Create: `Cargo.toml`, `rust-toolchain.toml`, `deny.toml`, `.gitattributes`, `.gitignore`, `README.md`, `CONTRIBUTING.md`, `.github/workflows/ci.yml`, `.github/dependabot.yml`, `docs/protocol.md`
- Create: `crates/protocol/Cargo.toml`, `crates/protocol/src/lib.rs`, `crates/protocol/src/version.rs`

**Interfaces:**
- Produces: `ProtocolVersion { major: u16, minor: u16 }` (serde), `PROTOCOL_VERSION = ProtocolVersion { major: 1, minor: 0 }`, `enum Compat { Compatible, PeerOutdated, WeAreOutdated }`, `fn compat(ours: ProtocolVersion, theirs: ProtocolVersion) -> Compat`.

- [ ] **Step 1: Поставить инструменты (только с согласия владельца: это скачивание и установка программ)**

На компьютере владельца сейчас нет ни Rust, ни Node, ни инструментов сборки Microsoft. В PowerShell:

```powershell
winget install --id Rustlang.Rustup -e
```

Затем в новом окне:

```powershell
rustup default stable; rustup target add wasm32-unknown-unknown; rustup component add rustfmt clippy rust-analyzer
```

`rust-analyzer` нужен плагину `rust-analyzer-lsp` в Claude Code: с ним агент видит типы и ошибки прямо в коде.

Проверка: `cargo --version` печатает версию. Если на шаге 6 сборка падает с ошибкой «link.exe not found», нужно поставить Visual Studio Build Tools с нагрузкой «Desktop development with C++». Найти пакет: `winget search BuildTools`, взять самый новый `Microsoft.VisualStudio.*.BuildTools` и запустить с `--override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`. Это несколько гигабайт, поэтому сначала спросить владельца.

- [ ] **Step 2: Ветка**

Run: `git switch -c feat/protocol-foundation`

- [ ] **Step 3: Каркас workspace**

- `Cargo.toml`: `[workspace] resolver = "3"`, `members = ["crates/protocol"]`, `exclude = ["crates/protocol/fuzz"]`; `[workspace.package] edition = "2024"`.
- `rust-toolchain.toml`: `channel` — точная версия, которую печатает `rustc --version`; `components = ["rustfmt", "clippy"]`, `targets = ["wasm32-unknown-unknown"]`, `profile = "minimal"`.
- `crates/protocol/Cargo.toml`: `name = "aravan-protocol"`, `version = "0.1.0"`, `edition.workspace = true`, `publish = false`, `[features] testkit = []`, зависимость `serde = { version = "1", features = ["derive"] }`.
- `lib.rs`: `#![forbid(unsafe_code)]`, `pub mod version;`, реэкспорт `pub use version::*;`.
- `.gitattributes`: `* text=auto eol=lf`. `.gitignore`: `/target`, `crates/protocol/fuzz/target`, `crates/protocol/fuzz/corpus`, `crates/protocol/fuzz/artifacts`.
- `README.md`: одна фраза из раздела 1 ТЗ и ссылка на ТЗ. `CONTRIBUTING.md`: как собрать (`cargo test --workspace`), что код меняется только через PR с ревью ещё одного человека, что изменения протокола требуют правки `docs/protocol.md`.
- `docs/protocol.md`: заголовок, текущая версия `1.0` и пустые разделы: «Версии», «Идентификаторы и ключи», «Часы (HLC)», «Конверт события», «Приглашения», «Типы событий», «Состав группы», «Права на обычные события», «Синхронизация».

- [ ] **Step 4: Падающий тест** в `crates/protocol/src/version.rs`

```rust
#[cfg(test)]
mod tests {
    use super::*;
    fn v(major: u16, minor: u16) -> ProtocolVersion { ProtocolVersion { major, minor } }

    #[test]
    fn same_major_is_compatible() {
        assert_eq!(compat(v(1, 0), v(1, 7)), Compat::Compatible);
    }
    #[test]
    fn older_peer_major_is_outdated() {
        assert_eq!(compat(v(2, 0), v(1, 9)), Compat::PeerOutdated);
    }
    #[test]
    fn newer_peer_major_means_we_are_outdated() {
        assert_eq!(compat(v(1, 0), v(2, 0)), Compat::WeAreOutdated);
    }
}
```

- [ ] **Step 5: Run** `cargo test -p aravan-protocol` — Expected: ошибка компиляции, `compat` не найден.

- [ ] **Step 6: Реализовать `compat`** в `version.rs`. Совместимость определяется только по `major`.

- [ ] **Step 7: Проверка**

Run: `cargo test -p aravan-protocol; cargo fmt --all --check; cargo clippy --workspace --all-targets -- -D warnings; cargo build -p aravan-protocol --target wasm32-unknown-unknown`
Expected: 3 теста PASS, остальные команды без ошибок.

- [ ] **Step 8: CI и проверки зависимостей**

`.github/workflows/ci.yml` (на `pull_request` и `push` в `main`, всё на `ubuntu-latest`, чтобы экономить минуты приватного репозитория):

```yaml
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5
      - run: rustup show            # ставит toolchain из rust-toolchain.toml
      - uses: Swatinem/rust-cache@v2
      - run: cargo fmt --all --check
      - run: cargo clippy --workspace --all-targets -- -D warnings
      - run: cargo test --workspace --all-features
      - run: cargo build -p aravan-protocol --target wasm32-unknown-unknown
  deny:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5
      - uses: EmbarkStudios/cargo-deny-action@v2
```

`deny.toml`: `[advisories] yanked = "deny"`; `[licenses] allow = ["MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Unicode-3.0", "Zlib", "CC0-1.0", "MPL-2.0"]`, `private = { ignore = true }` (лицензия проекта ещё не выбрана); `[bans] multiple-versions = "warn"`; `[sources] unknown-registry = "deny"`, `unknown-git = "deny"`.

`.github/dependabot.yml`: экосистемы `cargo` (каталог `/`) и `github-actions` (каталог `/`), раз в неделю.

- [ ] **Step 9: Commit**

```bash
git add -A
git commit -m "chore: workspace, CI, cargo-deny, dependabot, protocol version"
```

---

### Task 2: Идентификаторы, ключи, фраза восстановления, сертификат устройства

**Files:**
- Create: `crates/protocol/src/ids.rs`, `crates/protocol/src/keys.rs`
- Modify: `crates/protocol/Cargo.toml` — добавить `ed25519-dalek = { version = "3", features = ["serde", "zeroize"] }`, `blake3 = "1"`, `bip39 = "2"`, `thiserror = "2"`
- Modify: `crates/protocol/src/lib.rs`, `docs/protocol.md` (раздел «Идентификаторы и ключи»)

**Interfaces:**
- Produces (ids.rs; все `Copy, Eq, Ord, Hash, Serialize, Deserialize`; `Debug` печатает первые 8 hex-символов):
  - `GroupId(pub [u8; 32])`, `fn GroupId::derive(creator: UserId, nonce: [u8; 16]) -> GroupId` = `blake3(b"aravan/group/v1\0" ‖ creator ‖ nonce)`;
  - `UserId(pub [u8; 32])` — открытый ключ пользователя;
  - `DeviceId(pub [u8; 32])` — открытый ключ устройства, он же ключ endpoint'а iroh;
  - `EventId(pub [u8; 32])`, `ChannelId(pub EventId)`: id канала — это id его события `channel.create`;
  - `BlobHash(pub [u8; 32])`.
- Produces (keys.rs):
  - `UserKey`: `from_seed([u8; 32])`, `seed() -> [u8; 32]`, `id() -> UserId`, `to_phrase() -> String`, `from_phrase(&str) -> Result<UserKey, KeyError>`, `certify(group: GroupId, device: DeviceId) -> DeviceCert`, `sign(domain: &[u8], msg: &[u8]) -> Signature`.
  - `DeviceKey`: `from_seed([u8; 32])`, `id() -> DeviceId`, `sign(domain: &[u8], msg: &[u8]) -> Signature`.
  - `struct DeviceCert { pub group: GroupId, pub user: UserId, pub device: DeviceId, pub sig: Signature }`, `fn verify(&self) -> bool`.
  - `fn verify_sig(key: &[u8; 32], domain: &[u8], msg: &[u8], sig: &Signature) -> bool`.
  - `enum KeyError { BadPhrase }`.
  - Константы доменов: `DOMAIN_DEVICE_CERT = b"aravan/device-cert/v1"`, `DOMAIN_EVENT = b"aravan/event/v1"`, `DOMAIN_INVITE = b"aravan/invite/v1"`. Подписывается `domain ‖ 0x00 ‖ msg`.

Фраза — это 24 слова BIP39 (английский словарь), которые напрямую кодируют 32-байтовый seed ключа пользователя. `Debug` для ключей печатает только id и никогда не печатает секрет.

- [ ] **Step 1: Падающие тесты** (в `keys.rs` и `ids.rs`)

```rust
#[test]
fn phrase_has_24_words_and_round_trips() {
    let k = UserKey::from_seed([7; 32]);
    let phrase = k.to_phrase();
    assert_eq!(phrase.split_whitespace().count(), 24);
    assert_eq!(UserKey::from_phrase(&phrase).unwrap().id(), k.id());
    let messy = format!("  {}  ", phrase.to_uppercase().replace(' ', "   "));
    assert_eq!(UserKey::from_phrase(&messy).unwrap().id(), k.id());
}

#[test]
fn phrase_with_wrong_checksum_is_rejected() {
    let mut words: Vec<String> = UserKey::from_seed([7; 32]).to_phrase()
        .split(' ').map(String::from).collect();
    words[23] = if words[23] == "abandon" { "ability".into() } else { "abandon".into() };
    assert_eq!(UserKey::from_phrase(&words.join(" ")).unwrap_err(), KeyError::BadPhrase);
}

#[test]
fn device_cert_verifies_and_detects_tampering() {
    let user = UserKey::from_seed([1; 32]);
    let cert = user.certify(GroupId([9; 32]), DeviceKey::from_seed([2; 32]).id());
    assert!(cert.verify());
    let mut forged = cert.clone();
    forged.device = DeviceKey::from_seed([3; 32]).id();
    assert!(!forged.verify());
}

#[test]
fn debug_does_not_leak_secret() {
    let k = UserKey::from_seed([0xAB; 32]);
    assert!(!format!("{k:?}").to_lowercase().contains("abababab"));
}

#[test]
fn group_id_depends_on_creator_and_nonce() {
    let (a, b) = (UserKey::from_seed([1; 32]).id(), UserKey::from_seed([2; 32]).id());
    assert_eq!(GroupId::derive(a, [0; 16]), GroupId::derive(a, [0; 16]));
    assert_ne!(GroupId::derive(a, [0; 16]), GroupId::derive(b, [0; 16]));
    assert_ne!(GroupId::derive(a, [0; 16]), GroupId::derive(a, [1; 16]));
}
```

Чтобы тест `debug_does_not_leak_secret` проверял по делу, seed `[0xAB; 32]` не должен случайно совпадать с началом открытого ключа (практически невозможно).

- [ ] **Step 2: Run** `cargo test -p aravan-protocol` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** `ids.rs` и `keys.rs` по Interfaces. Фраза: `bip39::Mnemonic::from_entropy(&seed)` и `Mnemonic::parse_normalized(&lowercase_single_spaced)` → `to_entropy()`.
- [ ] **Step 4: Run** `cargo test -p aravan-protocol` — Expected: PASS. Затем `cargo clippy --workspace --all-targets -- -D warnings` и сборка под WASM, как в задаче 1.
- [ ] **Step 5: Commit** `feat(protocol): ids, user/device keys, recovery phrase, device cert`

---

### Task 3: Гибридные логические часы

**Files:**
- Create: `crates/protocol/src/hlc.rs`
- Modify: `lib.rs`, `docs/protocol.md` (раздел «Часы (HLC)»)

**Interfaces:**
- Produces: `struct Hlc { pub ms: u64, pub c: u32 }` (`Copy, Ord, Default, Serialize, Deserialize`; порядок: сначала `ms`, потом `c`). `const MAX_CLOCK_SKEW_MS: u64 = 60_000`. `struct HlcClock` с методами `new()`, `tick(&mut self, now_ms: u64) -> Hlc`, `observe(&mut self, remote: Hlc, now_ms: u64)`.

`tick`: если `now_ms > last.ms`, то `Hlc { ms: now_ms, c: 0 }`, иначе `Hlc { ms: last.ms, c: last.c + 1 }`. `observe`: если `remote.ms > now_ms + MAX_CLOCK_SKEW_MS`, ничего не делает (защита от «будущего»), иначе `last = max(last, remote)`. Отвергать события по часам нельзя: решение зависело бы от часов получателя, и участники разошлись бы. Поэтому часы только защищают себя.

- [ ] **Step 1: Падающие тесты**

```rust
#[test]
fn tick_is_strictly_increasing_even_if_wall_clock_goes_back() {
    let mut c = HlcClock::new();
    let a = c.tick(1_000);
    let b = c.tick(900);
    let d = c.tick(900);
    assert!(a < b && b < d);
    assert_eq!(b, Hlc { ms: 1_000, c: 1 });
}

#[test]
fn observe_moves_clock_past_remote() {
    let mut c = HlcClock::new();
    c.observe(Hlc { ms: 5_000, c: 3 }, 1_000);
    assert!(c.tick(1_000) > Hlc { ms: 5_000, c: 3 });
}

#[test]
fn observe_ignores_remote_far_in_future() {
    let mut c = HlcClock::new();
    c.observe(Hlc { ms: 1_000 + MAX_CLOCK_SKEW_MS + 1, c: 0 }, 1_000);
    assert_eq!(c.tick(1_000), Hlc { ms: 1_000, c: 0 });
}
```

- [ ] **Step 2: Run** `cargo test -p aravan-protocol hlc` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** `hlc.rs`.
- [ ] **Step 4: Run** `cargo test -p aravan-protocol hlc` — Expected: 3 PASS.
- [ ] **Step 5: Commit** `feat(protocol): hybrid logical clock with skew guard`

---

### Task 4: Конверт события, подпись, лимиты, фаззинг

**Files:**
- Create: `crates/protocol/src/event.rs`
- Create: `crates/protocol/fuzz/Cargo.toml`, `crates/protocol/fuzz/fuzz_targets/signed_event.rs`
- Modify: `crates/protocol/Cargo.toml` — добавить `postcard = { version = "1", features = ["use-std"] }`
- Modify: `lib.rs`, `.github/workflows/ci.yml` (задание `fuzz`), `docs/protocol.md` (раздел «Конверт события»)

**Interfaces:**
- Consumes: `DeviceKey::sign`, `verify_sig`, `DOMAIN_EVENT` (задача 2), `Hlc` (задача 3).
- Produces:
  - `const EVENT_SCHEMA_V: u16 = 1`, `const MAX_EVENT_BYTES: usize = 64 * 1024`, `const MAX_KIND_BYTES: usize = 64`.
  - `struct EventContent { pub v: u16, pub group: GroupId, pub author: UserId, pub device: DeviceId, pub seq: u64, pub hlc: Hlc, pub channel: Option<ChannelId>, pub kind: String, pub body: Vec<u8> }` (`Clone, PartialEq, Debug, Serialize, Deserialize`).
  - `struct SignedEvent { pub device: DeviceId, pub sig: Signature, pub content: Vec<u8> }` — это то, что идёт по сети и хранится. `content` = `postcard(EventContent)`.
  - `SignedEvent::sign(content: &EventContent, key: &DeviceKey) -> Result<SignedEvent, EventError>`; `to_bytes(&self) -> Vec<u8>`; `from_bytes(&[u8]) -> Result<SignedEvent, EventError>`; `verify(&self) -> Result<VerifiedEvent, EventError>`.
  - `struct VerifiedEvent { pub id: EventId, pub content: EventContent, pub raw: SignedEvent }`, `fn order_key(&self) -> OrderKey`.
  - `type OrderKey = (Hlc, EventId)`.
  - `enum EventError { TooLarge, BadSignature, Malformed, DeviceMismatch, KindTooLong }` (`PartialEq, Debug`).
  - `id = EventId(blake3(content))`, подпись = `DeviceKey::sign(DOMAIN_EVENT, &id.0)`.

Порядок в `verify` фиксирован (7.15): (1) `content.len() <= MAX_EVENT_BYTES`, иначе `TooLarge`; (2) подпись ключом `self.device`, иначе `BadSignature`; (3) postcard-разбор, иначе `Malformed`; (4) `content.device == self.device`, иначе `DeviceMismatch`; (5) `kind.len() <= MAX_KIND_BYTES`, иначе `KindTooLong`. `sign` отказывает с `DeviceMismatch`, если `key.id() != content.device`, и с `TooLarge`, если закодированное содержимое больше лимита. Для теста на несовпадение устройств нужен `pub(crate) fn sign_raw(content: Vec<u8>, key: &DeviceKey) -> SignedEvent` без проверок.

- [ ] **Step 1: Падающие тесты** (в `event.rs`; `sample()` строит `EventContent` с `kind = "message.create"`, `seq = 1`, `hlc = Hlc { ms: 1, c: 0 }`, `body = vec![1, 2, 3]`)

```rust
#[test]
fn signed_event_round_trips_through_bytes() {
    let (user, dev) = (UserKey::from_seed([1; 32]), DeviceKey::from_seed([2; 32]));
    let c = sample(&user, &dev);
    let s = SignedEvent::sign(&c, &dev).unwrap();
    let v = SignedEvent::from_bytes(&s.to_bytes()).unwrap().verify().unwrap();
    assert_eq!(v.content, c);
    assert_eq!(v.id, EventId(*blake3::hash(&s.content).as_bytes()));
}

#[test]
fn tampered_content_fails_signature() {
    let (user, dev) = (UserKey::from_seed([1; 32]), DeviceKey::from_seed([2; 32]));
    let mut s = SignedEvent::sign(&sample(&user, &dev), &dev).unwrap();
    s.content[5] ^= 1;
    assert_eq!(s.verify().unwrap_err(), EventError::BadSignature);
}

#[test]
fn oversized_content_is_rejected_before_signature_check() {
    let s = SignedEvent {
        device: DeviceKey::from_seed([2; 32]).id(),
        sig: Signature::from_bytes(&[0; 64]),
        content: vec![0; MAX_EVENT_BYTES + 1],
    };
    assert_eq!(s.verify().unwrap_err(), EventError::TooLarge);
}

#[test]
fn content_device_must_match_envelope_device() {
    let (user, dev, other) = (UserKey::from_seed([1; 32]), DeviceKey::from_seed([2; 32]), DeviceKey::from_seed([3; 32]));
    let c = sample(&user, &other);
    assert_eq!(SignedEvent::sign(&c, &dev).unwrap_err(), EventError::DeviceMismatch);
    let forged = SignedEvent::sign_raw(postcard::to_stdvec(&c).unwrap(), &dev);
    assert_eq!(forged.verify().unwrap_err(), EventError::DeviceMismatch);
}

#[test]
fn garbage_bytes_do_not_panic() {
    for len in 0..300 {
        let _ = SignedEvent::from_bytes(&vec![0xAB; len]).and_then(|s| s.verify());
    }
}

#[test]
fn order_key_sorts_by_hlc_then_id() {
    // e1, e2: hlc {ms: 5, c: 0}, разный seq (значит, разный id); e3: hlc {ms: 6, c: 0}
    let mut v = vec![e3.clone(), e2.clone(), e1.clone()];
    v.sort_by_key(|e| e.order_key());
    let (lo, hi) = if e1.id < e2.id { (&e1, &e2) } else { (&e2, &e1) };
    assert_eq!([v[0].id, v[1].id, v[2].id], [lo.id, hi.id, e3.id]);
}
```

- [ ] **Step 2: Run** `cargo test -p aravan-protocol event` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** `event.rs` по Interfaces.
- [ ] **Step 4: Run** `cargo test -p aravan-protocol event` — Expected: 6 PASS.
- [ ] **Step 5: Фаззинг.** `fuzz/Cargo.toml`: пакет `aravan-protocol-fuzz`, `publish = false`, `[package.metadata] cargo-fuzz = true`, зависимости `libfuzzer-sys = "0.4"` и `aravan-protocol = { path = ".." }`, `[[bin]] name = "signed_event"`. Цель: `if let Ok(e) = SignedEvent::from_bytes(data) { let _ = e.verify(); }`. В `ci.yml` добавить задание:

```yaml
  fuzz:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v5
      - run: rustup toolchain install nightly --profile minimal
      - run: cargo +nightly install cargo-fuzz --locked
      - run: cargo +nightly fuzz run signed_event -- -max_total_time=60
        working-directory: crates/protocol
```

На Windows cargo-fuzz локально может не работать: фаззинг проверяется в CI.

- [ ] **Step 6: Commit** `feat(protocol): signed event envelope, size limits, fuzz target`

---

### Task 5: Приглашения и ссылка `aravan://join/`

**Files:**
- Create: `crates/protocol/src/invite.rs`
- Modify: `Cargo.toml` crate — `data-encoding = "2"`; `lib.rs`; `docs/protocol.md` (раздел «Приглашения»)

**Interfaces:**
- Consumes: `UserKey::sign`, `verify_sig`, `DOMAIN_INVITE`, ids (задача 2), `Hlc` (задача 3).
- Produces:
  - `const INVITE_TTL_MS: u64 = 7 * 24 * 60 * 60 * 1000` (7 дней, 7.2), `const MAX_INVITE_PEERS: usize = 8`.
  - `struct Invite { pub group: GroupId, pub admin: UserId, pub issued: Hlc, pub expires_ms: u64, pub secret_hash: [u8; 32], pub peers: Vec<DeviceId> }`.
  - `struct SignedInvite { pub invite: Invite, pub sig: Signature }`: `verify_sig(&self) -> bool`, `secret_matches(&self, secret: &[u8; 32]) -> bool`, `id(&self) -> [u8; 32]` (= `blake3(postcard(invite))`).
  - `struct Ticket { pub invite: SignedInvite, pub secret: [u8; 32] }`: `new(admin: &UserKey, group: GroupId, issued: Hlc, peers: Vec<DeviceId>, secret: [u8; 32]) -> Result<Ticket, InviteError>`, `to_link(&self) -> String`, `from_link(&str) -> Result<Ticket, InviteError>`.
  - `enum InviteError { Malformed, TooManyPeers }`.

`peers` — устройства нескольких участников, а не только пригласившего (7.2). `expires_ms = issued.ms + INVITE_TTL_MS`. `secret_hash = blake3(secret)`. Ссылка: `"aravan://join/" + BASE64URL_NOPAD(postcard(Ticket))`. Секрет создаёт вызывающий код (в протоколе нет генератора случайных чисел). Срок действия и одноразовость проверяются в задаче 7: решение должно зависеть только от событий, а не от часов получателя.

- [ ] **Step 1: Падающие тесты**

```rust
fn ticket() -> Ticket {
    Ticket::new(&UserKey::from_seed([1; 32]), GroupId([9; 32]), Hlc { ms: 1_000, c: 0 },
        vec![DeviceKey::from_seed([2; 32]).id()], [5; 32]).unwrap()
}

#[test]
fn invite_link_round_trips() {
    let t = ticket();
    let link = t.to_link();
    assert!(link.starts_with("aravan://join/"));
    assert_eq!(Ticket::from_link(&link).unwrap(), t);
}

#[test]
fn invite_expires_after_7_days() {
    assert_eq!(ticket().invite.invite.expires_ms, 1_000 + 604_800_000);
}

#[test]
fn forged_invite_fails_signature() {
    let mut t = ticket();
    assert!(t.invite.verify_sig());
    t.invite.invite.group = GroupId([0; 32]);
    assert!(!t.invite.verify_sig());
}

#[test]
fn secret_must_match_hash() {
    let t = ticket();
    assert!(t.invite.secret_matches(&[5; 32]));
    assert!(!t.invite.secret_matches(&[6; 32]));
}

#[test]
fn bad_links_are_errors_not_panics() {
    assert!(Ticket::from_link("aravan://join/!!!").is_err());
    assert!(Ticket::from_link("https://example.com").is_err());
    assert!(Ticket::from_link("aravan://join/").is_err());
}

#[test]
fn too_many_peers_is_rejected() {
    let peers = (0..9u8).map(|i| DeviceKey::from_seed([i; 32]).id()).collect();
    assert_eq!(Ticket::new(&UserKey::from_seed([1; 32]), GroupId([9; 32]), Hlc::default(), peers, [5; 32]).unwrap_err(),
        InviteError::TooManyPeers);
}
```

`from_link` тоже проверяет `peers.len() <= MAX_INVITE_PEERS`.

- [ ] **Step 2: Run** `cargo test -p aravan-protocol invite` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** `invite.rs`.
- [ ] **Step 4: Run** `cargo test -p aravan-protocol invite` — Expected: 6 PASS.
- [ ] **Step 5: Commit** `feat(protocol): signed one-time invites and join links`

---

### Task 6: Типы событий, тела, лимиты и тестовый набор

**Files:**
- Create: `crates/protocol/src/body.rs`, `crates/protocol/src/testkit.rs`
- Modify: `lib.rs` (`#[cfg(any(test, feature = "testkit"))] pub mod testkit;`), `event.rs` (конструктор), `docs/protocol.md` (раздел «Типы событий»: таблица вида «тип → поля тела → в каком канале»)

**Interfaces:**
- Consumes: всё из задач 2–5.
- Produces (body.rs; все тела `Clone, PartialEq, Debug, Serialize, Deserialize`):

```rust
pub enum Role { Member, Admin }
pub enum ChannelKind { Text, Voice }
pub enum Admission { ByAdmin, Invite { invite: SignedInvite, secret: [u8; 32] } }

pub enum Body {
    GroupCreate { nonce: [u8; 16], name: String, cert: DeviceCert },
    DeviceAdd { cert: DeviceCert },
    DeviceRevoke { device: DeviceId, last_valid_seq: u64 },
    MemberAdd { user: UserId, via: Admission },
    MemberRemove { user: UserId },
    MemberRole { user: UserId, role: Role },
    MemberSuspend { user: UserId, suspended: bool },
    ChannelCreate { name: String, kind: ChannelKind },
    ChannelRename { name: String },
    ChannelDelete,
    MessageCreate { text: String, reply_to: Option<EventId>, mentions: Vec<UserId>, attachments: Vec<EventId> },
    MessageEdit { target: EventId, text: String },
    MessageDelete { target: EventId },
    ReactionAdd { target: EventId, emoji: String },
    ReactionRemove { target: EventId, emoji: String },
    ProfileUpdate { name: String, avatar: Option<BlobHash> },
    FileAnnounce { hash: BlobHash, name: String, size: u64, mime: String, preview: Option<BlobHash> },
    FileBlock { hash: BlobHash },
    Unknown,
}
```

  - `const KINDS: [&str; 18]` — имена в порядке вариантов (`Unknown` не входит).
  - `Body::encode(&self) -> Result<(&'static str, Vec<u8>), BodyError>` (`Unknown` → `BodyError::NotEncodable`); `Body::decode(kind: &str, v: u16, bytes: &[u8]) -> Result<Body, BodyError>`; `Body::is_control(&self) -> bool` (истина для `group.create`, `device.*`, `member.*`).
  - `enum BodyError { Malformed, Limit(&'static str), NotEncodable }`.
  - Лимиты: `MAX_TEXT_BYTES = 16 * 1024`, `MAX_NAME_BYTES = 128` (группа, канал, профиль), `MAX_FILE_NAME_BYTES = 255`, `MAX_MIME_BYTES = 128`, `MAX_EMOJI_BYTES = 32`, `MAX_MENTIONS = 50`, `MAX_ATTACHMENTS = 10`. Нарушение даёт `Limit(<имя поля>)` и при `encode`, и при `decode`.
  - Неизвестный `kind` или `v != EVENT_SCHEMA_V` → `Ok(Body::Unknown)` (7.4). Изменение полей тела в будущем делается новым `v`: старые клиенты такие события хранят и пересылают, но не показывают.
  - В event.rs: `EventContent::new(group, author: UserId, device: DeviceId, seq: u64, hlc: Hlc, channel: Option<ChannelId>, body: &Body) -> Result<EventContent, BodyError>` и `VerifiedEvent::body(&self) -> Result<Body, BodyError>`.
- Produces (testkit.rs, для тестов этого crate и позже для `aravan-core`):
  - `struct Actor { pub user: UserKey, pub device: DeviceKey, /* seq, clock */ }`;
  - `Actor::new(user_seed: u8, device_seed: u8) -> Actor`;
  - `emit(&mut self, group: GroupId, channel: Option<ChannelId>, body: Body, now_ms: u64) -> VerifiedEvent` (seq + 1, `hlc = clock.tick(now_ms)`, подписать, проверить);
  - `emit_at(&mut self, group, channel, body, hlc: Hlc) -> VerifiedEvent` (точный hlc для тестов на ничью);
  - `create_group(&mut self, now_ms: u64) -> (GroupId, VerifiedEvent)` (`nonce = [user_seed; 16]`, имя `"test"`);
  - `add_device(&mut self, group: GroupId, now_ms: u64) -> VerifiedEvent` (`device.add` с сертификатом).

- [ ] **Step 1: Падающие тесты** (в `body.rs`; `sample_bodies()` — по одному заполненному телу каждого из 18 типов)

```rust
#[test]
fn every_kind_round_trips() {
    for body in sample_bodies() {
        let (kind, bytes) = body.encode().unwrap();
        assert_eq!(Body::decode(kind, EVENT_SCHEMA_V, &bytes).unwrap(), body);
    }
}

#[test]
fn kind_names_match_spec() {
    assert_eq!(KINDS, ["group.create", "device.add", "device.revoke", "member.add", "member.remove",
        "member.role", "member.suspend", "channel.create", "channel.rename", "channel.delete",
        "message.create", "message.edit", "message.delete", "reaction.add", "reaction.remove",
        "profile.update", "file.announce", "file.block"]);
}

#[test]
fn unknown_kind_or_newer_schema_is_unknown() {
    assert_eq!(Body::decode("poll.create", EVENT_SCHEMA_V, &[1, 2]).unwrap(), Body::Unknown);
    let (kind, bytes) = sample_bodies()[10].encode().unwrap();
    assert_eq!(Body::decode(kind, EVENT_SCHEMA_V + 1, &bytes).unwrap(), Body::Unknown);
}

#[test]
fn limits_are_enforced() {
    let long = Body::MessageCreate { text: "a".repeat(MAX_TEXT_BYTES + 1), reply_to: None, mentions: vec![], attachments: vec![] };
    assert_eq!(long.encode().unwrap_err(), BodyError::Limit("text"));
    let name = Body::FileAnnounce { hash: BlobHash([0; 32]), name: "я".repeat(200), size: 1, mime: "x/y".into(), preview: None };
    assert_eq!(name.encode().unwrap_err(), BodyError::Limit("name"));
}

#[test]
fn control_kinds_are_flagged() {
    assert!(Body::MemberRemove { user: UserId([0; 32]) }.is_control());
    assert!(!Body::FileBlock { hash: BlobHash([0; 32]) }.is_control());
}
```

Плюс тест в `testkit.rs`: `actor_emits_increasing_seq_and_valid_signatures` — два `emit` подряд дают `seq` 1 и 2, а `raw.verify()` успешен.

- [ ] **Step 2: Run** `cargo test -p aravan-protocol body testkit` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** `body.rs`, конструктор в `event.rs`, `testkit.rs`. Для `decode` проверка лимитов идёт после postcard-разбора, но до возврата значения. Размер всего тела уже ограничен `MAX_EVENT_BYTES` (задача 4).
- [ ] **Step 4: Run** `cargo test -p aravan-protocol --all-features` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(protocol): typed event bodies, limits, testkit`

---

### Task 7: Состав группы — свёртка управляющих событий

**Files:**
- Create: `crates/protocol/src/timeline.rs`, `crates/protocol/tests/timeline.rs`
- Modify: `lib.rs`; `Cargo.toml` crate: `[dev-dependencies] proptest = "1"` и `[[test]] name = "timeline"`, `required-features = ["testkit"]`; `testkit.rs` (добавить `two_member_group`); `docs/protocol.md` (раздел «Состав группы» — таблица правил ниже)

**Interfaces:**
- Consumes: `VerifiedEvent`, `OrderKey`, `Body`, `Role`, `Admission`, `SignedInvite` (задачи 4–6).
- Produces:
  - `enum Status { NotMember, Active(Role), Suspended(Role) }`;
  - `enum Reject { WrongGroup, NoGroup, BadGenesis, NotMember, NotAdmin, Suspended, BadDevice, AlreadyMember, LastAdmin, AdminCannotBeSuspended, BadInvite, InviteExpired, InviteUsed, NotAuthor, NoChannel, ChannelNotAllowed, BadBody }` (используется и в задаче 8);
  - `struct Member { pub role: Role, pub suspended: bool, pub devices: BTreeMap<DeviceId, Option<u64>> }` (значение — `last_valid_seq`, если устройство отозвано);
  - `Timeline::build(group: GroupId, events: &[VerifiedEvent]) -> Timeline` — принимает любые события, учитывает только управляющие (`is_control`), убирает дубли по `id`, сортирует по `order_key()`;
  - `members(&self) -> &BTreeMap<UserId, Member>` — состояние после всех событий;
  - `status_at(&self, user: &UserId, at: &OrderKey) -> Status` — статус с учётом только изменений строго раньше `at`;
  - `device_ok(&self, user: &UserId, device: &DeviceId, seq: u64) -> bool` — устройство зарегистрировано этим пользователем и (не отозвано или `seq <= last_valid_seq`);
  - `control_verdict(&self, id: &EventId) -> Option<Result<(), Reject>>`.

**Правила свёртки** (события по порядку `(hlc, id)`; принятое меняет состояние с позиции этого события):

| Событие | Кто может | Условия |
|---|---|---|
| `group.create` | любой, только первым | `seq == 1`; `GroupId::derive(author, nonce) == group`; `cert` верен, `cert.user == author`, `cert.device == device`, `cert.group == group`; группы ещё нет. Автор становится админом, устройство регистрируется |
| `device.add` | сам участник (активный или приостановленный) | `seq == 1` этого устройства; `cert` верен и совпадает с автором, устройством и группой; устройство ещё не зарегистрировано |
| `device.revoke` | владелец устройства или активный админ | устройство зарегистрировано; `last_valid_seq = min(прежнее, новое)` |
| `member.add` + `ByAdmin` | активный админ | `user` не участник |
| `member.add` + `Invite` | любой активный участник | подпись приглашения верна; `invite.group == group`; `invite.admin` — активный админ в этой позиции; `hlc.ms <= invite.expires_ms`; `secret_matches`; приглашение с этим `id()` раньше не использовано; `user` не участник |
| `member.remove` | активный админ или сам `user` (выход) | `user` участник; после изменения остаётся хотя бы один админ |
| `member.role` | активный админ | `user` участник; после изменения остаётся хотя бы один админ |
| `member.suspend` | активный админ | `user` участник и не админ |

Общее для всех, кроме `group.create`: группа уже есть (`NoGroup`), `content.group == group` (`WrongGroup`), автор — участник (`NotMember`), приостановленный автор может только `device.add` и `device.revoke` своих устройств (`Suspended`), `device_ok(author, device, seq)` (`BadDevice`; для `device.add` вместо этого проверка `seq == 1`). Тело не разбирается → `BadBody`. Повторное добавление удалённого участника разрешено.

- [ ] **Step 1: Падающие тесты** (в `tests/timeline.rs`, через `testkit::Actor`)

Сценарий-основа — `testkit::two_member_group() -> (GroupId, Actor, Actor, Vec<VerifiedEvent>)`: Аня (`Actor::new(1, 1)`) создаёт группу в `ms = 1_000` и добавляет Борю (`Actor::new(2, 2)`) через `ByAdmin`, Боря делает `add_device`. Задача 8 использует ту же функцию.

```rust
#[test] fn creator_becomes_admin()                           // members()[аня].role == Admin
#[test] fn admin_adds_member_and_member_adds_device()          // Боря Active(Member), его устройство device_ok(.., 1)
#[test] fn non_admin_cannot_add_member()                      // Боря добавляет Васю → Some(Err(NotAdmin))
#[test] fn last_admin_cannot_be_removed_or_demoted()          // Аня убирает/понижает себя → Err(LastAdmin)
#[test] fn concurrent_mutual_removal_keeps_exactly_one_admin()
#[test] fn invite_admits_only_once()
#[test] fn expired_invite_is_rejected()                        // member.add с hlc.ms = expires_ms + 1 → Err(InviteExpired)
#[test] fn invite_from_demoted_admin_is_rejected()             // админ понижен раньше, чем использовано его приглашение → Err(BadInvite)
#[test] fn revoked_device_is_cut_after_last_valid_seq()        // device_ok(.., 3) == true, (.., 4) == false
#[test] fn recovery_adds_new_device_and_revokes_old()          // тот же UserKey, новый DeviceKey: device.add + device.revoke
#[test] fn suspended_member_can_only_manage_own_devices()
#[test] fn future_hlc_orders_the_same_everywhere()
```

Ключевые проверки, которые нельзя оставить на усмотрение:

```rust
#[test]
fn concurrent_mutual_removal_keeps_exactly_one_admin() {
    // Аня делает Борю админом. Затем оба в один и тот же hlc {ms: 5_000, c: 0} удаляют друг друга (emit_at).
    let t = Timeline::build(g, &events);
    let admins: Vec<_> = t.members().iter().filter(|(_, m)| m.role == Role::Admin).collect();
    assert_eq!(admins.len(), 1);
    // выживает автор события с меньшим (hlc, id); событие второго — Err(NotMember)
    let first = events_of_removal.iter().min_by_key(|e| e.order_key()).unwrap();
    assert!(t.members().contains_key(&first.content.author));
}

#[test]
fn invite_admits_only_once() {
    // Аня выдаёт один Ticket. Аня и Боря одновременно добавляют по нему Васю и Гену.
    // Принят ровно тот member.add, у которого меньше (hlc, id); второй → Some(Err(InviteUsed)).
}

proptest! {
    #[test]
    fn any_delivery_order_gives_same_timeline(events in Just(scenario()).prop_shuffle(), dup in 0usize..5) {
        let mut shuffled = events.clone();
        shuffled.extend(events.iter().take(dup).cloned());   // повторы
        let a = Timeline::build(g(), &scenario());
        let b = Timeline::build(g(), &shuffled);
        prop_assert_eq!(a.members(), b.members());
        for e in &events { prop_assert_eq!(a.control_verdict(&e.id), b.control_verdict(&e.id)); }
    }
}
```

`scenario()` — 12–15 управляющих событий: создание, два добавления, приглашение, смена роли, приостановка и снятие приостановки, отзыв устройства, удаление. `future_hlc_orders_the_same_everywhere`: Боря шлёт `member.remove` самого себя с `hlc.ms = 10_000_000_000_000` (через `emit_at`), сборка в двух порядках даёт одинаковые `members()`.

- [ ] **Step 2: Run** `cargo test -p aravan-protocol --all-features --test timeline` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** `timeline.rs`. Хранить для каждого пользователя список `(OrderKey, Status)` изменений; `status_at` — двоичный поиск по нему. Множество использованных приглашений — по `SignedInvite::id()`.
- [ ] **Step 4: Run** `cargo test -p aravan-protocol --all-features --test timeline` — Expected: все PASS, proptest без найденных контрпримеров.
- [ ] **Step 5: Commit** `feat(protocol): group membership timeline with deterministic conflict rules`

---

### Task 8: Права на обычные события

**Files:**
- Create: `crates/protocol/src/verdict.rs`
- Modify: `lib.rs`, `docs/protocol.md` (раздел «Права на обычные события»)

**Interfaces:**
- Consumes: `Timeline`, `Status`, `Reject` (задача 7), `Body` (задача 6).
- Produces:
  - `struct TargetInfo { pub author: UserId }` — автор события, на которое ссылаются `message.edit` и `message.delete`. Его находит ядро.
  - `enum Verdict { Accept, AcceptHidden, NeedTarget(EventId), Reject(Reject) }`.
  - `impl Timeline { pub fn verdict(&self, ev: &VerifiedEvent, target: Option<&TargetInfo>) -> Verdict }`. Для управляющих событий возвращает результат `control_verdict` (`Accept` или `Reject`).

Правила для обычных событий (позиция — `ev.order_key()`):
1. `content.group == group`, иначе `WrongGroup`; `status_at(author)` = `Active(_)`, иначе `NotMember` или `Suspended`; `device_ok(author, device, seq)`, иначе `BadDevice`.
2. Тело не разбирается → `BadBody`; `Body::Unknown` → `AcceptHidden`.
3. Канал: `message.*`, `reaction.*`, `file.announce`, `channel.rename`, `channel.delete` требуют `channel: Some` (`NoChannel`); `channel.create`, `profile.update`, `file.block` требуют `channel: None` (`ChannelNotAllowed`).
4. Только активный админ: `channel.delete`, `file.block` (`NotAdmin`).
5. `message.edit`: нужен `target` (иначе `NeedTarget(target_id)`), и `target.author == author` (`NotAuthor`).
6. `message.delete`: нужен `target`, и `target.author == author` или автор — админ (`NotAuthor`).
7. Остальное (`message.create`, `reaction.*`, `channel.create`, `channel.rename`, `profile.update`, `file.announce`) — любой активный участник.

- [ ] **Step 1: Падающие тесты** (в `verdict.rs` через `testkit::two_member_group()` из задачи 7)

```rust
#[test] fn member_message_is_accepted()                       // Verdict::Accept
#[test] fn message_after_removal_is_rejected_but_earlier_kept() // до удаления Accept, после — Reject(NotMember)
#[test] fn suspended_member_message_is_rejected()             // Reject(Suspended)
#[test] fn edit_only_by_author()                               // Боря правит сообщение Ани → Reject(NotAuthor)
#[test] fn delete_by_author_or_admin()                         // Аня (админ) удаляет сообщение Бори → Accept; Боря — сообщение Ани → Reject(NotAuthor)
#[test] fn edit_with_unknown_target_waits()                    // target = None → NeedTarget(id)
#[test] fn channel_delete_and_file_block_need_admin()          // от Бори → Reject(NotAdmin)
#[test] fn unknown_kind_from_member_is_hidden_not_rejected()   // kind "poll.create" → AcceptHidden
#[test] fn event_from_revoked_device_after_last_seq_is_rejected() // Reject(BadDevice)
#[test] fn event_for_other_group_is_rejected()                 // Reject(WrongGroup)
#[test] fn channel_rules_are_enforced()                        // message без channel → NoChannel; profile.update с channel → ChannelNotAllowed
```

Событие с неизвестным `kind` в `testkit` создаётся через `EventContent` вручную с `kind = "poll.create"`.

- [ ] **Step 2: Run** `cargo test -p aravan-protocol --all-features verdict` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** `verdict.rs`.
- [ ] **Step 4: Run** `cargo test -p aravan-protocol --all-features` — Expected: все PASS.
- [ ] **Step 5: Commit** `feat(protocol): permission verdicts for content events`

---

### Task 9: Синхронизация: вектор версий и сообщения

**Files:**
- Create: `crates/protocol/src/sync.rs`, `crates/protocol/fuzz/fuzz_targets/sync_msg.rs`
- Modify: `lib.rs`, `fuzz/Cargo.toml` (`[[bin]] name = "sync_msg"`), `.github/workflows/ci.yml` (вторая строка фаззинга `sync_msg`), `docs/protocol.md` (раздел «Синхронизация»)

**Interfaces:**
- Consumes: `ProtocolVersion` (задача 1), `SignedEvent`, `MAX_EVENT_BYTES` (задача 4), ids.
- Produces:
  - `struct VersionVector(BTreeMap<(UserId, DeviceId), u64>)` (serde): `get(&self, a: &UserId, d: &DeviceId) -> u64` (0, если нет); `advance(&mut self, a: UserId, d: DeviceId, seq: u64) -> Advance`; `missing_from(&self, theirs: &VersionVector) -> Vec<SeqRange>` — что есть у них и нет у нас.
  - `enum Advance { Applied, Duplicate, Gap { expected: u64 } }` — при `Gap` вектор не меняется (7.3: пропуск означает, что нужно докачать).
  - `struct SeqRange { pub author: UserId, pub device: DeviceId, pub from: u64, pub to: u64 }` (включительно).
  - `const MAX_SYNC_MSG_BYTES: usize = 4 * 1024 * 1024`, `const MAX_EVENTS_PER_BATCH: usize = 512`, `const MAX_WANT_RANGES: usize = 1024`, `const MAX_APP_BYTES: usize = 64`.
  - `enum SyncMsg { Hello { version: ProtocolVersion, group: GroupId, app: String }, Have(VersionVector), Want(Vec<SeqRange>), Events(Vec<SignedEvent>), Incompatible { version: ProtocolVersion } }`.
  - `SyncMsg::encode(&self) -> Result<Vec<u8>, SyncError>`; `SyncMsg::decode(&[u8]) -> Result<SyncMsg, SyncError>`; `SyncMsg::event_batches(events: Vec<SignedEvent>) -> Vec<SyncMsg>` — делит на `Events` так, чтобы каждое укладывалось в оба лимита.
  - `enum SyncError { TooLarge, TooMany, Malformed }`.

`decode`: сначала длина `<= MAX_SYNC_MSG_BYTES` (`TooLarge`), потом разбор (`Malformed`), потом лимиты количества (`TooMany`) и длина `app`. Подписи событий внутри `Events` здесь не проверяются, это делает получатель через `SignedEvent::verify`. `Hello.app` — строка версии приложения, чтобы показать «у Ивана старая версия» (7.4).

- [ ] **Step 1: Падающие тесты**

```rust
#[test]
fn advance_detects_duplicate_and_gap() {
    let (a, d) = (UserId([1; 32]), DeviceId([2; 32]));
    let mut vv = VersionVector::default();
    assert_eq!(vv.advance(a, d, 1), Advance::Applied);
    assert_eq!(vv.advance(a, d, 1), Advance::Duplicate);
    assert_eq!(vv.advance(a, d, 3), Advance::Gap { expected: 2 });
    assert_eq!(vv.get(&a, &d), 1);
}

#[test]
fn missing_lists_ranges_peer_has_that_we_lack() {
    let (a, d, b, e) = (UserId([1; 32]), DeviceId([2; 32]), UserId([3; 32]), DeviceId([4; 32]));
    let ours = vv(&[((a, d), 3)]);
    let theirs = vv(&[((a, d), 7), ((b, e), 2)]);
    assert_eq!(ours.missing_from(&theirs), vec![
        SeqRange { author: a, device: d, from: 4, to: 7 },
        SeqRange { author: b, device: e, from: 1, to: 2 },
    ]);
    assert!(theirs.missing_from(&ours).is_empty());
}

#[test]
fn sync_messages_round_trip() {
    // Hello, Have, Want, Events с одним событием из testkit, Incompatible: encode → decode == исходному
}

#[test]
fn too_many_events_is_rejected() {
    let ev = /* одно маленькое SignedEvent из testkit */;
    let msg = SyncMsg::Events(vec![ev; MAX_EVENTS_PER_BATCH + 1]);
    assert_eq!(msg.encode().unwrap_err(), SyncError::TooMany);
}

#[test]
fn oversized_message_is_rejected_before_parsing() {
    assert_eq!(SyncMsg::decode(&vec![0; MAX_SYNC_MSG_BYTES + 1]).unwrap_err(), SyncError::TooLarge);
}

#[test]
fn garbage_sync_bytes_do_not_panic() {
    for len in 0..300 { let _ = SyncMsg::decode(&vec![0xCD; len]); }
}

#[test]
fn event_batches_respect_both_limits() {
    // 1000 маленьких событий → 2 пакета.
    // 100 событий с body ≈ 60 КиБ (EventContent с kind "poll.create", собранный вручную) →
    // каждый пакет encode() успешен и не длиннее MAX_SYNC_MSG_BYTES; всего в пакетах 100 событий
}
```

- [ ] **Step 2: Run** `cargo test -p aravan-protocol --all-features sync` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** `sync.rs` и цель фаззинга `sync_msg`: `let _ = SyncMsg::decode(data);`.
- [ ] **Step 4: Run** `cargo test -p aravan-protocol --all-features` — Expected: все PASS.
- [ ] **Step 5: Commit** `feat(protocol): version vectors and bounded sync messages`

---

### Task 10: Итоговая проверка и PR

**Files:**
- Modify: `docs/protocol.md` — проверить, что все разделы заполнены и совпадают с кодом (имена типов, лимиты, домены подписей, правила).

- [ ] **Step 1: Полная проверка**

Run: `cargo fmt --all --check; cargo clippy --workspace --all-targets --all-features -- -D warnings; cargo test --workspace --all-features; cargo build -p aravan-protocol --target wasm32-unknown-unknown`
Expected: всё без ошибок и предупреждений.

- [ ] **Step 2: Проверить, что в crate нет обращений к системе.** Run: `git grep -nE "std::(time|fs|net|thread)|getrandom|SystemTime" crates/protocol/src` — Expected: пусто.

- [ ] **Step 3: Push и PR.** `git push -u origin feat/protocol-foundation`, затем `gh pr create` с описанием: что сделано по задачам, какие решения приняты в плане (`group.create`, правила свёртки, лимиты, `MAX_CLOCK_SKEW_MS`), что фаззинг идёт только в CI. Описание заканчивается строкой `🤖 Generated with [Claude Code](https://claude.com/claude-code)`. Ревью и слияние — за владельцем (7.15: в `main` только через PR).
