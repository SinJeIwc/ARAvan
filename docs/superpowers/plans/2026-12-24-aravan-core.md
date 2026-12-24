# ARAvan: ядро — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Два компьютера создают группу, вступают в неё по ссылке и переписываются через интернет без своего сервера. Пока через терминал, окно будет следующим планом.

**Architecture:** Crate `aravan-core` состоит из слоёв: ключи (`identity`), база (`store`), журнал (`journal`: приём событий, решения, представление чата) и сеть (`net`: iroh, сеансы синхронизации, вступление). Журнал ничего не знает о сети и проверяется отдельно. Снаружи виден только `Core`: команды и поток событий. Программа `aravan-cli` пользуется тем же `Core`, что и будущее окно.

**Tech Stack:** Rust 2024, tokio 1, iroh 1.7, rusqlite 0.44 (`bundled`), keyring 4 (`v1`), tracing, clap 4; для тестов proptest и tempfile.

**Spec:** [2026-12-08-aravan-design.md](../specs/2026-12-08-aravan-design.md), разделы 7.2, 7.3, 7.4, 7.7, 7.9, 7.12, 7.15. Формат — [docs/protocol.md](../../protocol.md).

## Решения этого плана, которых нет в ТЗ

- **Без iroh-gossip.** ТЗ (7.3) рассылает события через тему gossip. В группе до 20 устройств проще держать прямое соединение с каждым, кто в сети, и слать события в него. Минус одна библиотека, которая ещё не дошла до 1.0, и меньше памяти в фоне. Присутствие пойдёт по тем же соединениям.
- **`aravan-cli`.** Терминальная программа нужна, чтобы проверить сеть с другом в другой сети до того, как появится окно.
- **Ссылка для нового устройства** `aravan://device/…`. Фраза восстанавливает ключ человека, но не говорит, где группа. Ссылку без секрета создаёт любой участник, а войти по ней может только тот, у кого есть ключ участника.
- **Удалённое сообщение пока только скрывается.** ТЗ (7.3) требует стирать текст из базы. Но тогда новичок не сможет проверить цепочку событий автора: `EventId` считается от содержимого. Для стирания нужен отдельный формат «заглушки», его решаем в плане чата, до первого релиза.

## Global Constraints

- Ноль платных серверов и сервисов. Ретрансляторы — публичные n0, адрес можно поменять (7.7).
- «В фоне до 60 МБ оперативной памяти, в простое почти 0% процессора» (раздел 2).
- Событие сначала записано на диск, потом отправлено (docs/protocol.md, «Раздвоение журнала»). SQLite: `journal_mode = WAL`, `synchronous = FULL`.
- Всё входящее: сначала размер и подпись, потом разбор (7.15).
- События зарегистрированных устройств хранятся и передаются, даже если отклонены. События незнакомых устройств ждут в буфере и в `Have` не попадают (docs/protocol.md).
- Ключи хранятся в хранилище системы (7.15). Ключи, секреты приглашений, фраза и тексты сообщений не попадают в логи.
- Часы сравниваются при подключении, расхождение больше 60 секунд — предупреждение (7.3).
- Изменение управляющих событий — только с новой мажорной версией. Тест `wire_format` меняется только добавлением строк.
- `#![forbid(unsafe_code)]` в `aravan-core` и `aravan-cli`.
- Код попадает в `main` только через PR. Ветка — `feat/core`.
- Каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. **Питание пропало сразу после отправки сообщения.** После запуска номер не используется второй раз. Тест: `event_is_on_disk_before_it_is_returned` (задача 4).
2. **Управляющее событие пришло позже событий, которые от него зависят:** сообщения новичка раньше его `member.add`. Они появляются сами, когда событие доходит. Тест: `events_of_a_newcomer_wait_for_their_admission` (задача 4).
3. **Двое подключились друг к другу одновременно, или связь пропала и вернулась.** Остаётся одно соединение, сообщения не теряются и не двоятся. Тесты: `simultaneous_dials_leave_one_session`, `messages_written_offline_arrive_after_reconnect` (задача 8).
4. **Удалённый участник или отозванное устройство продолжает стучаться.** Соединение отклоняется, история ему не уходит. Тест: `removed_member_is_not_served` (задача 6).
5. **У новичка неверно идут часы.** Вступление не портит его ключ, а человек видит понятную причину. Тест: `newcomer_with_wrong_clock_is_told_so` (задача 7).

