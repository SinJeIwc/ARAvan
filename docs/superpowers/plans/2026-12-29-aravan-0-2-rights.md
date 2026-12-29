# ARAvan 0.2.0, этап 2: права — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** У группы появляются свои роли с правами, у каналов и комнат иконка, цвет и место, один человек может сидеть с двух компьютеров, а вместе с каналом стираются и его тексты.

**Architecture:** Права считает протокол: роли живут в `Timeline` рядом с составом группы, и на вопрос «что можно этому человеку» отвечает одна функция. Ядро спрашивает её о себе и отдаёт ответ окну, окно ничего не решает само. Компьютеры одного человека получают своё сообщение, которого друзья не видят: в нём отметки о прочитанном и то, работают ли за компьютером сейчас.

**Tech Stack:** Rust, postcard, SQLite, iroh, GPUI 0.3 через `gpui-kit` 1.1.0. Новая библиотека возможна одна, чтобы спросить у системы, давно ли трогали мышь.

**Spec:** [2026-12-29-aravan-0-2-design.md](../specs/2026-12-29-aravan-0-2-design.md): «Окошки», «Роли», «Один человек на двух компьютерах», «Старые данные», «Показ экрана в 120 кадров», «Что поменять в коде по дороге». Макет: `docs/design/mockup/next/{kit,create,options}.js`.

## Решения этого плана, которых нет в дизайне

- **Забранным правом нельзя воспользоваться «вчера».** Время события пишет его автор, поэтому изменённая программа могла бы и после потери права удалять чужие сообщения задним числом. Когда право забирают, программа админа вслед за правкой роли заново выдаёт её всем, у кого она есть, и в каждой выдаче пишет, что уже видела от этого человека. Остальное считается написанным позже. Механизм для этого в протоколе уже есть, новых правил не нужно.
- **Своя отмена ссылки слабее слов админа.** Иначе человек с правом приглашать мог бы выгнать любого, кого когда-то позвал: отменить ту самую ссылку. Как только программа хотя бы одного админа подтвердила гостя, отмена ничего не меняет.
- **Приостановленный сохраняет свою роль**, но не права. Вернули — всё как было. С админом по-прежнему: он перестаёт быть админом.
- **Вид канала — отдельное событие `channel.look`**, как `profile.look` у человека. Старые байты не меняются, а имя и вид не затирают друг друга, если их правят двое.
- **Имя компьютера — это его система: «Windows», «Mac», «Linux».** Переименовать его пока нельзя. Два одинаковых различают по дате и по тому, кто в сети.
- **Вкладка «Безопасность» становится «Моими компьютерами».** Советы на случай кражи, свои решения, «перестать быть админом» и «выйти из группы» переезжают туда же, ниже списка.
- **Переключателя «Истории» в ролях пока не видно.** Право в протоколе есть с этого этапа, а самих «Историй» ещё нет.
- **«За компьютером работают», если мышь или клавиатуру трогали за последние три минуты.** Друзья об этом не узнают.

## Global Constraints

