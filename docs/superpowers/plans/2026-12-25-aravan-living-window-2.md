# ARAvan: живое окно, этап 2 — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** В окне работает вся переписка: файлы, которые везёт верблюд, картинки, реакции, упоминания, поиск, «печатает» и каналы, которые можно заглушить.

**Architecture:** Ядро всё это уже умеет, не хватает только страницы сообщений после данного. Программа (`engine.rs`) переводит события ядра в `Update`, а долгую работу (копировать файл, считать его SHA-256) делает в стороне, чтобы окно не ждало. Окно хранит состояние файлов отдельно от сообщений, по хешу: проценты меняются по три раза в секунду, а сообщение при этом то же самое.

**Tech Stack:** GPUI 0.3 через `gpui-kit` 1.1.0, `image` 0.25 (уже есть). Новых библиотек нет.

**Spec:** [2026-12-25-aravan-living-window-design.md](../specs/2026-12-25-aravan-living-window-design.md), этап 2, и [2026-12-08-aravan-design.md](../specs/2026-12-08-aravan-design.md), 7.5 и 7.15. Макет: `docs/design/mockup/window/{app.js,window.css,scene.js}`.

## Решения этого плана, которых нет в дизайне

- **Полоска с верблюдом движется в часах пейзажа.** Своего таймера у неё нет: пока на экране есть что-то живое, переписка перерисовывается вместе с пейзажем, тридцать раз в секунду. Пейзаж отдыхает, значит, отдыхает и она. Без живого переписка стоит.
- **Картинка в переписке — это превью.** Его делает отправитель, оно до 100 КБ и приходит само. По нажатию картинка открывается во всё окно уже из самого файла, если он скачан.
- **GIF в переписке стоит, а во всё окно играет**, если движение не выключено. Кадров берём столько, сколько влезает в 128 МБ.
- **Смайлик у поля ставит реакцию на последнее сообщение**, как в макете, только сначала спрашивает какую. Такой же стоит у каждого сообщения под мышкой.
- **Реакции взлетают без вращения.** GPUI не умеет поворачивать текст. Всё остальное, скорость, тяжесть и размер, из макета.
- **«Открыть» сначала кладёт копию в «Загрузки».** Внутри ARAvan файлы лежат под номерами, без имён. Копия получает пометку «скачан из интернета», и её проверит система. Второй раз та же копия не создаётся.
- **Картинка из буфера уходит файлом `Снимок ДАТА ВРЕМЯ.png`.** Временный файл лежит в папке программы и стирается, как только сообщение ушло или не получилось.
- **Папку отправить нельзя**, ядро об этом скажет словами. Больше десяти файлов окно не прикрепляет.
- **Найденное открывается с соседями.** Страница вокруг сообщения заменяет ту, что была, и дальше листается в обе стороны. Кнопка «К новым сообщениям» возвращает в конец. Так же работает нажатие на цитату.
- **Упомянутым считается и тот, кому ответили**: так решает ядро. Такое сообщение подсвечено.
- **Заглушённый канал молчит, но число непрочитанных показывает**, только бледное. Упоминание в нём остаётся ярким и приходит уведомлением.
- **Верблюд того, кто печатает, жуёт.** Подпрыгивает он, когда сообщение пришло. От реакций и правок не прыгает.

## Global Constraints