---

## Файлы

```
crates/protocol/src/join.rs        # сообщения вступления, ссылка для устройства
crates/core/src/lib.rs             # Core, Config, CoreEvent, CoreError
crates/core/src/identity.rs        # KeyStore, Identity
crates/core/src/store.rs           # SQLite
crates/core/src/journal.rs         # приём событий, буфер, решения
crates/core/src/view.rs            # каналы, сообщения, имена
crates/core/src/net/mod.rs         # Endpoint, маршрутизация, дозвон
crates/core/src/net/frame.rs       # кадры «длина + сообщение»
crates/core/src/net/session.rs     # сеанс синхронизации
crates/core/src/net/join.rs        # вступление, обе стороны
crates/core/tests/network.rs       # 2–5 ядер в одном процессе
apps/cli/src/main.rs               # aravan-cli
docs/measurements.md               # замеры памяти и сети
```

---

### Task 1: Долги протокола и сообщения вступления

**Files:**
- Create: `crates/protocol/src/join.rs`
- Modify: `body.rs`, `verdict.rs`, `invite.rs`, `lib.rs`, `tests/wire_format.rs`, `tests/wire_format.txt`, `fuzz/`, `.github/workflows/ci.yml`, `.github/dependabot.yml`, `docs/protocol.md` (раздел «Вступление»)

**Interfaces:**
- Produces:
  - `struct DeviceLink { pub group: GroupId, pub peers: Vec<DeviceId> }`: `to_link() -> String`, `from_link(&str) -> Result<DeviceLink, InviteError>`; префикс `aravan://device/`, до `MAX_INVITE_PEERS` устройств.
  - `enum JoinRequest { Invite { version: ProtocolVersion, now_ms: u64, ticket: Ticket, cert: DeviceCert }, Device { version: ProtocolVersion, now_ms: u64, cert: DeviceCert } }`.
  - `enum JoinReply { Welcome { now_ms: u64 }, Refused { reason: JoinRefusal, version: ProtocolVersion, now_ms: u64 } }`.
  - `enum JoinRefusal { Incompatible, WrongGroup, BadCertificate, BadInvite, InviteExpired, InviteUsed, NotMember }`.
  - Оба: `encode() -> Vec<u8>`, `decode(&[u8]) -> Result<_, SyncError>`; `const MAX_JOIN_MSG_BYTES: usize = 4096`.
- Долги из ревью протокола: `Debug` для `Admission` не показывает секрет; `verdict()` для управляющего события, которого не было в `build`, возвращает `Reject(NoGroup)`; `cargo-deny` и Dependabot проверяют и `crates/protocol/fuzz`.

- [ ] **Step 1: Падающие тесты**

```rust
#[test] fn join_messages_round_trip()                       // каждый вариант
#[test] fn oversized_join_message_is_rejected()             // MAX_JOIN_MSG_BYTES + 1 → TooLarge
#[test] fn device_link_round_trips_and_differs_from_invite() // Ticket::from_link(device_link) → Err
#[test] fn debug_of_a_body_does_not_leak_the_invite_secret()
#[test] fn control_event_outside_the_timeline_is_not_accepted() // Reject(NoGroup)
#[test] fn weak_key_signature_is_refused()                  // ключ из нулей малого порядка → verify_sig == false
#[test] fn role_change_keeps_a_suspension()
#[test] fn device_of_a_removed_member_can_be_revoked()
#[test] fn extra_bytes_after_event_content_are_ignored()
```

