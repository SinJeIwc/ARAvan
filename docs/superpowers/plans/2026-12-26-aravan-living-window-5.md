# ARAvan: живое окно, этап 5 — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Всё хозяйство группы делается в окне: права, приглашения, помощь после кражи, проверка связи, свои наборы вида и выбор логотипа.

**Architecture:** Справа появляется четвёртая панель, «Группа», отдельным видом `Household`, как уже сделаны «Вид», «Звук» и «Поиск». Она сама ничего не решает: спрашивает программу командами и показывает ответы. Всё, что требует 24 слов, идёт одной командой `Swear` и одним диалогом. Наборы вида и логотип — это те же настройки `Taste`. Протокол не меняется.

**Tech Stack:** GPUI 0.3 через `gpui-kit` 1.1.0, iroh 1.7 с признаком `unstable-net-report` (без него библиотека не говорит, какой у роутера NAT). `tracing-subscriber` уже стоит у терминальной программы, теперь он нужен и оконной. Новых библиотек в сборке нет.

**Spec:** [2026-12-25-aravan-living-window-design.md](../specs/2026-12-25-aravan-living-window-design.md), этап 5; [ТЗ](../specs/2026-12-08-aravan-design.md), 7.10 (диагностика, проверка сети) и 7.15 (заражённое устройство).

## Решения этого плана, которых нет в дизайне

- **Панель «Группа» с тремя вкладками:** «Люди», «Защита», «Связь». Открывается кнопкой у слова «Друзья», из меню под своим именем и нажатием на друга: тогда его карточка сразу раскрыта.
- **Кнопки есть только там, где они сработают.** Админ решает о тех, кто не админ или стал им позже. У остальных вместо кнопок написано, кто может решить.
- **«Мой компьютер заражён» сначала предлагает безопасный путь.** ТЗ просит здесь же ввести 24 слова и отключить этот компьютер. Но вирус, который следит за клавиатурой, узнает слова, а это хуже, чем украденный ключ устройства. Поэтому сверху стоит: войди по словам на чистом компьютере, и этот отключится сам, или попроси админа приостановить тебя. Отключить прямо здесь тоже можно, с предупреждением.
- **Кто больше не в группе, видит это вместо поля для сообщений** и может начать заново, не удаляя папок руками. Раньше об этом говорило только всплывающее сообщение.
- **Переименовать и удалить канал, сменить своё имя.** В дизайне этого нет, но без этого опечатка в названии или в имени остаётся навсегда. Права уже есть в протоколе.
- **Журнал для разбора поломок живёт в памяти,** последние 512 КБ строк. На диск он попадает, только когда человек нажал «Сохранить журнал» или программа упала. В нём нет сообщений, слов и ключей, но есть адреса друзей, и окно об этом говорит.
- **Свои наборы вида** лежат в `looks.json` рядом с `look.json`, до двадцати. Четыре старые темы показаны там же как готовые. Своя картинка в набор не входит, как и в файл для друга.
- **Логотип — это настройка вида** `logo`. Живут все восемь: покачиваются и моргают, кто умеет. Значок у часов меняется сразу, у файла остаётся прежним. Картинки для часов сделаны заранее той же страницей, что и сейчас.

## Global Constraints

- Байты протокола не меняются, `wire_format` не трогаем. Версия остаётся 3.1.
- Строки на русском, в `crates/ui/src/words.rs`; то, что говорят и терминал, и окно, — в `crates/words`. `crates/ui` не знает ни ядра, ни диска. Без `unsafe`.
- В экранах нет своих цветов: они берутся из темы и из `Guise`. Цвета логотипов лежат в `scene/logo.rs`.
- 24 слова не попадают ни в журнал, ни в `Debug`, и поле с ними очищается, когда диалог закрыт.
- Опасное (удалить человека, отменить решение, удалить канал) всегда переспрашивает.
- Пока панель закрыта, она ничего не спрашивает у программы. Вкладка «Связь» спрашивает раз в две секунды, пока она перед глазами.
- Ветка `feat/window-household`, каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. **Слова введены с ошибкой.** Диалог остаётся, слова в нём тоже, причина написана рядом; ничего не сделано. Тест: `wrong_words_can_be_corrected` (задача 3).
2. **Последний админ хочет выйти или снять с себя права.** Понятный отказ, а не группа без админа. Тест: `last_admin_stays` (задача 3).
3. **Пока карточка друга открыта, другой админ его удалил или разжаловал меня.** Карточка исчезает или теряет кнопки, запоздалое нажатие даёт объяснение. Тест: `card_follows_the_group` (задача 2).
4. **Нет интернета или сети вообще.** Проверка не крутится вечно, а говорит, что не вышло. Тест: `check_without_a_network_ends` (задача 5).
5. **Файл с наборами испорчен, набор назван именем в тысячу знаков или таким же, как другой.** Окно открывается, имя обрезано, набор с тем же именем заменён. Тест: `sets_survive_anything` (задача 6).