- Всё, что пришло из сети, непроверенное: размер проверяем до разбора, паники нет ни на каком входе, само ничего не открывается.
- Картинками бывают только PNG, JPEG, WebP и GIF. SVG никогда. По ссылкам из сообщений ничего не загружается.
- Сами скачиваются превью и файлы до 25 МБ, кроме опасных. У опасного файла значок и слова «Это программа или архив. Открывай, только если точно знаешь, от кого и зачем». Главная кнопка у него «Показать в папке», а «Открыть» спрашивает ещё раз. Имя с двойным расширением видно целиком.
- «Проверить на VirusTotal» открывает страницу по SHA-256, сам файл никуда не уходит.
- Уведомления решаются только по событиям (`spread`), число непрочитанных не сравниваем.
- В экранах нет `rgb`, `rgba` и `hsla`. Контраст текста: 7, 4,5 и 3, на любом пейзаже.
- Строки на русском, в `crates/ui/src/words.rs`. У типов из `link.rs` нет `Debug`.
- Когда ничего не движется, окно не просит кадров; в режиме «Без него» не просит никогда.
- Без `unsafe`. Ветка `feat/window-chat`, каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. **Канал заглушён, а сообщения идут.** Уведомления нет, пока человека не позвали. Тест: `muted_channel_is_silent_unless_called` (задача 2).
2. **`фото.jpg` оказался программой, и узнали это, только когда он скачался.** Карточка меняется до того, как появится кнопка «Открыть». Тест: `disguised_program_is_named_when_it_comes` (задача 1).
3. **Картинка врёт о своём размере, пустая или в миллион точек шириной.** Окно не падает и показывает обычную карточку файла. Тесты: `picture_that_lies_becomes_a_file` и `strange_sizes_keep_the_shape` (задача 5).
4. **Большой файл отправляется минуту, а человек в это время пишет, меняет канал и закрывает окно.** Остальное не ждёт, файл уходит. Тест: `large_file_does_not_hold_up_the_talk` (задача 3).
5. **Человек читает найденное сообщение трёхлетней давности, а друзья пишут.** Место не прыгает, новое не считается прочитанным и не приклеивается к старому. Тесты: `news_do_not_stick_to_the_old_page` и `looking_at_the_past_is_not_reading` (задача 10).

---

## Файлы

```
crates/core/src/{view,api/mod,unread}.rs   # messages_after, где в тексте имена
crates/ui/src/link.rs                      # новые Command и Update
crates/ui/src/group/cargo.rs               # карточка файла и что с ним можно сделать
crates/ui/src/group/gallery.rs             # картинки: спросить, разобрать, показать, забыть
crates/ui/src/group/viewer.rs              # картинка во всё окно
crates/ui/src/group/enclose.rs             # что прикреплено к сообщению
crates/ui/src/group/reactions.rs           # реакции, выбор смайлика, взлёт
crates/ui/src/group/calling.rs             # @имя: подсказка
crates/ui/src/group/search.rs              # поиск и переход к сообщению
crates/ui/src/group/typing.rs              # кто печатает
crates/ui/src/scene/trail.rs               # полоска земли, по которой везут файл
apps/desktop/src/engine/{mod,files}.rs     # engine.rs, а рядом всё о файлах
```

---

### Task 1: Программа рассказывает о файлах, картинках и реакциях

**Files:** Modify: `crates/ui/src/link.rs`, `crates/core/src/{unread,api/mod}.rs`; Create: `apps/desktop/src/engine/{mod,files}.rs` из `engine.rs`

**Interfaces:**
- `Message` получает `files: Vec<File>`, `reactions: Vec<Reaction>`, `names: Vec<Range<usize>>` (где в тексте имена с `@`), `to_me: bool`.
- `File { hash: BlobHash, name: String, size: u64, picture: Option<Shape>, danger: Option<&'static str>, blocked: bool }`, `Shape { preview: BlobHash, pixels: (u32, u32) }`, `Reaction { emoji: String, by: Vec<UserId> }`.
- `Shape` есть, только если файл назван картинкой одного из четырёх видов, не опасный, не заблокирован и придёт сам: есть превью или сам он до 25 МБ.
- `enum Delivery { Absent, Waiting, Coming(u64), Here }`, `Update::Files(Vec<(BlobHash, Delivery)>)`. Приходит раньше страницы, в которой эти файлы.
- `Command::Fetch(BlobHash)`, `Command::See(BlobHash)` → `Update::Seen { picture: BlobHash, bytes: Option<Arc<[u8]>> }`, как только файл здесь; `None`, если это не картинка.
- `Command::React { message: EventId, emoji: String, put: bool }`; `Update::Message` получает `new: bool`.
- `aravan_core::unread::names(text: &str, people: &[Person]) -> Vec<(Range<usize>, UserId)>`, а `mentioned` пользуется ей.