- [ ] **Step 2: Run** `cargo test -p aravan-protocol --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** В `wire_format.txt` добавить строки `join.*`, существующие строки не меняются.
- [ ] **Step 4: Run** та же команда — Expected: PASS. Цель фаззинга `join` добавлена в CI.
- [ ] **Step 5: Commit** `feat(protocol): join messages, device link, review leftovers`

---

### Task 2: Crate `aravan-core` и ключи

**Files:**
- Create: `crates/core/Cargo.toml`, `crates/core/src/lib.rs`, `crates/core/src/identity.rs`
- Modify: корневой `Cargo.toml` (`members`)

**Interfaces:**
- Produces:
  - `trait KeyStore: Send + Sync { fn load(&self, name: &str) -> Result<Option<[u8; 32]>, KeyStoreError>; fn save(&self, name: &str, seed: [u8; 32]) -> Result<(), KeyStoreError>; fn delete(&self, name: &str) -> Result<(), KeyStoreError>; }`.
  - `struct OsKeyStore { profile: String }` — `keyring::Entry::new("aravan", "<profile>/<name>")`, секрет через `set_secret` и `get_secret`; отсутствие записи — `Ok(None)`.
  - `struct MemoryKeyStore` — для тестов, под `cfg(any(test, feature = "testkit"))`.
  - `struct Identity { pub user: UserKey, pub device: DeviceKey }`: `load(&dyn KeyStore) -> Result<Option<Identity>, KeyStoreError>`, `create(&dyn KeyStore) -> Result<Identity, _>`, `recover(&dyn KeyStore, phrase: &str) -> Result<Identity, IdentityError>` (ключ человека из фразы, ключ устройства новый). Имена записей: `user-key`, `device-key`. Случайность — `getrandom`.
- `create` и `recover` отказывают с `IdentityError::AlreadyExists`, если ключ уже есть: перезаписать личность нельзя.

- [ ] **Step 1: Падающие тесты:** `identity_survives_reload`, `create_does_not_overwrite`, `recover_keeps_the_user_and_changes_the_device`, `half_saved_identity_is_an_error` (есть только один из двух ключей), и `#[ignore] os_key_store_round_trips` (настоящее хранилище, запускается вручную, запись за собой удаляет).
- [ ] **Step 2: Run** `cargo test -p aravan-core` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** `cargo test -p aravan-core --all-features`, затем на Windows `cargo test -p aravan-core --all-features -- --ignored os_key_store` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): identity in the system key store`

---

### Task 3: База

**Files:**
- Create: `crates/core/src/store.rs`

**Interfaces:**
- Produces: `struct Store` (синхронный, владеет `rusqlite::Connection`):
  - `open(path: &Path) -> Result<Store, StoreError>`, `open_in_memory()`;
  - `set_group(GroupId)`, `group() -> Option<GroupId>`;
  - `insert(&mut self, event: &VerifiedEvent, status: Stored) -> Result<(), StoreError>`; `set_statuses(&mut self, &[(EventId, Stored)])` одной транзакцией;
  - `enum Stored { Accepted, Hidden, Waiting, Rejected }`;
  - `event(&EventId) -> Option<(VerifiedEvent, Stored)>`, `range(&SeqRange, limit: usize) -> Vec<SignedEvent>`, `control_events() -> Vec<VerifiedEvent>`, `for_each(FnMut(VerifiedEvent, Stored))`, `heads() -> VersionVector`;
  - `last_own(&DeviceId) -> Option<VerifiedEvent>`: последнее событие своего устройства, для `Head` и `HlcClock::resume`.
- Схема: `events(id BLOB PRIMARY KEY, author BLOB, device BLOB, seq INTEGER, hlc_ms INTEGER, hlc_c INTEGER, kind TEXT, channel BLOB, raw BLOB, status INTEGER, UNIQUE(author, device, seq))`, индекс `(channel, hlc_ms, hlc_c, id)`; `meta(key TEXT PRIMARY KEY, value BLOB)`; версия схемы в `PRAGMA user_version = 1`. Более новая версия схемы — `StoreError::NewerSchema`, а не попытка читать.
- `VersionVector` получает конструктор `from_heads(impl IntoIterator<Item = ((UserId, DeviceId), Head)>)`.

- [ ] **Step 1: Падающие тесты:** `events_survive_reopen`, `same_event_twice_is_stored_once`, `second_event_with_the_same_number_is_refused`, `range_is_ordered_and_limited`, `heads_match_the_last_events`, `newer_schema_is_refused`, `database_uses_full_sync` (читает `PRAGMA synchronous` и `journal_mode`).
- [ ] **Step 2: Run** `cargo test -p aravan-core store` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): event storage`