---

## Файлы

```
crates/protocol/src/timeline/mod.rs  # кто старше кого
crates/core/src/api/mod.rs           # кто я в группе, имя, канал, сеть
crates/core/src/net/reach.rs         # что известно о сети этого компьютера
crates/ui/src/household/mod.rs       # панель «Группа» и её вкладки
crates/ui/src/household/people.rs    # карточки людей и приглашения
crates/ui/src/household/safety.rs    # вкладка «Защита»
crates/ui/src/household/oath.rs      # диалог с 24 словами
crates/ui/src/household/links.rs     # вкладка «Связь»
crates/ui/src/tune/sets.rs           # свои наборы вида
crates/ui/src/scene/logo/            # восемь логотипов
apps/desktop/src/engine/household.rs # команды панели
apps/desktop/src/diary.rs            # журнал в памяти
apps/desktop/src/taste.rs            # looks.json
apps/desktop/icon/tray/*.png         # значки у часов
```

---

### Task 1: Ядро знает, кто старше, и кто мы в группе

**Files:** Modify: `crates/protocol/src/timeline/mod.rs`, `crates/core/src/{view.rs,api/mod.rs,lib.rs}`; Test: `crates/protocol/src/timeline/tests*`, `crates/core/tests/core/*`; Docs: `docs/architecture/core/README.md`

**Interfaces:** Produces:
```rust
// protocol
impl Timeline { pub fn may_decide_about(&self, admin: &UserId, user: &UserId) -> bool }
// core
pub struct Person { …, pub is_under_us: bool }     // view::Person
pub enum Standing { Member, Suspended, CutOff, Out }
impl Core {
    pub async fn standing(&self) -> Result<Standing, CoreError>;
    pub async fn set_name(&self, name: &str) -> Result<(), CoreError>;
    pub async fn rename_channel(&self, channel: ChannelId, name: &str) -> Result<(), CoreError>;
}
```

- [ ] **Step 1: Тест протокола** `only_a_senior_admin_decides`: создатель решает о втором админе и об участнике, второй админ — об участнике, но не о создателе; участник ни о ком; никто о себе; приостановленный админ ни о ком.
- [ ] **Step 2: Тесты ядра.** `standing_is_known`: участник → `Member`; приостановили → `Suspended`; удалили (с этим узлом на связи) → `Out`; отозвали устройство → `CutOff`. `new_name_keeps_the_picture`: после `set_avatar` и `set_name("Борис")` у друга новое имя и та же картинка; такое же имя ничего не пишет. `admin_renames_a_channel`: у друга новое имя канала, участнику отказано с `NotAdmin`.
- [ ] **Step 3: Запустить** `cargo test -p aravan-protocol -p aravan-core --all-features`. Expected: не собирается, методов нет.
- [ ] **Step 4: Реализация.** `may_decide_about` смотрит в `ranks` тем же правилом, что `require_senior`. `standing`: нет в `members` → `Out`; `last_valid_seq` своего устройства известен → `CutOff`; `suspended` → `Suspended`.
- [ ] **Step 5: Запустить снова.** Expected: PASS, `wire_format` не тронут.
- [ ] **Step 6: Commit** `feat(core): tell who may decide about whom`

### Task 2: Панель «Группа» и вкладка «Люди»

**Files:** Create: `crates/ui/src/household/{mod.rs,people.rs}`, `apps/desktop/src/engine/household.rs`; Modify: `crates/ui/src/{link.rs,lib.rs,words.rs}`, `crates/ui/src/group/{mod.rs,sidebar.rs}`, `apps/desktop/src/engine/{mod.rs,tests.rs}`, `crates/ui/examples/look/main.rs`; Test: `crates/ui/tests/household.rs`, `apps/desktop/src/engine/tests/household.rs`

