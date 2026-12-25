# ARAvan: окно — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Программа с окном в виде «Свет», в которой можно создать группу, войти по ссылке и переписываться. Закрытое окно не держит память, программа живёт в трее и сообщает о новом.

**Architecture:** Экраны лежат в `crates/ui` и не знают о ядре: они шлют `Command` и получают `Update`. В `apps/desktop` живёт `Engine`: он владеет `Core`, выполняет команды и рассказывает окну новости. Окно создаётся, когда его открывают, и уничтожается, когда закрывают, а `Engine` продолжает работать. Там же трей, автозапуск и уведомления.

**Tech Stack:** GPUI 0.3 через `gpui-kit` 1.1.0, tokio, `tray-icon` 0.27, `auto-launch`; ядро и протокол без новых зависимостей.

**Spec:** [2026-12-08-aravan-design.md](../specs/2026-12-08-aravan-design.md), разделы 2, 7.1, 7.9, 7.10, 7.15. Вид: [docs/design](../../design/README.md).

## Решения этого плана, которых нет в ТЗ

- **Показываем только то, что работает.** Комнаты, реакции, файлы и поиск есть на макете, но появятся вместе со своими этапами. Кнопок-пустышек нет, поэтому пока в окне две колонки: слева каналы и друзья, справа переписка.
- **Свет берётся из встроенных картинок.** Пока в чате нет картинок, у каждого канала своя из набора, выбранная по его номеру. Она одинаковая у всех друзей. Когда появятся файлы, свет начнёт брать цвет из настоящих.
- **Непрочитанное хранит ядро.** Отметка «дочитал досюда» лежит в базе на этом компьютере и друзьям не уходит. Схема базы становится второй версии, первая обновляется сама.
- **Объяснения ошибок общие.** Сейчас они лежат в терминале. Окну нужны те же фразы, поэтому они переезжают в `crates/words`, а советы про команды терминал дописывает сам.
- **Второй запуск открывает окно первого.** Программы находят друг друга через канал на этом же компьютере (named pipe или Unix-сокет из tokio, без новой библиотеки).

## Global Constraints

- Цвета, скругления и шрифты берутся из темы. В коде экранов нет `rgb`, `rgba` и `hsla`; своих цветов у GPUI Kit не хватает, недостающие лежат рядом в `crates/ui/src/look`.
- GPUI и GPUI Kit закреплены точно: `gpui-kit = "=1.1.0"`.
- «В фоне до 60 МБ памяти, в простое почти 0% процессора»; окно открывается быстрее секунды (7.9).
- Ссылки открываются только во внешнем браузере, только `http` и `https`, и адрес всегда виден целиком (7.15). Ничего из сообщений само из интернета не загружается.
- Интерфейс на русском, строки экранов собраны в `crates/ui/src/words.rs`.
- Тексты сообщений, фраза и ссылки-приглашения не попадают в логи и в `Debug`.
- `#![forbid(unsafe_code)]` во всех новых crate.
- Экраны проверяются тестами `#[gpui_kit::test]` с поддельным `Engine`, сам `Engine` — с настоящим `Core` без интернета.
- Код попадает в `main` только через PR. Ветка — `feat/window`.
- Каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. **Окно закрыли, пока выполнялась команда.** Сообщение всё равно уходит, программа не падает, новое окно показывает верное состояние. Тест: `closing_the_window_does_not_lose_a_message` (задача 4).
2. **После ночи офлайн пришло двести сообщений.** Одно уведомление на канал, а не двести. Тест: `a_flood_becomes_one_notice` (задача 7).
3. **Сообщение не удалось отправить.** Текст остаётся в поле, причина видна рядом. Тест: `failed_message_stays_in_the_field` (задача 6).
4. **Очень длинное имя, слово без пробелов или сто строк в одном сообщении.** Колонки не разъезжаются. Тест: `long_words_do_not_widen_the_window` (задача 6).
5. **Человек читает старое, а внизу пишут новое.** Лента не прыгает, пока он сам не вернётся вниз. Тест: `reading_old_messages_is_not_interrupted` (задача 6).

---

## Файлы