- Протокол становится версией 4.0. События третьей версии читаются байт в байт как раньше: новые виды и значения добавляются только в конец, строки событий в `wire_format.txt` не меняются.
- «Все друзья» в протоколе по умолчанию умеют создавать и менять каналы и комнаты и события «Историй». Ограничение для новой группы программа пишет отдельным событием сразу после создания.
- Старшинство админов от ролей не зависит. Убирать людей и раздавать роли может только админ, и переключателя для этого нет.
- Роль у человека одна. Её права складываются с правами «Всех друзей».
- Восемнадцать иконок, восемь цветов и пять мест передаются номерами, 0 значит «как обычно». Незнакомый номер рисуется как обычный.
- Окно не спрашивает «я админ?». Оно спрашивает `can`, и того, чего нельзя, не видно.
- Имя роли до 32 знаков, имя компьютера до 128 байт, как у канала и человека.
- Экраны не содержат своих цветов, слова лежат в `crates/ui/src/words.rs`, `crates/ui` не знает ядра и диска, без `unsafe`.
- Ветка `feat/rights`, каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. **Человек обновился с 0.1.0, и каналы в его группе создавали не только админы.** Все каналы и сообщения на месте. Тест: `history_of_0_1_0_opens_whole` (задача 1).
2. **У друга забрали право удалять чужое, а его изменённая программа удаляет вчерашней датой.** Ничего не удалилось. Тест: `what_was_taken_away_does_not_work_yesterday` (задача 4).
3. **Человек с правом приглашать отменил ссылку, по которой друг давно вошёл.** Друг остался. Тест: `own_cancel_does_not_throw_out_a_confirmed_guest` (задача 3).
4. **Два админа правят роли одновременно.** Черновик не пропал, и роль, которую второй уже удалил, не воскресла. Тест: `draft_of_roles_survives_the_news_of_another_admin` (задача 9).
5. **Оба своих компьютера зашли в комнаты, пока не видели друг друга.** Когда увиделись, вышел ровно один. Тест: `two_own_computers_meet_and_one_leaves_the_room` (задача 7).

---

## Файлы

```
crates/protocol/src/rights.rs            # право, набор прав, карточка роли
crates/protocol/src/timeline/roles.rs    # какие роли есть и кому что можно
crates/protocol/src/timeline/order.rs    # порядок событий (из mod.rs)
crates/core/src/journal/roles.rs         # правка ролей одним шагом
crates/core/src/journal/old.rs           # тесты на истории 0.1.0, рядом сам файл
crates/core/src/api/{enter,people}.rs    # вход и состав группы (из mod.rs)
crates/core/src/net/own.rs               # разговор своих компьютеров
apps/desktop/src/engine/{group,obey}.rs  # что показать и что сделать (из mod.rs)
apps/desktop/src/hands.rs                # давно ли трогали мышь
crates/ui/src/look/signs.rs              # 18 иконок и 8 цветов по номерам
crates/ui/src/options/roles/             # вкладка «Роли»
crates/ui/src/options/computers.rs       # «Мои компьютеры» (из safety.rs)
```

---

### Task 1: История 0.1.0 как образец

**Files:** Create: `crates/core/src/journal/old.rs`, `crates/core/src/journal/old/0.1.0.db`. Modify: `crates/core/src/journal/mod.rs`

- [ ] **Step 1: образец.** Собрать программы с тега `v0.1.0` в отдельном `git worktree` вне репозитория. Двое придуманных друзей: Аня создаёт группу «Поход», Боря входит по ссылке. Боря, он не админ, создаёт канал «игры», комнату «костёр» и переименовывает «игры» в «кино». Оба пишут, правят и удаляют по сообщению, ставят реакцию. Аня создаёт и удаляет канал «старое» с двумя сообщениями, делает ещё одну ссылку. База Ани кладётся в репозиторий, ключей в ней нет.
- [ ] **Step 2: тест** `history_of_0_1_0_opens_whole`: копия базы открывается через `Store::open` и `Journal::open`; каналы «общий» и «кино», комната «костёр», имена, тексты, реакция и открытая ссылка совпадают с записанными в тесте. Проходит на нынешнем коде и должен проходить после каждой задачи.
- [ ] **Step 3: коммит** `test(core): keep a history written by 0.1.0`.

### Task 2: Роли и права в протоколе

**Files:** Create: `crates/protocol/src/rights.rs`, `crates/protocol/src/timeline/{roles,order}.rs`. Modify: `crates/protocol/src/{body,lib,testkit,verdict,version}.rs`, `crates/protocol/src/timeline/{mod,claim,standing}.rs`, `crates/protocol/tests/{timeline,wire_format}.rs`, `wire_format.txt`, `docs/protocol/{README,events,group,chat}.md`, `crates/words/src/lib.rs`