**Interfaces:** Consumes: задача 1. Produces в `link.rs`:
```rust
pub struct Person { …, pub is_under_us: bool }
pub struct Group { …, pub standing: Standing, pub gone: Vec<(UserId, String)> }
pub enum Standing { Member, Suspended, CutOff, Out, Unwelcome }
pub struct Invite { pub id: EventId, pub by: UserId, pub left_ms: u64 }
pub struct Decision { pub id: EventId, pub ago_ms: u64, pub what: String }
Command::{SetAdmin { user, admin: bool }, Suspend { user, suspended: bool }, Remove(UserId),
          AskInvites, CancelInvite(EventId), AskDecisions(UserId), Disown { by: UserId, decision: EventId }}
Update::{Invites(Vec<Invite>), Decisions { by: UserId, decisions: Vec<Decision> }}
```
`Panel::Household`, `Household::{new, show_group, hear, show, open_card}`; `Tab::{People, Safety, Links}`.

- [ ] **Step 1: Тесты окна.** `friend_opens_the_card`: нажатие на друга открывает панель с его карточкой. `admin_decides_about_a_friend`: «Сделать админом» шлёт `SetAdmin`, «Приостановить» — `Suspend`, «Убрать из группы» сначала спрашивает и только потом шлёт `Remove`. `buttons_are_there_only_if_they_work`: у старшего админа и у себя кнопок нет, у участника их нет ни у кого. `card_follows_the_group`: друга удалили — карточка пропала; меня разжаловали — кнопок нет. `invites_are_listed_and_cancelled`. `decisions_of_a_thief_are_undone`: «Что решали от его имени» → список → «Это был вор» у второго → вопрос → `Disown` со вторым решением.
- [ ] **Step 2: Тесты программы.** `admin_manages_the_group`: через `Link` сделать админом, приостановить, вернуть, удалить; окно каждый раз видит новую `Group`. `open_invites_are_told`: создать, отменить, список пуст. `decision_is_undone`: Боря-«вор» удалил Васю, создатель отменяет, Вася снова в группе; `gone` показывает удалённого, пока он удалён.
- [ ] **Step 3: Запустить** `cargo test -p aravan-ui --all-features --test household`. Expected: не собирается.
- [ ] **Step 4: Реализация** окна, программы и демонстрации. Панель закрытая ничего не шлёт; открытая спрашивает `AskInvites` (только админ) при открытии и на каждую новую `Group`.
- [ ] **Step 5: Запустить** окно и программу. Expected: PASS.
- [ ] **Step 6: Посмотреть глазами** тёмный и светлый лист, 1280×800 и 900×640.
- [ ] **Step 7: Commit** `feat(ui): manage people and invites in the window`

### Task 3: Вкладка «Защита» и 24 слова

**Files:** Create: `crates/ui/src/household/{safety.rs,oath.rs}`; Modify: `link.rs`, `words.rs`, `group/{mod.rs,composer.rs}`, `welcome.rs`, `apps/desktop/src/engine/{mod.rs,household.rs}`; Test: те же файлы, что в задаче 2

**Interfaces:** Produces:
```rust
pub enum Deed { StepDown, Leave, CutOffThisComputer, Disown(EventId) }
Command::{Swear { deed: Deed, words: String }, StartOver, GoBack}
Update::{Sworn { trouble: Option<String> }, Outside { trouble, has_group: bool }}
```