```
crates/words/src/lib.rs            # объяснения ошибок ядра, общие для приложений
crates/ui/src/lib.rs               # что нужно приложению: Window, Link, init
crates/ui/src/link.rs              # Command, Update и то, что они носят
crates/ui/src/look/                # тема, шрифты, свет, аватары
crates/ui/src/words.rs             # строки экранов
crates/ui/src/window.rs            # корень окна: какой экран показать
crates/ui/src/welcome.rs           # создать, войти, вернуться
crates/ui/src/group/               # каналы, друзья, лента, поле ввода, приглашение
crates/ui/assets/                  # тема, шрифт Onest, картинки света
apps/desktop/src/main.rs           # запуск
apps/desktop/src/engine.rs         # Core ↔ окно
apps/desktop/src/notices.rs        # о чём сообщать, когда окно не смотрят
apps/desktop/src/{tray,autostart,single}.rs
docs/design/                       # вид «Свет», картинки
docs/architecture/window.md        # как окно устроено
```

---

### Task 1: Ядро помнит, что прочитано

**Files:**
- Modify: `crates/core/src/store.rs` (схема 2), `view.rs`, `api.rs`, `docs/architecture/core/history.md`
- Test: `store.rs`, `crates/core/tests/core.rs`

**Interfaces:**
- Produces, всё на `Core`:
  - `async fn group_name(&self) -> Result<String, CoreError>` — из первого события, через `clean_line`.
  - `async fn message(&self, id: EventId) -> Result<Option<(ChannelId, Message)>, CoreError>` — для правок и удалений отдаёт само сообщение, к которому они относятся.
  - `async fn unread(&self) -> Result<HashMap<ChannelId, usize>, CoreError>` — принятые чужие `message.create` после отметки, без удалённых.
  - `async fn mark_read(&self, channel: ChannelId) -> Result<(), CoreError>` — до последнего сообщения, назад не двигается.
- Таблица `reads(channel BLOB PRIMARY KEY, pos BLOB NOT NULL) STRICT`. База версии 1 обновляется при открытии одной транзакцией.

- [ ] **Step 1: Падающие тесты:** `old_database_is_upgraded` (файл версии 1 с событиями открывается, события на месте, версия 2), `new_messages_are_unread_until_read`, `own_and_deleted_messages_are_not_unread`, `read_mark_survives_a_restart`, `late_old_message_counts_as_unread_only_if_after_the_mark`, `group_knows_its_name`, `message_is_found_through_its_edit`.
- [ ] **Step 2: Run** `cargo test -p aravan-core --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(core): remember what was read`

---

### Task 2: Общие объяснения ошибок

**Files:**
- Create: `crates/words/Cargo.toml`, `crates/words/src/lib.rs`
- Modify: `apps/cli/src/{text,main,chat}.rs`, `docs/architecture/{README,apps}.md`

**Interfaces:**
- Produces: `fn explain(error: &CoreError) -> String`, `fn clock(ahead_ms: i64) -> String`. Ни команд терминала, ни кнопок окна в этих фразах нет.
- `apps/cli/src/text.rs` оставляет `NO_GROUP` и `explain`, который дописывает к общей фразе подсказку с командой там, где она была.

- [ ] **Step 1: Падающие тесты:** `explanations_do_not_mention_commands` (все варианты `CoreError`, до которых можно дотянуться, не содержат `--` и `/`), в терминале `lost_keys_suggest_the_recover_command`.
- [ ] **Step 2: Run** `cargo test -p aravan-words -p aravan-cli` — Expected: ошибка компиляции.
- [ ] **Step 3: Перенести.** Проверки терминала из `apps/cli/tests` проходят без изменений.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `refactor(cli): share the explanations of errors`

---

### Task 3: Вид «Свет»

**Files:**
- Create: `crates/ui/Cargo.toml`, `crates/ui/src/{lib,words}.rs`, `crates/ui/src/look/{mod,light,face}.rs`, `crates/ui/assets/{light.json,Onest-*.ttf,OFL.txt,lake.png,dusk.png,…}`, `docs/design/README.md`
- Modify: корневой `Cargo.toml`, `deny.toml` (лицензии), `.github/workflows/ci.yml` (пакеты Linux для GPUI), `docs/architecture/README.md`