---

### Task 4: Журнал

**Files:**
- Create: `crates/core/src/journal.rs`

**Interfaces:**
- Consumes: `Store` (задача 3), `Timeline`, `Verdict`, `VersionVector`, `HlcClock`.
- Produces: `struct Journal`:
  - `create(store, &Identity, name: &str, now_ms) -> Result<Journal, JournalError>` — `group.create` и канал «общий»; `open(store, own: DeviceId) -> Result<Option<Journal>, _>`; `empty(store, group, own)` — для новичка;
  - `write(&mut self, &Identity, channel: Option<ChannelId>, body: Body, now_ms) -> Result<VerifiedEvent, JournalError>` — отказывает с `JournalError::Rejected(Reject)`, если событие не примут остальные;
  - `receive(&mut self, raw: SignedEvent, now_ms) -> Result<Receipt, JournalError>`;
  - `enum Receipt { New(Vec<VerifiedEvent>), Duplicate, Waiting, Gap { expected: u64 }, Fork { user: UserId, device: DeviceId }, Invalid(EventError) }` — в `New` все события, которые попали в базу благодаря этому, вместе с дождавшимися из буфера;
  - `have() -> VersionVector`, `events(&[SeqRange], limit) -> Vec<SignedEvent>`, `timeline() -> &Timeline`, `is_welcome(&DeviceId) -> bool` (устройство участника, не отозванное).

**Буфер незнакомых устройств** (в памяти, до 512 событий и 4 МиБ, при переполнении вытесняются старые). После каждого управляющего события: собрать пробный `Timeline` из управляющих событий базы и буфера; события устройств, которые в нём зарегистрированы, перенести в базу по возрастанию `seq`; повторять, пока есть что переносить. При перезапуске буфер теряется, это безопасно: в `Have` этих событий не было, их пришлют снова.

**Решения.** Новое обычное событие оценивается сразу. Когда меняется состав, решения всех событий базы пересчитываются и записываются одной транзакцией. `NeedTarget` хранится как `Waiting` и пересматривается, когда приходит цель.

- [ ] **Step 1: Падающие тесты**

```rust
#[test] fn event_is_on_disk_before_it_is_returned()          // write → открыть базу заново → номер следующего события на 1 больше
#[test] fn write_refuses_what_others_would_reject()          // приостановленный пишет → Rejected(Suspended), в базе ничего нет
#[test] fn events_of_a_newcomer_wait_for_their_admission()   // device.add и сообщение раньше member.add → Waiting, Waiting, затем New(3)
#[test] fn refused_device_is_stored_once_it_registers()      // проигравший гонку приглашений: seq 1 отклонён, seq 2 принят, оба в базе
#[test] fn stranger_does_not_enter_the_vector()              // 1000 выдуманных устройств → have() не изменился, буфер ≤ 512
#[test] fn late_control_event_changes_old_verdicts()         // приостановка задним числом → принятое сообщение становится Rejected
#[test] fn edit_waits_for_its_message()
#[test] fn reused_number_is_reported_as_a_fork()

proptest! {
    // 5 участников, 40 событий; каждому журналу — свой порядок и повторы.
    #[test] fn journals_converge_in_any_delivery_order()     // равны have(), статусы всех событий и members()
}
```

- [ ] **Step 2: Run** `cargo test -p aravan-core journal` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS, весь набор быстрее 20 секунд.
- [ ] **Step 5: Commit** `feat(core): journal with deferred events and verdicts`

---

### Task 5: Представление чата

**Files:**
- Create: `crates/core/src/view.rs`