**Interfaces:** Produces:
```rust
pub enum Right { MakePlaces, DropPlaces, Invite, Clean, BlockFiles, MakeStories, Judge }
/// A set of them. Bits that we do not know stay as they are.
pub struct Rights(u32);
impl Rights {
    pub const NONE: Rights; pub const ALL: Rights;
    /// What everybody could do before there were roles.
    pub const OF_EVERYONE: Rights; // MakePlaces, MakeStories
    pub const fn of(rights: &[Right]) -> Rights;
    pub fn has(self, right: Right) -> bool;
    pub fn with(self, right: Right, on: bool) -> Rights;
    pub fn and(self, other: Rights) -> Rights;      // union
    pub fn without(self, other: Rights) -> Rights;
}
pub struct RoleId(pub EventId);
pub struct RoleCard { pub name: String, pub colour: u8, pub rights: Rights }
pub enum Role { Member, Admin, Own(RoleId) }
Body::RoleCreate(RoleCard)
Body::RoleEdit { role: Option<RoleId>, card: RoleCard }  // None: everyone, only the rights count
Body::RoleDelete { role: RoleId }
Reject::{NotAllowed, UnknownRole}
impl Timeline {
    pub fn rights(&self, user: &UserId) -> Rights;             // now
    pub fn rights_at(&self, user: &UserId, at: &Place) -> Rights;
    pub fn everyone(&self) -> Rights;
    pub fn roles(&self) -> Vec<(RoleId, RoleCard)>;            // from the oldest
    pub fn founder(&self) -> Option<UserId>;                   // while they are an admin since then
}
```
`Judge` есть только у админов: в карточке этот бит не считается. Незнакомая и удалённая роль значит «просто друг».

- [ ] **Step 1: тесты** в `timeline/roles.rs`, `verdict.rs`, `tests/timeline.rs`:
  - `everyone_can_make_channels_until_it_is_forbidden`; `admin_can_do_everything_whatever_the_roles_say`;
  - `own_role_adds_to_everyone`: по каждому праву отдельно событие, которое ему нужно: `channel.create`, `channel.rename`, `channel.delete`, `message.delete` чужого, `file.block`;
  - `rights_count_where_the_event_stands`: до правки можно, после нельзя;
  - `only_admins_write_roles`; `judge_in_a_card_means_nothing`; `deleted_role_leaves_a_plain_member`; `edit_of_an_unknown_role_is_refused`;
  - `own_role_takes_admin_away_like_demotion`: нужны старшинство и `seen`, себя — только с ключом человека;
  - `suspended_has_no_rights_and_keeps_the_role`;
  - `change_of_rights_judges_again`: `compare` называет тех, чьи права изменились, и никого больше;
  - в свойства `tests/timeline.rs` (любой порядок даёт один ответ, решения не зацикливаются) добавляются события ролей.
- [ ] **Step 2:** падают: такого кода нет.
- [ ] **Step 3: код.** Виды `role.*` встают в конец `KINDS`, `is_control_kind` и `Body::is_control` знают о них. `roles.rs` держит историю «Всех друзей» и каждой роли как список «место, карточка», `rights_at` складывает две. Всё, что не `Role::Admin`, в `apply` идёт дорогой нынешнего `Role::Member`. `Order` уезжает в свой файл. Версия 4.0.
- [ ] **Step 4:** `cargo test -p aravan-protocol --all-features`, wasm и `history_of_0_1_0_opens_whole` проходят. В `wire_format.txt` у событий только новые строки.
- [ ] **Step 5: документация и коммиты** `refactor(protocol): move the order of events out of the timeline`, `feat(protocol): give rights to roles`.

### Task 3: Приглашать может тот, у кого есть право

**Files:** Modify: `crates/protocol/src/timeline/{mod,doors,cuts,roles}.rs`, `crates/protocol/src/timeline/tests.rs`, `docs/protocol/{group,joining}.md`

**Interfaces:** Consumes: `Timeline::rights`. Produces: `invite.create` и `invite.close` для своих ссылок с `Right::Invite`; `Timeline::about_invites` понимает `role.edit`, `role.delete` и `member.role` со своей ролью.