- [ ] **Step 1: Тесты окна.** `wrong_words_can_be_corrected`: `Sworn { trouble: Some(..) }` оставляет диалог и текст; второй ответ без ошибки закрывает его, и поле пусто при новом открытии. `infected_computer_is_advised_first`: совет стоит выше кнопки с отключением. `who_is_out_sees_it_instead_of_the_field`: для `Suspended`, `CutOff`, `Out`, `Unwelcome` поля нет, есть причина; для трёх последних — кнопка, она шлёт `StartOver`. `own_decisions_are_shown_if_there_are_any`.
- [ ] **Step 2: Тесты программы.** `last_admin_stays`: `Swear(Leave)` и `Swear(StepDown)` единственного админа → `Sworn` с объяснением, группа та же. `member_leaves_and_friends_hear`: друг видит, что его нет; у него самого `Standing::Out`; `StartOver` → `Outside`, и новая группа создаётся. `cut_off_computer_comes_back_with_words`. `unwelcome_can_come_in_again`: удалённый, пока был не в сети, видит `Unwelcome` и входит по новой ссылке. `one_can_go_back`: `StartOver`, потом `GoBack` — та же группа.
- [ ] **Step 3: Запустить.** Expected: FAIL.
- [ ] **Step 4: Реализация.** `Unwelcome` помнит программа: ставится по `CoreEvent::NotWelcome`, снимается, когда кто-то соединился. `GoBack` снова зовёт `Core::open`.
- [ ] **Step 5: Запустить.** Expected: PASS. Проверить `logs.rs`: слов в журнале нет.
- [ ] **Step 6: Commit** `feat(ui): help when a computer is stolen or infected`

### Task 4: Каналы и своё имя

**Files:** Modify: `link.rs` (`Command::{RenameChannel { channel, name }, DeleteChannel(ChannelId), SetName(String)}`), `group/{sidebar.rs,voice.rs,dialogs.rs}`, `tune/me.rs`, `words.rs`, `engine/{mod.rs,household.rs}`; Test: `crates/ui/tests/{household,me}.rs`, `engine/tests/household.rs`