**Interfaces:**
- Consumes: `Store`, принятые события.
- Produces (методы `Journal`):
  - `channels() -> Vec<Channel>`; `struct Channel { pub id: ChannelId, pub name: String, pub kind: ChannelKind }`, удалённых нет, порядок по времени создания;
  - `people() -> Vec<Person>`; `struct Person { pub user: UserId, pub name: String, pub role: Role, pub suspended: bool }`; имя — из последнего `profile.update`, без него — первые 8 hex-символов `UserId`;
  - `messages(channel: &ChannelId, before: Option<OrderKey>, limit: usize) -> Vec<Message>`; `struct Message { pub id: EventId, pub author: UserId, pub at: Hlc, pub text: Option<String>, pub edited: bool, pub reply_to: Option<EventId> }`; `text: None` — удалено.
- Правка: побеждает последняя по `(hlc, id)`. Удаление побеждает любую правку. Порядок сообщений — по `(hlc, id)`.
- Имена и тексты перед показом очищаются: управляющие символы, кроме перевода строки, и знаки смены направления (U+202A–U+202E, U+2066–U+2069) убираются.

- [ ] **Step 1: Падающие тесты:** `last_edit_wins`, `deletion_beats_a_later_edit`, `hidden_and_rejected_events_are_not_shown`, `renamed_and_deleted_channels`, `paging_returns_each_message_once`, `latest_profile_name_is_used`, `direction_overrides_are_removed`.
- [ ] **Step 2: Run** `cargo test -p aravan-core view` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** запросами к базе, без отдельной копии в памяти.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): channels, people and messages`

---

### Task 6: Сеанс синхронизации по iroh

**Files:**
- Create: `crates/core/src/net/mod.rs`, `net/frame.rs`, `net/session.rs`, `crates/core/tests/network.rs`

**Interfaces:**
- Produces:
  - `enum Network { Internet { relay: Option<RelayUrl> }, Local }`: `Internet` — `presets::N0`, свой ретранслятор заменяет публичные; `Local` — `presets::Minimal`, `RelayMode::Disabled`, адреса через `MemoryLookup`;
  - ключ iroh — `SecretKey::from_bytes(&device_seed)`, поэтому `EndpointId` равен `DeviceId`; `DeviceKey` получает метод `seed()`;
  - ALPN `aravan/sync`. Версия в ALPN не входит: иначе вместо «у Ивана старая версия» была бы просто ошибка соединения;
  - кадр: `u32` длины, младшие байты вперёд, затем сообщение; длина больше лимита закрывает соединение до чтения тела.
- Сеанс, один двунаправленный поток: оба шлют `Hello` → проверка группы, версии и часов → оба шлют `Have` → `Want` → `Events` → дальше новые события сразу после записи. Событие, полученное от одного участника, пересылается остальным подключённым, повторы отсекает `Duplicate`.
- Входящее соединение принимается, только если `is_welcome(remote_id)`. Когда состав меняется, соединения с теми, кому больше не рады, закрываются.
- Молчащий собеседник: на `Hello` и `Have` — 10 секунд. Неверный кадр или `Invalid` закрывает соединение.
- `Gap` → повторный `Want`. `Fork` → `CoreEvent::LogForked`, сеанс продолжается без этого журнала.

- [ ] **Step 1: Падающие тесты** (`tests/network.rs`, `Network::Local`)

```rust
#[tokio::test] async fn histories_become_equal_after_connecting()       // 300 событий у одного, 5 у другого
#[tokio::test] async fn new_message_arrives_without_reconnecting()
#[tokio::test] async fn message_reaches_a_peer_through_another()        // A–B, B–C, A и C не соединены
#[tokio::test] async fn stranger_is_not_served()
#[tokio::test] async fn removed_member_is_not_served()                  // и уже открытый сеанс закрывается
#[tokio::test] async fn other_major_version_is_reported()               // CoreEvent::Incompatible с версией собеседника
#[tokio::test] async fn oversized_frame_closes_the_connection()
#[tokio::test] async fn silent_peer_is_dropped()                        // tokio::time::pause
```

- [ ] **Step 2: Run** `cargo test -p aravan-core --all-features --test network` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): sync sessions over iroh`