- [ ] **Step 1: тесты** в `timeline/tests.rs`:
  - `invite_works_while_its_author_may_invite`: роль дали, гость вошёл; право забрали, второй гость по другой ссылке получает `BadInvite`, первый остаётся;
  - `links_are_closed_with_the_right`: `about_invites` перед `role.edit`, `role.delete`, `member.role` и правкой «Всех друзей» закрывает неиспользованные ссылки ровно тех, кто теряет право;
  - `own_links_can_be_cancelled_and_others_cannot`;
  - `own_cancel_does_not_throw_out_a_confirmed_guest`: слова `invite.seen` админа сильнее, даже если на отмене стоит время раньше;
  - `only_admins_confirm_guests`;
  - свойства из `tests/timeline.rs` с приглашениями от людей со своей ролью.
- [ ] **Step 2:** падают.
- [ ] **Step 3: код.** Вместо `ranks.contains_key(&invite.author)` в `open_door` и `check_invite` — право. У `Closing` вместо `is_decided` и `rank` один `weight: Weight { Decided(Place), Seen, Own }`, старше тот, кто выше в списке. `Turn::Nobody` различает человека и компьютер, как `Turn::Admin`: украденный компьютер не отменяет ссылок после своего отключения.
- [ ] **Step 4:** проходят. **Step 5: коммит** `feat(protocol): let roles invite friends`.

### Task 4: Права в ядре

**Files:** Create: `crates/core/src/journal/roles.rs`, `crates/core/src/api/{enter,people}.rs`. Modify: `crates/core/src/{store,view,lib}.rs`, `crates/core/src/journal/mod.rs`, `crates/core/src/api/mod.rs`, `crates/core/src/net/hub.rs`, `crates/core/tests/network/*`, `apps/cli/src/chat.rs`, `crates/words/src/lib.rs`, `docs/architecture/core/README.md`

**Interfaces:** Consumes: задачи 2 и 3. Produces:
```rust
pub enum RoleChange {
    Create { card: RoleCard, holders: Vec<UserId> },
    Edit { role: Option<RoleId>, card: RoleCard },
    Delete(RoleId),
    Give { user: UserId, role: Role },
}
impl Core {
    /// What we may do. The window asks nothing else.
    pub async fn rights(&self) -> Result<Rights, CoreError>;
    pub async fn roles(&self) -> Result<Roles, CoreError>;
    /// All of it in one step.
    pub async fn change_roles(&self, changes: Vec<RoleChange>) -> Result<(), CoreError>;
}
pub struct Roles { pub everyone: Rights, pub own: Vec<(RoleId, RoleCard)>, pub founder: Option<UserId> }
```

- [ ] **Step 1: тесты**:
  - `new_group_keeps_channels_for_admins` и `old_group_stays_as_it_was` (на образце 0.1.0);
  - `what_was_taken_away_does_not_work_yesterday`: право удалять чужое забрали, событие от того же человека с датой до этого не считается, а сообщение в поезде без связи остаётся;
  - `roles_change_in_one_step`: создание с людьми, правка, удаление и выдача вместе; у друга нет мига, когда прав меньше, чем до и после;
  - `giving_a_right_writes_one_event`: повторной выдачи нет, когда ничего не забрали;
  - `rights_come_back_after_a_restart`: `control_events` отдаёт `role.*`;
  - по сети: `friend_with_a_role_invites_a_guest`, `lost_right_closes_the_link_at_everyone`;
  - `role_change_in_a_long_history_is_quick`: 100 000 событий, правка «Всех друзей» пересчитывается быстрее двух секунд в релизе (замер, а не проверка в CI).
- [ ] **Step 2:** падают.
- [ ] **Step 3: код.** `Journal::create` пишет `role.edit` для «Всех друзей» с одним `MakeStories` в том же шаге, что и группу. Список видов для `control_events` берётся у протокола, а не из строки запроса. `api/mod.rs` делится: вход в группу в `enter.rs`, люди, роли, решения и ссылки в `people.rs`. Слова отказа: «Тебе это не разрешили. Попроси админа.» В CLI `/role`, `/roles`.
- [ ] **Step 4:** проходят. **Step 5: коммиты** `refactor(core): split what a program asks the core for`, `feat(core): change roles in one step`.