- [ ] **Step 1: Падающие тесты** в движке, на двух настоящих ядрах: `file_travels_with_its_progress` (друг присылает 3 МБ: сначала `Files` с состоянием, потом сообщение, в конце `Here`); `disguised_program_is_named_when_it_comes` (`фото.jpg` с началом `MZ`: к моменту `Here` у сообщения есть `danger` и нет `picture`); `picture_is_told_when_it_is_here` (`See` раньше, чем файл пришёл); `reaction_changes_the_message_and_is_no_news` (`new: false`, уведомления нет). В ядре `names_are_found_where_they_stand`: `"@Аня Б, привет"` → `0..10` и длинное имя, `"почта@Аня"` → пусто.
- [ ] **Step 2: Run** `cargo test -p aravan-core -p aravan-desktop --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Движок помнит, в каких сообщениях какие файлы (`carried: HashMap<BlobHash, Vec<EventId>>`), и, когда файл пришёл или заблокирован, сначала рассказывает сообщение заново.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(desktop): tell the window about files and reactions`

---

### Task 2: Тихие каналы, упоминания, «печатает», поиск

**Files:** Modify: `crates/ui/src/link.rs`, `crates/core/src/{view,api/mod}.rs`, `apps/desktop/src/{engine/mod,notices}.rs`, `words.rs`

**Interfaces:**
- `Channel` получает `muted: bool`; `Update::Unread(HashMap<ChannelId, Unread>)`, `Unread { messages: usize, mentions: usize }`.
- `Command::Mute { channel, muted: bool }`, после неё приходит `Update::Group`. `Command::Typing(ChannelId)`, `Update::Typing(Vec<(ChannelId, UserId)>)`.
- `Command::Search { words: String, channel: Option<ChannelId>, before: Option<OrderKey> }` → `Update::Found { words, channel, messages: Vec<(ChannelId, Message)>, more: bool, first: bool }`, по 40.
- `Update::Page` вместо `older` получает `part: Part`; `enum Part { Last, Older, Newer { last: bool }, Around { message: EventId, last: bool } }`. `Command::Newer { channel, after: OrderKey }`, `Command::Around { channel, message: EventId }`.
- `Core::messages_after(channel, after: OrderKey, limit) -> Result<Vec<Message>, CoreError>`, от старых к новым.
- `Notice` получает `called: bool`; заголовок такого уведомления «Боря зовёт тебя в «общий»». Если текста нет, говорим о файлах: «Картинка», «Файл отпуск.zip», «Файлы: 3».

- [ ] **Step 1: Падающие тесты:** `muted_channel_is_silent_unless_called` (в заглушённом канале обычное сообщение, потом `@Аня`: первое уведомление о втором, и в нём одно сообщение); `call_is_not_lost_in_a_flood` (упоминание, за ним девять обычных: `called` остаётся); `typing_friend_is_told_and_forgotten`; `search_goes_page_by_page` (сто совпадений: 40, 40, 20, без повторов); `page_around_an_old_message` (из 500 сообщений посередине, с обеих сторон есть ещё; у последнего `last: true`); `file_without_words_has_a_notice`. В ядре `messages_after_a_message`.
- [ ] **Step 2: Run** `cargo test -p aravan-core -p aravan-desktop --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Решение о тишине принимается по каждому сообщению в `spread`, правило то же, что в `Journal::notice`.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(desktop): quiet channels, calls, typing and search`

---

### Task 3: Программа отправляет, сохраняет и открывает файлы

**Files:** Modify: `link.rs`, `apps/desktop/src/{engine/files,engine/mod,program,main}.rs`

**Interfaces:**
- `Command::Send` получает `files: Vec<Enclosure>`; `enum Enclosure { File(PathBuf), Snapshot(Arc<[u8]>) }`, во втором PNG.
- `Command::Save { file: BlobHash, name: String, folder: Option<PathBuf>, then: Then }`; `enum Then { Stay, Show, Open }`; `Update::Saved { folder: String }` только для `Stay`. `Command::Check(BlobHash)`, `Command::Block(BlobHash)`.
- `enum Errand { Show(PathBuf), Open(PathBuf), Browse(String) }` уходит из движка в `program.rs`, где есть GPUI: `reveal_path`, `open_with_system`, `open_url`.
- `Engine::start(config, autostart, downloads: PathBuf, reports: Reports)`; `Reports { notices, errands }`.