---

### Task 7: Вступление и новое устройство

**Files:**
- Create: `crates/core/src/net/join.rs`
- Modify: `tests/network.rs`

**Interfaces:**
- Consumes: `JoinRequest`, `JoinReply`, `DeviceLink` (задача 1).
- ALPN `aravan/join`. Новичок шлёт `JoinRequest`, получает `JoinReply`. После `Welcome` в том же потоке сразу идёт сеанс синхронизации: до `device.add` новичок ещё не зарегистрирован, и обычное соединение ему бы отказали.
- **Принимающий, `Invite`:** сертификат верен и выдан для этой группы, `cert.device == remote_id`; если человек уже участник — как `Device`; иначе записать `member.add` через приглашение. Отказ `write` переводится в `JoinRefusal`.
- **Принимающий, `Device`:** сертификат верен, `cert.user` — участник.
- **Новичок:** по очереди пробует устройства из ссылки, пока не ответят. При расхождении часов больше 60 секунд ничего не пишет и возвращает `CoreError::WrongClock { ahead_ms: i64 }`. Затем получает историю, пишет `device.add` и `profile.update`.
- **Восстановление по фразе:** то же с `Device`. После получения истории отзывает остальные свои устройства подписью владельца, `last_valid_seq` — последний номер из истории.

- [ ] **Step 1: Падающие тесты**

```rust
#[tokio::test] async fn newcomer_joins_by_link_and_sees_history()
#[tokio::test] async fn member_admits_while_the_admin_is_offline()
#[tokio::test] async fn used_and_expired_links_are_refused_with_a_reason()
#[tokio::test] async fn loser_of_an_invite_race_can_use_the_next_link()
#[tokio::test] async fn newcomer_with_wrong_clock_is_told_so()           // после исправления часов та же ссылка работает
#[tokio::test] async fn recovery_by_phrase_revokes_the_old_device()
#[tokio::test] async fn device_link_does_not_admit_a_stranger()
```

- [ ] **Step 2: Run** `cargo test -p aravan-core --all-features --test network` — Expected: новые тесты не собираются.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): joining by link and recovery by phrase`

---

### Task 8: `Core`: команды, события, дозвон

**Files:**
- Modify: `crates/core/src/lib.rs`, `net/mod.rs`, `tests/network.rs`

**Interfaces:**
- Produces:
  - `struct Config { pub data_dir: PathBuf, pub keys: Arc<dyn KeyStore>, pub network: Network, pub now_ms: fn() -> u64 }`;
  - `Core::open(Config) -> Result<Option<Core>, CoreError>` (`None` — группы ещё нет), `Core::create(Config, group: &str, name: &str)`, `Core::join(Config, link: &str, name: &str)`, `Core::recover(Config, phrase: &str, link: &str)`;
  - `send(channel, text)`, `edit(id, text)`, `delete(id)`, `invite() -> String`, `device_link() -> String`, `phrase() -> String`, `add_channel(name)`, `set_role`, `remove`, `suspend`, `revoke`, `channels`, `people`, `messages`, `peers() -> Vec<Peer>`, `shutdown()`;
  - `struct Peer { pub user: UserId, pub device: DeviceId, pub direct: bool, pub rtt_ms: Option<u32> }`;
  - `subscribe() -> broadcast::Receiver<CoreEvent>`; `enum CoreEvent { Message(EventId), GroupChanged, PeerConnected(DeviceId), PeerDisconnected(DeviceId), Incompatible { user: UserId, version: ProtocolVersion, app: String }, WrongClock { user: UserId, ahead_ms: i64 }, LogForked { user: UserId, device: DeviceId } }`.
- База и журнал живут в одном отдельном потоке, остальные общаются с ним через канал. Так запись на диск не тормозит сеть, а порядок действий один.
- **Дозвон:** ко всем устройствам группы, с которыми нет сеанса. Паузы 2, 5, 15, 60, 300 секунд со случайной добавкой до 20%, после успешного сеанса — сначала. Из двух одновременных соединений остаётся то, которое открыло устройство с меньшим `DeviceId`.
- В приглашение попадают до 8 устройств: своё, затем подключённые сейчас, затем остальные.
- Второй запуск с той же папкой — `CoreError::AlreadyRunning` (файл-замок).

- [ ] **Step 1: Падающие тесты**

```rust
#[tokio::test] async fn group_survives_a_restart()
#[tokio::test] async fn messages_written_offline_arrive_after_reconnect() // оба пишут без связи, затем историй две одинаковых
#[tokio::test] async fn simultaneous_dials_leave_one_session()
#[tokio::test] async fn five_devices_converge()
#[tokio::test] async fn invite_lists_several_devices()
#[tokio::test] async fn second_instance_is_refused()
#[tokio::test] async fn peers_meet_through_a_relay_only()                 // iroh::test_utils::run_relay_server, clear_ip_transports
#[test] fn logs_hold_no_secrets_and_no_texts()                           // весь сценарий с уровнем trace, поиск текста, фразы, секрета
```

- [ ] **Step 2: Run** `cargo test -p aravan-core --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда трижды — Expected: PASS все три раза, без плавающих падений.
- [ ] **Step 5: Commit** `feat(core): core handle, dialing and events`