### Task 5: Вместе с каналом стираются тексты

**Files:** Modify: `crates/core/src/{store,search}.rs`, `crates/core/src/journal/mod.rs`, `docs/protocol/chat.md`, `docs/architecture/core/history.md`

**Interfaces:** Produces: `Store::erase_channel(&mut self, channel: &ChannelId) -> Result<Vec<EventId>, StoreError>`; `Store::erase_deleted` считает удалённым и то, что лежит в удалённом канале.

- [ ] **Step 1: тесты**: `texts_go_with_the_channel` (тексты, правки, имена файлов и строки поиска; в файле базы нет байтов текста); `message_that_comes_later_is_erased_too`; `friend_who_was_offline_erases_it_too` (по сети); `refused_deletion_erases_nothing` (удалял тот, у кого нет права); `old_history_is_cleaned_once` (канал «старое» на образце 0.1.0); стёртое по-прежнему передаётся другим и сходится по номерам.
- [ ] **Step 2:** падают. **Step 3: код** в `finish` и в пересчёте после обновления. **Step 4:** проходят.
- [ ] **Step 5: коммит** `feat(core): erase the texts of a deleted channel`.

### Task 6: Вид канала и имя компьютера

**Files:** Modify: `crates/protocol/src/{body,testkit,verdict}.rs`, `wire_format.txt`, `crates/core/src/{view,store}.rs`, `crates/core/src/api/{mod,enter,people}.rs`, `crates/core/src/net/join.rs`, `apps/cli/src/{main,chat}.rs`, `docs/protocol/{chat,events,joining}.md`

**Interfaces:** Produces:
```rust
pub struct ChannelLook { pub icon: u8, pub colour: u8, pub place: u8 }  // 0: as usual
Body::ChannelLook(ChannelLook)              // "channel.look", needs MakePlaces
Body::ProfileDevice { name: String }        // "profile.device", about the device that writes it
pub struct Channel { …, pub look: ChannelLook }
impl Core {
    pub async fn add_channel(&self, name: &str, kind: ChannelKind, look: ChannelLook) -> Result<ChannelId, CoreError>;
    /// Writes only what differs.
    pub async fn change_channel(&self, channel: ChannelId, name: &str, look: ChannelLook) -> Result<(), CoreError>;
    pub async fn computers(&self) -> Result<Vec<Computer>, CoreError>;
}
pub struct Computer { pub device: DeviceId, pub name: Option<String>, pub added_ms: u64, pub is_this: bool, pub is_online: bool }
/// What has become of the other computers of the person who comes in with the 24 words.
pub enum Others { Kept, Gone }
Core::recover(config, phrase, link, others: Others)
Config { …, pub computer: String }
```

- [ ] **Step 1: тесты**: `channel_has_a_look` и `last_look_wins_and_the_name_stays`; `strange_numbers_are_kept` (номер 200 доходит до окна как есть); `second_computer_leaves_the_first_alone` и `gone_computer_is_cut_off_at_once` (по сети, нынешний тест входа по словам остаётся для `Gone`); `computers_are_listed_with_names_and_days`; `cutting_one_off_needs_the_words`; `name_is_written_once_after_an_update` (база 0.1.0 получает `profile.device` при первом открытии и только один раз).
- [ ] **Step 2:** падают.
- [ ] **Step 3: код.** Канал с видом создаётся одним шагом. `How` получает `Another`, он отличается от `Recovery` только тем, что ничего не отключает. День добавления — время `device.add` или `group.create`.
- [ ] **Step 4:** проходят. **Step 5: коммиты** `feat(core): give channels an icon, a colour and a place`, `feat(core): let a person use two computers`.

### Task 7: Свои компьютеры говорят друг с другом