**Interfaces:**
- Produces:
  - `fn init(cx: &mut App)` — GPUI Kit, шрифт, тема.
  - `struct Light { picture: Arc<RenderImage>, accent: Hsla }`, `Light::of(channel: &ChannelId) -> &'static Light`, `Light::home()` для первого экрана; элемент `backdrop(&Light)` на всё окно.
  - `trait Look { fn panel(&self) -> Hsla; fn faint(&self) -> Hsla; … }` для `Theme`: недостающие роли.
  - `struct Face`: `Face::new(user: UserId, name: &str).size(…)` — круг с градиентом, который зависит от человека, и первой буквой имени. Своя картинка появится вместе с файлами.
- Картинки света хранятся размером 64×40 и уже размыты.

- [ ] **Step 1: Падающие тесты:** `everyone_sees_the_same_light` (`Light::of` для известного номера канала даёт известную картинку), `text_is_readable_on_every_light` (контраст текста и приглушённого текста на панели поверх самого светлого места каждой картинки не ниже 4,5 и 3), `face_shows_the_first_letter` («ёжик» → «Ё», «👑Боря» → «👑», пустое имя не паникует), `theme_file_is_valid`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Токены — в `docs/design/README.md`, туда же картинки макета.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): the look of the window`

---

### Task 4: `Engine` между ядром и окном

**Files:**
- Create: `crates/ui/src/link.rs`, `apps/desktop/Cargo.toml`, `apps/desktop/src/{main,engine,args}.rs`
- Modify: `apps/cli/src/local.rs` → общий помощник для тестов без интернета

**Interfaces:**
- Produces в `aravan_ui::link`:
  - `enum Command { Create { group, name }, Join { link, name }, Recover { phrase, link }, Look(Option<ChannelId>), Older(ChannelId), Send { channel, text, reply_to, draft: u64 }, Edit { id, text }, Delete(EventId), AddChannel(String), Invite, DeviceLink, Phrase }`. `Look` — какой канал сейчас перед глазами: `None`, если окно не активно.
  - `enum Update { NoGroup, Busy, Group(Group), Page { channel, messages: Vec<Message>, whole: bool }, Message { channel, message: Message }, Sent { draft: u64 }, Failed { draft: Option<u64>, text: String }, Secret(Secret), Warning(String) }`; `enum Secret { Invite(String), Device(String), Phrase(String) }` с `Debug` без содержимого.
  - `struct Group { name, me: UserId, channels: Vec<Channel>, people: Vec<Person> }`, `Channel { id, name, unread }`, `Person { id, name, admin, suspended, online }`, `Message { id, author, at_ms, text: Option<String>, edited, reply_to }`.
  - `struct Link { pub commands: UnboundedSender<Command>, pub updates: UnboundedReceiver<Update> }`.
- Produces в `apps/desktop`: `Engine::start(Config, notices: UnboundedSender<Notice>) -> Engine` на своей нити tokio; `Engine::attach(&self) -> Link` (новое окно сразу получает состояние, старое отключается); `Engine::stop(self)`.
- `enum Notice { Messages { channel: String, author: String, text: String, count: usize } }`.

- [ ] **Step 1: Падающие тесты** (настоящий `Core`, `Network::Local`): `new_window_is_told_there_is_no_group`, `creating_a_group_opens_it`, `message_of_a_friend_reaches_the_window`, `closing_the_window_does_not_lose_a_message`, `second_window_gets_the_whole_state`, `wrong_link_is_explained`, `read_messages_stop_being_unread`, `older_messages_come_by_page` (120 сообщений, страницы по 50), `secrets_are_not_printed`.
- [ ] **Step 2: Run** `cargo test -p aravan-desktop` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Один цикл `select!` по командам, событиям ядра и новым окнам. Долгие команды (`Join`, `Recover`) не держат цикл.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(desktop): engine between the core and the window`

---

### Task 5: Первый экран

**Files:**
- Create: `crates/ui/src/{window,welcome}.rs`, `crates/ui/tests/welcome.rs`

**Interfaces:**
- Produces: `struct AppWindow`, `AppWindow::new(link: Link, window: &mut Window, cx: &mut Context<Self>)`, `fn window_options(cx: &App) -> WindowOptions` (1180×760, не меньше 720×480, свой заголовок).
- Три пути: «Создать группу», «У меня есть ссылка», «Вернуться по 24 словам». Пока идёт вход, кнопка занята, а введённое остаётся. После создания показываем 24 слова и просим записать.
- Галочка «Запускать вместе с компьютером» включена заранее; выбор уходит в `Update`/`Command` вместе с созданием (`Command::Autostart(bool)`).