---

### Task 9: `aravan-cli`

**Files:**
- Create: `apps/cli/Cargo.toml`, `apps/cli/src/main.rs`, `docs/cli.md`
- Modify: корневой `Cargo.toml`, `README.md`

**Interfaces:**
- `aravan-cli [--profile ИМЯ] [--data-dir ПАПКА] [--relay URL] <команда>`; команды `create ГРУППА --name ИМЯ`, `join ССЫЛКА --name ИМЯ`, `recover ССЫЛКА` (фраза спрашивается отдельно, чтобы не осталась в истории терминала), `run`.
- В `run`: обычная строка — сообщение; `/invite`, `/device`, `/people`, `/peers` (напрямую или через ретранслятор, задержка), `/phrase`, `/quit`.
- Сообщения об ошибках на русском и говорят, что делать: «Часы на этом компьютере спешат на 7 минут. Исправьте время и повторите».

- [ ] **Step 1: Падающие тесты** (`apps/cli/tests/cli.rs`, скрытый параметр `--local`): `two_profiles_chat` (создать, пригласить, войти, написать в обе стороны), `bad_link_is_explained`, `phrase_is_not_an_argument`.
- [ ] **Step 2: Run** `cargo test -p aravan-cli` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(cli): terminal client`

---

### Task 10: Настоящая сеть, память, CI и PR

**Files:**
- Create: `docs/measurements.md`
- Modify: `.github/workflows/ci.yml`, ТЗ (7.3: gossip и стирание удалённых; 7.13; R5 по итогам замера)

- [ ] **Step 1: Настоящий интернет.** Два профиля на этом ПК с `Network::Internet`: создать, войти, написать в обе стороны, перезапустить один. Expected: сообщения доходят, `/peers` показывает соединение. Записать время вступления и доставки.
- [ ] **Step 2: Память в фоне (R5).** Два профиля на связи, 10 минут без действий, сборка release. Измерить частную память и процессор одного процесса. Expected: до 60 МБ и меньше 0,5% одного ядра. Если больше — найти причину до PR, а не менять цель.
- [ ] **Step 3: CI.** Проверки для Linux и Windows на каждый PR. macOS — только после слияния в `main` и вручную: на бесплатном тарифе минута macOS стоит десяти обычных.
- [ ] **Step 4: Полная проверка.** `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`, сборка протокола под WASM. Expected: без ошибок и предупреждений.
- [ ] **Step 5: PR.** Ревью всей ветки, исправления, `git push -u origin feat/core`, `gh pr create`. Слияние — за владельцем.

**Чего этот план не проверяет:** соединение между двумя разными домашними сетями. Для этого нужен друг, который запустит `aravan-cli`; инструкция для него — `docs/cli.md`.