**Files:** Create: `crates/core/src/net/own.rs`. Modify: `crates/protocol/src/sync.rs`, `wire_format.txt`, `crates/core/src/{unread,lib}.rs`, `crates/core/src/net/{hub,session,voice}.rs`, `crates/core/src/api/{mod,voice}.rs`, `docs/protocol/{sync,voice}.md`, `docs/architecture/core/{network,rooms}.md`

**Interfaces:** Produces:
```rust
SyncMsg::Own(Own) = 6                       // only between the devices of one person
pub struct Own { pub is_used: bool, pub read: Vec<ReadMark> }
/// Everything up to here is read in this channel.
pub struct ReadMark { pub channel: ChannelId, pub until: OrderKey }
pub const MAX_READ_MARKS: usize = 1024;
Seat { …, since_ms: u64 }
CoreEvent::{Read, RoomTakenOver}
impl Core { pub fn set_used(&self, is_used: bool); pub fn is_used_elsewhere(&self) -> bool; }
```

- [ ] **Step 1: тесты**:
  - отметки: `read_here_is_read_there`; `mark_does_not_hide_what_nobody_has_read` (старое сообщение друга, пришедшее после прочтения, остаётся новым на обоих); `mark_waits_for_the_message` (отметка пришла раньше самого сообщения); `marks_do_not_go_round_in_circles`; `marks_of_a_stranger_are_ignored`; `friends_do_not_get_the_marks`;
  - комната: `second_computer_takes_the_seat` (первый вышел, `RoomTakenOver`, показ экрана закрыт); `two_own_computers_meet_and_one_leaves_the_room`; `wrong_clock_does_not_give_the_seat_back`;
  - `is_used_elsewhere` только пока тот компьютер в сети.
- [ ] **Step 2:** падают.
- [ ] **Step 3: код.** Отметка говорит «прочитано всё до этого места по времени», и ставит её тот, у кого до этого места нет ни одного нового. Применяют её при получении, когда приходит названное сообщение и когда история догнала. Время посадки всегда больше, чем у своего другого компьютера, если его видно. Уходит тот, кто сел раньше, при равенстве тот, чей номер меньше.
- [ ] **Step 4:** проходят. **Step 5: коммит** `feat(core): let the computers of one person agree`.

### Task 8: Окно спрашивает «что мне можно», каналы получают вид

**Files:** Create: `apps/desktop/src/engine/{group,obey}.rs`, `crates/ui/src/look/signs.rs`. Modify: `apps/desktop/src/engine/mod.rs`, `crates/ui/src/{link,words}.rs`, `crates/ui/src/board/{mod,naming}.rs`, `crates/ui/src/scene/{mod,place}.rs`, `crates/ui/src/group/{mod,channels,sidebar,voice,messages,cargo}.rs`, `crates/ui/src/room/*`, `crates/ui/src/options/friends.rs`, `crates/ui/src/look/icons.rs`, `crates/ui/examples/look/*`, `crates/ui/tests/{boards,channels,chat,files,friends,rooms}.rs`, `docs/architecture/window.md`

**Interfaces:** Consumes: `Core::{rights, roles, change_channel}`. Produces:
```rust
Group { …, pub can: Rights, pub roles: Vec<(RoleId, RoleCard)>, pub everyone: Rights, pub founder: Option<UserId> }
Person { …, pub role: Role }                 // instead of `admin`
Channel { …, pub look: ChannelLook }  Room { …, pub look: ChannelLook }
Command::AddChannel { name, for_voice: bool, look }  // instead of AddChannel and AddRoom
Command::ChangeChannel { channel, name, look }       // instead of RenameChannel
/// look/signs.rs
pub fn icon(number: u8, for_voice: bool) -> IconName;
pub fn colour(number: u8, ground: Ground, cx: &App) -> Option<Hsla>;   // readable on this ground
impl Place { pub fn of(channel: &Channel) -> Place }                   // the chosen one or by the id
```
Элементы: `("icon", n)`, `("tone", n)`, `("place", n)` в окошке.