- [ ] **Step 1: Падающие тесты:** `large_file_does_not_hold_up_the_talk` (60 МБ и сразу текст: `Sent` текста приходит раньше; окно закрыто до конца копирования, а сообщение с файлом в истории есть); `snapshot_leaves_nothing_behind` (файл называется `Снимок ….png`, временная папка пуста и после удачи, и после отказа); `file_is_saved_once` (дважды `Then::Show`: один и тот же путь, а если копию стёрли, появляется новая); `check_opens_the_page_by_sha256` (известная сумма для `abc`); `folder_is_not_sent` (`Failed` с тем же `draft`).
- [ ] **Step 2: Run** `cargo test -p aravan-desktop --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Долгое живёт в `JoinSet`, перед закрытием истории программа дожидается его.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(desktop): send, save and open files`

---

### Task 4: Карточка файла и верблюд с грузом

**Files:** Create: `crates/ui/src/group/cargo.rs`, `crates/ui/src/scene/trail.rs`; Modify: `scene/camel.rs`, `group/{mod,messages,moments}.rs`, `look/icons.rs`, `words.rs`

**Interfaces:**
- `Pose` получает `load: bool`: ящик 128×118 со скруглением 16 в точке (150, 64) и лента 20×118 в точке (204, 64), после попоны и до глаза. Краски `#e9a24b` и `#fff4df` лежат в `scene`.
- `Trail { place: Place, hour: Hour, done: f32, step: f32, hop: f32, rug: Hsla }` рисует полоску высотой 64: небо, холм `H − 13 − 7·noise(q/70 + 3)`, пройденная часть светлее, верблюд шириной 38 в точке `28 + (W − 56)·done`.
- Карточка: ширина до 380, под полоской строка с именем и размером. Пока едет, «216 из 412 МБ». Ждёт друга: «ждёт, когда друг будет в сети». Не скачан: кнопка «Скачать».
- `words::size(u64)`, `words::come(come: u64, size: u64)`.