- [ ] **Step 1: Тесты.** `admin_renames_and_deletes_a_channel`: в меню канала и комнаты у админа есть оба пункта, у участника их нет; имя в поле уже стоит; удаление переспрашивает и говорит, что пропадёт и переписка. `open_channel_was_deleted`: окно переходит на соседний. `name_is_changed_once`: в «Я» поле с именем, отправляется по Enter или когда поле потеряло фокус; пустое и прежнее не отправляются.
- [ ] **Step 2: Запустить.** Expected: FAIL.
- [ ] **Step 3: Реализация**, **Step 4: запустить**, Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): rename channels and oneself`

### Task 5: Вкладка «Связь», проверка сети и журнал

**Files:** Create: `crates/core/src/net/reach.rs`, `crates/ui/src/household/links.rs`, `apps/desktop/src/diary.rs`; Modify: `crates/core/{Cargo.toml,src/net/mod.rs,src/api/mod.rs}`, `apps/desktop/{Cargo.toml,src/main.rs,src/engine/*}`, `apps/cli/src/chat.rs` (`/network`), `crates/words/src/lib.rs`

**Interfaces:** Produces:
```rust
// core
pub struct Surroundings { pub reach: Reach, pub address: Option<IpAddr>, pub has_ipv6: bool, pub relay_ms: Option<u32> }
pub enum Reach { Unknown, Blocked, Strict, Usual, Open }
impl Core { pub async fn surroundings(&self) -> Surroundings }   // не дольше 10 секунд
// link
pub struct Path { pub user: UserId, pub direct: bool, pub rtt_ms: Option<u32> }
pub struct Check { pub verdict: String, pub about: String, pub fits_a_node: bool, pub details: Vec<(String, String)> }
Command::{AskPaths, CheckNetwork, SaveDiary}; Update::{Paths(Vec<Path>), Network(Check)}
```

- [ ] **Step 1: Тесты ядра** на чистой функции `judge(report, own_ip, addrs)`: нет UDP → `Blocked`; адрес меняется от сервера к серверу → `Strict`; свой адрес на самом компьютере → `Open`; роутер открыл порт на том же внешнем адресе → `Open`; роутер открыл порт, но на сером адресе → `Usual`; отчёта нет → `Unknown`. `check_without_a_network_ends`: `Network::Local` отвечает `Unknown` быстрее, чем за 11 секунд.
- [ ] **Step 2: Тесты окна.** `paths_are_asked_only_while_they_are_seen`: на вкладке `AskPaths` раз в 2 с, после ухода — ни одного. `way_to_a_friend_is_shown`: «напрямую, 24 мс» и «через ретранслятор». `verdict_is_told`.
- [ ] **Step 3: Тесты журнала.** `diary_forgets_the_oldest`: не больше 512 КБ, последние строки на месте. `diary_has_no_secrets`: на `Core` с созданием группы, приглашением, сообщением и `phrase` в журнале нет ни слов, ни текста, ни секрета. `saved_diary_tells_about_the_computer`: версия, система, проверка сети, пути без имён друзей.
- [ ] **Step 4: Реализация.** Падение пишет `crash.txt` в папку данных через `std::panic::set_hook`: место, причина, журнал. При следующем запуске окно говорит, где он лежит.
- [ ] **Step 5: Живая проверка** на этом компьютере: `aravan-cli … /network` в своей временной папке и группе.
- [ ] **Step 6: Commit** двумя: `feat(core): tell how the network looks from here`, `feat(ui): show the ways to friends and save the log`

### Task 6: Свои наборы вида

**Files:** Create: `crates/ui/src/tune/sets.rs`; Modify: `link.rs`, `look/taste.rs`, `tune/mod.rs`, `words.rs`, `apps/desktop/src/{taste.rs,engine/mod.rs}`; Test: `crates/ui/tests/tune.rs`, `apps/desktop/src/taste.rs`

**Interfaces:** Produces:
```rust
pub struct Set { pub name: String, pub taste: Taste }       // look::Set, serde
Command::Sets(Vec<Set>); Update::Sets(Vec<Set>)
pub const MOST_SETS: usize = 20; pub const SET_NAME: usize = 24;
```

- [ ] **Step 1: Тесты.** `own_set_is_kept_and_worn`: «Сохранить этот вид» → имя → набор в ряду, `Command::Sets`; другие настройки → нажать набор → вид вернулся, движение осталось своим. `set_is_deleted_after_a_question`. `ready_sets_cannot_be_deleted`. `sets_survive_anything`: мусор в `looks.json` → пусто; имя обрезано до 24 знаков; одинаковое имя заменяет; двадцать первый не сохраняется, и окно говорит почему.
- [ ] **Step 2: FAIL → реализация → PASS.** Набор в ряду — маленький вид: пейзаж этого набора и полоска листа с цветом выделения.
- [ ] **Step 3: Commit** `feat(ui): keep own sets of settings`

### Task 7: Выбор логотипа

**Files:** Create: `crates/ui/src/scene/logo/{mod.rs,face.rs,bubble.rs,phones.rs,humps.rs,line.rs,sunset.rs,loaf.rs,rock.rs}`, `apps/desktop/icon/tray/*.png`; Modify: `scene/{badge.rs,outline.rs,mod.rs}`, `look/taste.rs`, `tune/mod.rs`, `apps/desktop/src/{tray.rs,program.rs}`, `docs/design/mockup/export.html`

**Interfaces:** Produces: `pub enum Logo { Face, Bubble, Phones, Humps, Line, Sunset, Loaf, Rock }` с `ALL`, `name()`; `Taste.logo: Logo`; `Tray::wear(Logo)`.

- [ ] **Step 1: Тесты.** `every_logo_stays_inside_the_square`: все точки всех логотипов во всех позах не выходят за скруглённый квадрат больше чем на 2 из 512. `logo_is_chosen`: восемь картинок в «Окно», нажатие меняет `Taste.logo`. `every_logo_has_an_icon`: у каждого есть картинка 32×32. `old_look_wears_the_first_logo`: `look.json` без `logo` читается.
- [ ] **Step 2: FAIL → реализация → PASS.** В GPUI нельзя обрезать по кривой, поэтому у трёх логотипов, которые выходят за край, нижний край проведён по самому квадрату.
- [ ] **Step 3: Посмотреть** все восемь рядом: 28, 84 и 32 точки, тёмный и светлый лист.
- [ ] **Step 4: Commit** `feat(ui): choose the logo`

### Task 8: Документация, снимки, проверка

**Files:** Modify: `docs/guides/{window.md,cli.md}`, `docs/architecture/{window.md,README.md,core/README.md}`, `docs/design/README.md`, `docs/README.md`, `docs/measurements.md`, `README.md`; Create: `docs/design/group.jpg`

- [ ] Описать панель, защиту после кражи, проверку сети, журнал, наборы и логотипы; убрать «в окне этого пока нет».
- [ ] Снимки `docs/design/group.jpg` и свежий `window.jpg`, если вид изменился.
- [ ] `cargo fmt --check`, clippy без предупреждений, wasm-сборка протокола, все тесты. Expected: всё чисто.
- [ ] **Commit** `docs: describe how a group is looked after`