- [ ] **Step 1: тесты**:
  - `buttons_follow_the_rights`: для каждого права группа с ним и без него — «Новый канал», «Новая комната», «Изменить», «Удалить», значок приглашения, удаление чужого, запрет файла;
  - `new_channel_gets_an_icon_a_colour_and_a_place`: выбор уходит номерами, значок и пейзаж в окошке меняются сразу;
  - `nothing_changed_sends_nothing`; `strange_number_is_drawn_as_usual`;
  - `every_tone_is_readable`: восемь цветов на всех листах и пейзажах не хуже 4,5 к 1 для значка с именем;
  - `own_place_is_stronger_than_the_shared_one`; `deletion_says_that_nothing_comes_back`;
  - `every_icon_can_be_drawn` знает новые.
- [ ] **Step 2:** падают.
- [ ] **Step 3: код.** Иконка стоит слева от имени в списке, в заголовке переписки, в поиске и на комнате. Окошко по макету: сетка иконок, точки цветов, пять мест с картинкой и подписью; пейзаж сверху живой. В окне высотой 480 окошко прокручивается, кнопки видны. `engine/mod.rs` делится на «что показать» и «что сделать».
- [ ] **Step 4:** проходят, снимки на тёмном и светлом листе, 1180×760 и 720×480.
- [ ] **Step 5: коммиты** `refactor(desktop): split the engine`, `refactor(ui): ask what the person may do`, `feat(ui): choose an icon, a colour and a place for a channel`.

### Task 9: Вкладка «Роли»

**Files:** Create: `crates/ui/src/options/roles/{mod,draft}.rs`, `crates/ui/tests/roles.rs`. Modify: `crates/ui/src/{link,words}.rs`, `crates/ui/src/options/{mod,friends}.rs`, `crates/ui/src/group/{messages,sidebar}.rs`, `crates/ui/src/faces.rs`, `apps/desktop/src/engine/{group,obey,household}.rs`, `docs/{architecture,guides}/window.md`

**Interfaces:** Consumes: `Page::{unsaved, save, forget}`, `Core::change_roles`. Produces: `Tab::Roles`, видна только тем, у кого `Right::Judge`; `Command::ChangeRoles(Vec<RoleChange>)`, `Update::RolesFailed(String)`; `draft::Draft { fn of(&Group), fn changes(&self, &Group) -> Vec<RoleChange> }` без окна и рисования; элемент подписи `("badge", user)`.

- [ ] **Step 1: тесты** черновика в `draft.rs`, вкладки в `tests/roles.rs`:
  - `switches_wait_for_the_button`; `one_role_for_one_person` (отметил здесь — снялся там); `new_role_begins_with_nothing_but_a_name`; `deleted_role_asks_and_leaves_plain_friends`;
  - `draft_of_roles_survives_the_news_of_another_admin`; `refused_change_stays_on_the_screen`;
  - `founder_and_senior_admins_cannot_be_unchecked`; `making_an_admin_asks_once_more` (как сейчас в «Друзьях»);
  - `role_is_written_beside_the_name`: в переписке, в списке «Друзья», у своего имени в профиле; слишком длинное имя роли обрезается, имя друга остаётся целым;
  - `member_without_rights_sees_no_tab`; всё нажимается в 720×480.
- [ ] **Step 2:** падают.
- [ ] **Step 3: код** по макету: слева список ролей с числом людей, справа карточка, цвета и люди кнопками, переключатели по разделам. В «Друзьях» роль друга выбирается списком и меняется сразу, как сейчас админ. Полоса «Роли изменены, у друзей пока всё по-старому».
- [ ] **Step 4:** проходят, снимки. **Step 5: коммит** `feat(ui): make roles and give them to friends`.

### Task 10: «Мои компьютеры» и вход по словам

**Files:** Create: `crates/ui/src/options/computers.rs`, `crates/ui/tests/computers.rs`. Modify: `crates/ui/src/{welcome,link,words}.rs`, `crates/ui/src/options/{mod,oath}.rs`, `crates/ui/tests/{welcome,safety}.rs`, `apps/desktop/src/engine/{group,obey,household}.rs`, `docs/{architecture,guides}/window.md`. Delete: `crates/ui/src/options/safety.rs`