- [ ] **Step 1: Падающие тесты:** `group_is_created_with_the_entered_names`, `empty_name_cannot_be_sent`, `error_is_shown_and_the_text_stays`, `enter_key_sends_the_form`, `phrase_is_shown_after_creating`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS. Открыть окно и сравнить с макетом.
- [ ] **Step 5: Commit** `feat(ui): create a group, join and come back`

---

### Task 6: Переписка

**Files:**
- Create: `crates/ui/src/group/{mod,sidebar,feed,text,composer,dialogs}.rs`, `crates/ui/tests/chat.rs`

**Interfaces:**
- Consumes: `Command`, `Update` из задачи 4, `Light`, `Face` из задачи 3.
- Лента — `MessageScroller`: сообщения одного человека, написанные за пять минут, стоят под одним именем; между днями строка с датой; старое подгружается у верхнего края.
- Поле растёт до восьми строк. Enter отправляет, Shift+Enter переносит строку, стрелка вверх в пустом поле правит последнее своё сообщение, Esc отменяет правку или ответ.
- Меню сообщения: «Ответить», «Скопировать», «Исправить» (своё), «Удалить» (своё или любое, если админ, с вопросом).
- Приглашение: диалог со ссылкой, кнопкой «Скопировать» и предупреждением, что она на одного.
- `fn pieces(text: &str) -> Vec<Piece>`, `enum Piece { Text(Range<usize>), Link(Range<usize>) }` — ссылки `http` и `https` в тексте.

- [ ] **Step 1: Падающие тесты:** `messages_are_shown_in_order`, `neighbours_share_one_name`, `enter_sends_and_clears_the_field`, `failed_message_stays_in_the_field`, `shift_enter_makes_a_new_line`, `up_arrow_edits_the_last_own_message`, `reading_old_messages_is_not_interrupted`, `long_words_do_not_widen_the_window`, `other_people_cannot_be_edited`, `deleting_asks_first`, `only_web_links_are_links` (`file:`, `javascript:` и `http:` без адреса — просто текст, точка в конце не входит в ссылку), `switching_the_channel_keeps_the_draft`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS. Два окна с двумя профилями переписываются на одном компьютере, снимки экрана рядом с макетом.
- [ ] **Step 5: Commit** `feat(ui): the chat`

---

### Task 7: Жизнь в фоне

**Files:**
- Create: `apps/desktop/src/{tray,autostart,single,notices}.rs`, `apps/desktop/icon/`
- Modify: `apps/desktop/src/main.rs`, `docs/measurements.md`

**Interfaces:**
- Produces:
  - `single::claim(folder: &Path) -> Claim`, `enum Claim { First(Calls), Second }`; `Calls::next(&mut self).await` — кто-то запустил программу ещё раз.
  - `tray::Tray::new() -> Result<Tray, tray::Error>`; события `TrayEvent { Open, Quit }`. Если трея нет (бывает на Linux), закрытие окна выходит из программы, чтобы она не осталась невидимой.
  - `autostart::set(on: bool) -> Result<(), String>`, `autostart::is_on() -> bool`; запуск из автозапуска идёт с `--background` и окна не открывает.
  - `notices::Gather`: копит новости канала секунду и отдаёт одну.
- Крестик уничтожает окно, трей «Выйти» останавливает ядро и программу.

- [ ] **Step 1: Падающие тесты:** `second_start_calls_the_first`, `stale_socket_does_not_block_the_start` (Unix), `a_flood_becomes_one_notice`, `no_notice_for_what_is_on_the_screen`, `no_notice_for_own_messages`.
- [ ] **Step 2: Run** `cargo test -p aravan-desktop --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS. Замерить: память и процессор с окном, после закрытия и до первого открытия, время открытия. Записать в `docs/measurements.md`.
- [ ] **Step 5: Commit** `feat(desktop): tray, autostart, notifications`

---

### Task 8: Описание и проверка целиком

**Files:**
- Create: `docs/architecture/window.md`, `docs/guides/window.md`
- Modify: `README.md`, `docs/README.md`, `docs/architecture/{README,apps}.md`, `AGENTS.md` (Layout), `justfile` (`just run`)

- [ ] **Step 1:** Описать устройство окна и первый запуск словами, как другу.
- [ ] **Step 2: Run** `just check` — Expected: всё проходит.
- [ ] **Step 3: Commit** `docs: how the window works`