- [ ] **Step 1: Падающие тесты:** `file_is_carried_and_comes_to_rest` (пока `Coming`, кадры идут и доля растёт плавно; после `Here` прыжок и ноль кадров); `file_out_of_sight_costs_nothing` (загрузка в прокрученной вверх части не просит кадров); `nothing_is_carried_when_asked_not_to` (`Still`: доля меняется, кадров нет); `dangerous_file_is_called_so` (слова предупреждения, главная кнопка «Показать в папке», «Открыть» спрашивает и без согласия ничего не шлёт); `double_extension_is_seen_whole` (`отпуск.jpg.exe` видно до конца в самом узком окне); `large_file_waits_for_a_click`; `blocked_file_offers_nothing`; `every_trail_can_be_painted` (все места и часы, доля −1, 0, 1, 2 и не число). В `text_is_readable_everywhere` добавляется карточка.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Строка, которая рисует живое, ставит `self.lively`; подписка на пейзаж перерисовывает переписку, только если он стоит.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): a camel carries files across their cards`

---

### Task 5: Картинки

**Files:** Create: `crates/ui/src/group/{gallery,viewer}.rs`; Modify: `look/face.rs`, `group/messages.rs`

**Interfaces:**
- `Gallery::show(&mut self, picture: BlobHash) -> Shown`, `enum Shown { Wait, Ready(Arc<RenderImage>), Unfit }`; спрашивает `Command::See` один раз, разбирает в стороне, держит до 48 МБ разобранного и забывает те, которых давно не было на экране.
- `fn fit(pixels: (u32, u32), most: (f32, f32)) -> (f32, f32)`: место под картинку до того, как она пришла; отношение сторон от 1:3 до 4:1, ширина до 400 (в «Плотно» 240), высота до 320.
- `Viewer` во всё окно: картинка целиком, имя, «Сохранить», «Показать в папке», закрывается нажатием мимо и Esc.
- `face::film(bytes: &[u8]) -> Option<Arc<RenderImage>>`: все кадры GIF, пока их сумма до 128 МБ, иначе только первый.

- [ ] **Step 1: Падающие тесты:** `picture_is_asked_for_once_and_shown`; `picture_that_lies_becomes_a_file` (бомба, мусор, SVG, пустые байты); `strange_sizes_keep_the_shape` (`(0, 0)`, `(1, u32::MAX)`, `(u32::MAX, 1)`); `far_pictures_are_forgotten`; `viewer_opens_and_closes`; `feed_does_not_jump_when_a_picture_comes` (высота строки та же до и после); `endless_gif_is_cut`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features picture` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** `cargo test -p aravan-ui --all-features` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): pictures in the chat`

---

### Task 6: Прикрепить файл

**Files:** Create: `crates/ui/src/group/enclose.rs`; Modify: `group/composer.rs`, `files.rs`

**Interfaces:**
- `Draft` получает `files: Vec<Attachment>`; `Attachment { what: Enclosure, name: SharedString, picture: Option<Arc<RenderImage>> }`. Черновики каналов хранят и файлы.
- Скрепка рядом с кнопкой отправки (`id "attach"`, «Файл»), перетаскивание на переписку, вставка из буфера: файлы и картинка.
- `files::choose_many(window, cx, then)`.

- [ ] **Step 1: Падающие тесты:** `files_are_attached_and_sent` (скрепка, перетаскивание, вставка; пустой текст с файлом уходит); `attached_file_can_be_taken_back`; `files_wait_with_their_channel`; `refused_files_come_back` (`Failed`: и текст, и файлы на месте, вместе с новыми); `eleventh_file_is_refused`; `pasted_text_is_still_text`; `pasted_picture_becomes_a_snapshot` (BMP из буфера уходит как PNG).
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Пока программа копирует файл, над полем написано «Готовлю файлы».
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): attach files and pictures`

---

### Task 7: Реакции

**Files:** Create: `crates/ui/src/group/reactions.rs`; Modify: `group/{messages,moments,composer}.rs`, `motion.rs`

**Interfaces:**
- Ряд кнопок под сообщением: высота 28, скругление 14, своя с фоном главного цвета 22% и рамкой 60%. Подсказка с именами.
- `Moment::Reacted(EventId, u64)`: число подпрыгивает (420/13), и при «Всё» взлетают 13 смайликов: угол вверх ±1,05, скорость 120–310, тяжесть 420, размер 9–18.
- Выбор: 24 смайлика, у сообщения и у поля.

- [ ] **Step 1: Падающие тесты:** `reaction_is_put_and_taken_back`; `reactions_say_who`; `smile_at_the_field_goes_to_the_last_message`; `only_our_own_reaction_bursts` (чужая подпрыгивает, загруженная страница стоит, «Спокойно» без взлёта); `reaction_makes_no_camel_hop`; `long_word_instead_of_an_emoji_does_no_harm` (32 байта букв, перевод строки и знаки справа налево: одна строка, ряд не шире листа).
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): reactions`

---

### Task 8: Упоминания и тихие каналы

**Files:** Create: `crates/ui/src/group/calling.rs`; Modify: `group/{composer,messages,sidebar}.rs`

**Interfaces:**
- `fn called(text: &str, cursor: usize) -> Option<Range<usize>>`: начало имени после `@`, если перед ним нет буквы.
- Подсказка над полем: до 6 друзей, стрелки, Enter и Tab вставляют `@Имя `, Esc закрывает.
- Имена в тексте главным цветом. Сообщение для тебя на фоне главного цвета 9% с полоской слева. В списке каналов `@` рядом с числом.
- Меню канала (правая кнопка и колокольчик в заголовке): «Заглушить канал» и «Включить уведомления»; у тихого канала значок и бледное число.

- [ ] **Step 1: Падающие тесты:** `friend_is_called_from_the_keyboard`; `enter_sends_when_nobody_is_offered`; `mail_address_calls_nobody`; `message_to_me_stands_out`; `channel_is_muted_and_unmuted`; `muted_channel_counts_quietly_but_calls_loudly`. В проверку контраста добавляется фон сообщения для тебя.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): call a friend, quiet a channel`