**Interfaces:** Consumes: `Core::computers`, `Others`. Produces: `Tab::Computers` вместо `Tab::Safety`; `Group::computers: Vec<Computer>`; `Command::Recover { phrase, link, others }`; `Deed::CutOff(DeviceId)` вместо `CutOffThisComputer`; `Command::Enter` ничего не меняет, `Update::RoomTakenOver`.

- [ ] **Step 1: тесты**: `computers_say_what_they_are`; `another_is_cut_off_with_the_words`; `link_for_another_computer_is_copied`; `coming_back_asks_about_the_old_one` (без ответа «Войти» не нажимается, оба ответа доходят до ядра); `advice_and_farewell_are_still_here` (всё, что проверяли тесты «Безопасности»); `taken_over_room_says_so`; друг с двух компьютеров в списке один.
- [ ] **Step 2:** падают.
- [ ] **Step 3: код** по макету. На первом экране под словами вопрос «Что стало со старым компьютером?» и два ответа: «Он у меня» и «Его украли или он сломан», под каждым одна строка о том, что будет.
- [ ] **Step 4:** проходят, снимки. **Step 5: коммит** `feat(ui): show the computers of the person`.

### Task 11: Уведомление на том компьютере, за которым сидят, и кадры по монитору зрителя

**Files:** Create: `apps/desktop/src/hands.rs`. Modify: `apps/desktop/src/{main,notices}.rs`, `apps/desktop/src/engine/{mod,cinema}.rs`, `crates/protocol/src/ask.rs`, `wire_format.txt`, `crates/core/src/net/{ask,screen}.rs`, `crates/core/src/api/screen.rs`, `crates/ui/src/{link,room/*}.rs`, `docs/protocol/screen.md`, `docs/architecture/core/rooms.md`

**Interfaces:** Consumes: `Core::{set_used, is_used_elsewhere}`. Produces:
```rust
/// How long nobody has touched the mouse or the keyboard. `None` if the system does not tell.
pub trait Hands: Send + Sync { fn idle(&self) -> Option<Duration>; }
Ask::Screen { take, codecs, fps: u16 }      // 0: as many as there are
Core::watch(device, fps: Option<u32>)
```

- [ ] **Step 1: тесты**: `notice_goes_where_the_person_is` (здесь работают; работают там; никто нигде — оба; система не говорит — считается открытое впереди окно); `call_by_name_follows_the_same_rule`; `viewer_gets_as_many_pictures_as_the_monitor_shows` (показ 120, зритель 60, другой зритель 120); `strange_rate_is_no_harm` (0, 1 и 65535).
- [ ] **Step 2:** падают.
- [ ] **Step 3: код.** Частоту окно берёт из `Window::refresh_interval` и сообщает при переезде на другой монитор. Кадры сверх просьбы не сжимаются. Для `Hands` сначала смотрим, что уже есть среди зависимостей; новая библиотека попадает в описание PR вместе с причиной.
- [ ] **Step 4:** проходят. **Step 5: коммиты** `feat(desktop): notify where the person is`, `feat(core): send no more pictures than the viewer can see`.

---

## Проверка всего этапа

- [ ] `just check` и тесты всей мастерской зелёные; `wire_format` изменился только добавлением строк у событий.
- [ ] Настоящая программа с двумя своими папками данных: роль дали, друг создал канал с иконкой, право забрали, канал остался, кнопка пропала; второй компьютер вошёл по словам, прочитанное перешло, комната пересела.
- [ ] База 0.1.0 открывается настоящей программой, ничего не пропало.
- [ ] Снимки: «Роли», «Мои компьютеры», окошко канала, первый экран — тёмный и светлый лист, 1180×760 и 720×480.
- [ ] README, `docs/protocol`, `docs/architecture` и `docs/guides` говорят то же, что код.