---

### Task 9: Кто печатает

**Files:** Create: `crates/ui/src/group/typing.rs`; Modify: `group/composer.rs`, `scene/{caravan,view}.rs`, `words.rs`

**Interfaces:**
- Строка 26 точек между перепиской и полем, место под неё есть всегда. Три точки по 6, круг 1,1 с, сдвиг 0,14 с.
- `words::typing(names: &[&str]) -> String`: «Аня печатает», «Аня и Боря печатают», «Аня, Боря и ещё 2 печатают».
- `Command::Typing` не чаще раза в 3 секунды и только когда поле непустое и это не правка.
- `Landscape::chew(friends: Vec<UserId>, cx)`.

- [ ] **Step 1: Падающие тесты:** `typing_friends_are_named` (только этого канала); `dots_rest_when_nobody_types`; `we_say_that_we_type_but_not_too_often`; `line_of_typing_moves_nothing` (переписка и поле на том же месте); `camel_of_a_typing_friend_chews`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features typ` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** `cargo test -p aravan-ui --all-features` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): see who is typing`

---

### Task 10: Поиск и дорога к старому сообщению

**Files:** Create: `crates/ui/src/group/search.rs`; Modify: `group/{mod,feed,messages}.rs`

**Interfaces:**
- Лупа в заголовке и Ctrl+F открывают панель справа, на месте панели «Вид». Поле, переключатель «Здесь» и «Везде», найденное с подсвеченными словами, «Показать ещё».
- `fn matches(text: &str, words: &str) -> Vec<Range<usize>>`: начала слов, без разницы между «е» и «ё» и между большими и маленькими буквами. `fn excerpt(text: &str, first: Option<Range<usize>>) -> Range<usize>`: кусок до 160 букв вокруг первого.
- `Feed` знает, есть ли что-то после: `end: bool`, `load_around`, `load_newer`.
- `GroupScreen::go_to(channel, message, cx)`: из поиска и по цитате. Сообщение подсвечено четыре секунды.

- [ ] **Step 1: Падающие тесты:** `words_are_found_and_marked`; `answers_to_older_questions_are_ignored`; `found_message_opens_in_its_channel`; `quote_leads_to_the_message`; `news_do_not_stick_to_the_old_page`; `looking_at_the_past_is_not_reading` (`Look(None)`, пока конец не загружен); `way_back_to_the_new_ones`; `scrolling_down_from_the_past_loads_more` (и не убегает до самого конца сама); `search_works_from_the_keyboard`; `panels_take_turns`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): find a message and go to it`

---

### Task 11: Посмотреть, измерить, описать

**Files:** Modify: `crates/ui/examples/look.rs`, `docs/architecture/window.md`, `docs/guides/window.md`, `docs/design/README.md`, `docs/measurements.md`, `README.md`, если там сказано, чего окно не умеет

- [ ] **Step 1:** Научить `just look` всему новому: файл в 412 МБ, который едет, архив, картинки, реакции, печатающий друг, поиск, тихий канал.
- [ ] **Step 2:** Снять картинки через `driver` и положить рядом с макетом: переписка, пузыри, плотно, светлый лист, узкое окно, поиск, картинка во всё окно. Исправить, что некрасиво.
- [ ] **Step 3:** Измерить такты с печатающим другом, с едущим файлом и без них. Expected: без них как в этапе 1; с ними до 10% одного ядра. Если больше, вынести живое в отдельный вид.
- [ ] **Step 4:** Описать новое в документах.
- [ ] **Step 5: Run** `just check` — Expected: всё проходит.
- [ ] **Step 6: Commit** `docs: the whole chat in the window`

Дальше общий обзор всей ветки свежим взглядом и один проход исправлений.
