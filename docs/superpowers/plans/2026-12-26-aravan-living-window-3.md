# ARAvan: живое окно, этап 3 — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** В окне можно зайти в голосовую комнату, видеть, кто говорит, показать свой экран и посмотреть чужой, настроить звук и говорить по кнопке, даже когда на экране игра.

**Architecture:** Голос и показ ядро уже умеет, протокол не меняется. Программа (`apps/desktop`) рассказывает окну о местах в комнатах, громкости и зрителях, а картинки чужого экрана отдаёт не общей очередью, а отдельной дорожкой, где лежит только самая свежая. В окне комната и чужой экран — отдельные виды рядом с перепиской, а не внутри неё: громкость меняется двадцать раз в секунду, картинка шестьдесят, и переписка из-за них перерисовываться не должна.

**Tech Stack:** GPUI 0.3 через `gpui-kit` 1.1.0. Новая библиотека одна: `winsafe` 0.0.29 с набором `user`, только на Windows, чтобы узнать, нажата ли кнопка разговора, когда впереди чужое окно. Без неё понадобился бы `unsafe`.

**Spec:** [2026-12-25-aravan-living-window-design.md](../specs/2026-12-25-aravan-living-window-design.md), этап 3, и [2026-12-08-aravan-design.md](../specs/2026-12-08-aravan-design.md), 7.6 и 7.10. Макет: `docs/design/mockup/window/{app.js,window.css,scene.js}`.

## Решения этого плана, которых нет в дизайне

- **Комнаты стоят в списке слева отдельно от каналов**, под словом «Комнаты», и под названием видны лица тех, кто внутри. Нажатие открывает комнату справа, а входит человек кнопкой «Зайти» или двойным нажатием. Так микрофон не включится случайно.
- **Справа видна одна комната.** Своя, если человек в ней сидит, иначе та, которую он открыл. При открытии окна сама открывается комната, где уже кто-то есть. Комнату, в которой человек не сидит, можно закрыть крестиком.
- **Панели «Вид», «Поиск» и «Звук» открываются между перепиской и комнатой.** Комната при этом стоит на месте. Если вместе не помещаются, панель ложится поверх переписки, как раньше.
- **В узком окне комната становится полосой над перепиской**, как в макете.
- **Кнопка разговора не отнимает клавишу у игры.** Мы не занимаем её, а пятьдесят с лишним раз в секунду спрашиваем у Windows, нажата ли она. Спрашиваем только про неё одну и только в комнате. Все клавиши подряд программа слушает лишь те секунды, пока человек её выбирает.
- **На macOS и Linux** общей кнопки пока нет: там система требует отдельного разрешения или не даёт этого вовсе. В комнате есть экранная кнопка «Держи и говори», она работает везде.
- **Смотрят один экран за раз**, хотя показывать могут несколько друзей. Он встаёт на место переписки. Если открыть канал, экран уменьшается и остаётся под плитками комнаты. Во весь монитор он раскрывается двойным нажатием.
- **Пока экран закрывает переписку, она не считается прочитанной.**
- **Снимков окон в списке «что показать» нет**, только названия и размеры: библиотека захвата их на Windows не делает.
- **Закрытое окно не прерывает разговор**, но смотреть чужой экран прекращает: показывать его негде.
- **Звук выключается у себя сразу весь.** Наушники выключают и микрофон, так решает ядро. Кнопки микрофона и наушников работают и вне комнаты, для следующего захода.

## Global Constraints

- Микрофон и колонки открыты только в комнате. Картинки идут только тем, кто нажал «Смотреть».
- По умолчанию показываем до 1440p, «Плавно» (`Look::Smooth`). На выбор 720, 1080, 1440 и 4K (2160) и «Чётко» (`Look::Sharp`).
- Размеры из макета: колонка 250, лицо 64, кольцо 3, кнопка 48, полоса 96, ход верблюда вверх 7. Громкость догоняет за `1 - exp(-22·t)`, а стихает за `1 - exp(-7·t)`.
- Кольца и плитки двигаются по таймеру не чаще 30 раз в секунду и только пока кто-то говорит. В режиме «Без него» кольцо просто есть или нет.
- Когда ничего не движется, окно не просит кадров.
- Старые картинки экрана уходят из видеопамяти сразу (`drop_image`).
- В экранах нет `rgb`, `rgba` и `hsla`. Контраст текста: 7, 4,5 и 3, на любом пейзаже.
- Строки на русском, в `crates/ui/src/words.rs`. У типов из `link.rs` нет `Debug`: названия чужих окон тоже личное.
- `crates/ui` не знает ни ядра, ни медиа.
- Номера клавиш, названия окон и устройств в лог не пишутся.
- Без `unsafe`. Ветка `feat/window-rooms`, каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. **Человек держит экранную кнопку «Держи и говори» и уводит мышь или переключается в игру.** Микрофон не остаётся включённым. Тест: `let_go_outside_of_the_button` (задача 8) и `closed_window_lets_the_key_go` (задача 2).
2. **Окно закрыли посреди разговора и открыли снова.** Разговор идёт, новое окно знает, что человек в комнате и что у него выключено. Тест: `new_window_knows_that_we_are_in_a_room` (задача 1).
3. **Друг перестал показывать, пропал из сети или сменил показ, пока его экран смотрят.** Переписка возвращается сама, без пустого чёрного места. Тест: `screen_that_is_over_gives_the_talk_back` (задача 10).
4. **Картинки идут быстрее, чем окно их рисует, или окно свёрнуто.** Память не растёт: лежит одна последняя. Тест: `only_the_last_picture_waits` (задача 4).
5. **В комнате десять человек или совсем низкое окно.** Плитки помещаются, кнопка «Выйти» видна всегда. Тест: `way_out_is_always_in_sight` (задача 6).

---

## Файлы

```
crates/ui/src/link.rs                      # комнаты, места, громкость, экраны
crates/ui/src/faces.rs                     # лица, общие для переписки и комнаты
crates/ui/src/group/{mod,sidebar}.rs       # комнаты в списке, свои кнопки, место для комнаты
crates/ui/src/room/mod.rs                  # комната: что в ней и какая открыта
crates/ui/src/room/tiles.rs                # плитки, кольца, кнопки под ними
crates/ui/src/room/meter.rs                # громкость, которая не дёргается
crates/ui/src/room/picker.rs               # что показать
crates/ui/src/room/stage.rs                # чужой экран
crates/ui/src/room/sound.rs                # панель «Звук»
crates/ui/src/scene/{caravan,view}.rs      # кто говорит, у того верблюд прыгает
crates/ui/src/window.rs                    # кто где стоит
apps/desktop/src/engine/booth.rs           # комната со стороны программы
apps/desktop/src/engine/cinema.rs          # показ и просмотр
apps/desktop/src/fingers.rs                # кнопка разговора
```

---

### Task 1: Программа рассказывает о комнатах

**Files:** Create: `apps/desktop/src/engine/booth.rs`; Modify: `crates/ui/src/link.rs`, `apps/desktop/src/engine/mod.rs`, `crates/ui/examples/look.rs`, тесты, где строится `Group`; Test: `apps/desktop/src/engine/tests/voice.rs`

**Interfaces:**
- `Group` получает `rooms: Vec<Room>`; `Room { id: ChannelId, name: String }`. В `channels` остаются только текстовые.
- `Update::Voice(Voice)`; `Voice { device: DeviceId, muted: bool, deaf: bool, seats: Vec<Seat> }`; `Seat { room: ChannelId, user: UserId, device: DeviceId, muted: bool, deaf: bool, shows: Option<Shows> }`; `Shows { sound: bool }`. `Voice::own(&self) -> Option<&Seat>` ищет по `device`. Своё место есть в `seats`.
- `Command::AddRoom(String)`, `Command::Enter(ChannelId)`, `Command::Leave`, `Command::Hush { muted: bool, deaf: bool }`.
- `Update::Voice` приходит новому окну и потом только при переменах.

- [ ] **Step 1: Падающие тесты:** `rooms_are_not_channels` (созданная комната есть в `rooms` и нет в `channels`, а `Update::Show` её не открывает как канал); `friends_are_seen_in_a_room` (Боря зашёл и вышел); `person_enters_mutes_and_leaves` (место с `muted: true`, потом без места); `new_window_knows_that_we_are_in_a_room`; `closing_the_window_does_not_end_the_call` (Боря всё ещё видит Аню).
- [ ] **Step 2: Run** `cargo test -p aravan-desktop --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** `muted` и `deaf` помнит `Booth`, ядру они ставятся через `set_muted` и `set_deaf`. Присутствие рассказывается по `Presence`, `GroupChanged` и `PeerConnected/PeerDisconnected`, если отличается от рассказанного.
- [ ] **Step 4: Run** `cargo test -p aravan-desktop -p aravan-ui --all-features` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(desktop): tell the window about voice rooms`

---

### Task 2: Громкость, настройки звука и кнопка разговора

**Files:** Create: `apps/desktop/src/fingers.rs`; Modify: `apps/desktop/{Cargo.toml,src/main.rs,src/engine/{mod,booth}.rs}`, `link.rs`

**Interfaces:**
- `Update::Loud(Vec<(DeviceId, f32)>)`: пока окно открыто и человек в комнате, не чаще раза в 50 мс и только если что-то изменилось больше чем на 0,02; когда все замолчали или человек вышел, один раз нули или пустой список.
- `Sound { echo, noise, gain, music, hold_to_talk: bool, microphone: Option<String>, speakers: Option<String> }` в `link.rs`; `Command::AskSound` → `Update::Sound(SoundState)`; `SoundState { chosen: Sound, microphones: Vec<String>, speakers: Vec<String>, key: TalkKey }`; `enum TalkKey { Impossible, Unset, Waiting, Named(String) }`. `Command::Sound(Sound)` отвечает тем же `Update::Sound`. Оно же приходит новому окну.
- `Command::ChooseKey(bool)`: начать или передумать. `Command::Talk(bool)`: экранная кнопка.
- `Command::Volume { friend: UserId, volume: f32 }`, `Update::Volumes(HashMap<UserId, f32>)`.
- `trait Fingers: Send + Sync { fn can_look(&self) -> bool; fn is_down(&self, key: u8) -> bool; }`, `struct Keyboard`, `struct NoFingers`; `fn name(key: u8) -> Option<String>`; `fn choosable() -> impl Iterator<Item = u8>`. `Engine::start` получает `fingers: Arc<dyn Fingers>`.
- Клавиша лежит в `talk-key.json` рядом с `look.json`: `{"key": 5}`.

- [ ] **Step 1: Падающие тесты.** В `fingers.rs`: `every_key_has_its_own_name`; `clicks_and_escape_cannot_be_chosen`. В движке с придуманными пальцами: `loud_friend_is_heard_of_and_silence_is_told_once`; `sound_settings_are_kept`; `talk_key_opens_the_microphone_only_while_it_is_held`; `key_is_chosen_by_pressing_it` (клавиша, уже нажатая в начале, не считается; Esc возвращает прежнюю); `button_and_key_are_held_together` (отпустить одну мало); `closed_window_lets_the_key_go`; `damaged_key_file_means_no_key`; `volume_of_a_friend_is_kept`.
- [ ] **Step 2: Run** `cargo test -p aravan-desktop --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Пальцы спрашиваем раз в 15 мс и только если человек в комнате, выбрал `hold_to_talk` и клавишу, либо выбирает её сейчас.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(desktop): loudness, sound settings and a key to talk`

---

### Task 3: Программа показывает экран

**Files:** Create: `apps/desktop/src/engine/cinema.rs`; Modify: `link.rs`, `engine/mod.rs`

**Interfaces:**
- `Command::Screens` → `Update::Screens(Vec<Exhibit>)`; `Exhibit { is_window: bool, title: String, app: Option<String>, pixels: (u32, u32) }`. Пустой список значит, что спросит сама система.
- `Command::ShowScreen { which: Option<usize>, sharp: bool, lines: u32, sound: bool }`: номер в последнем списке, `None` просит систему. `Command::StopScreen`.
- `Update::Viewers(Vec<Viewer>)`; `Viewer { user: UserId, picture: Option<(u32, u32, u32)> }`: ширина, высота, картинок в секунду.
- Если звук просили, а система не даёт, приходит `Update::Trouble` со словами «Экран видно, а звук компьютера эта система не отдаёт».

- [ ] **Step 1: Падающие тесты** с доской вместо экрана (`Screens` из `testkit` ядра): `screen_is_shown_and_stopped` (у Бори появляется `shows`, потом пропадает); `viewers_are_told` (Боря смотрит через ядро, приходит зритель, потом пустой список); `strange_number_shows_nothing` (номер вне списка даёт `Failed`, паники нет).
- [ ] **Step 2: Run** `cargo test -p aravan-desktop --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Выбор через систему может длиться минуты, поэтому идёт в стороне от главного цикла.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(desktop): show the screen from the window`

---

### Task 4: Программа смотрит чужой экран

**Files:** Modify: `link.rs`, `engine/{mod,cinema}.rs`

**Interfaces:**
- `Command::Watch(Option<DeviceId>)`, `Command::WatchVolume(f32)`.
- `Update::Film(Film)`; `Film { of: DeviceId, pictures: watch::Receiver<Option<Arc<RenderImage>>> }`. Приходит сразу после `Watch(Some(_))`, раньше первой картинки. Когда смотреть больше нечего, отправляющий конец исчезает.
- `aravan_ui::link::picture(width: u32, height: u32, bgra: Vec<u8>) -> Option<Arc<RenderImage>>`: `None`, если байтов не столько.

- [ ] **Step 1: Падающие тесты:** `screen_of_a_friend_comes_to_the_window` (картинка с размерами доски); `only_the_last_picture_waits` (окно не читает секунду, потом получает последнюю, а не первую); `film_ends_with_the_show`; `closed_window_stops_watching` (у Бори пропадает зритель); `watching_nobody_is_not_a_disaster` (устройство без показа: `Failed` и конец фильма).
- [ ] **Step 2: Run** `cargo test -p aravan-desktop --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Перевод в BGRA идёт в задаче просмотра, не в главном цикле.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(desktop): bring the screen of a friend to the window`

---

### Task 5: Комнаты в списке и свои кнопки

**Files:** Create: `crates/ui/src/faces.rs` из `group/faces.rs`; Modify: `group/{mod,sidebar,dialogs,messages,search,calling}.rs`, `window.rs`, `words.rs`, `look/icons.rs`; Test: `crates/ui/tests/rooms.rs`

**Interfaces:**
- `Entity<Faces>` создаёт `AppWindow`, спрашивают `faces.read(cx).of(user)`. Вид, который рисует лица, следит за ними сам.
- `group::Event::Room(ChannelId)`, `Event::Channel` (человек открыл канал), `Event::Sound` — что нажали в списке.
- `GroupScreen::give_room(Around, window, cx)`; `Around { room: Option<ChannelId>, side: Side, covered: bool }`; `enum Side { None, Right, Top }`.
- Номера элементов: `("room", hash)`, `("seat", hash)`, `new-room`, `microphone`, `ears`.

- [ ] **Step 1: Падающие тесты:** `rooms_stand_apart_from_channels`; `faces_are_seen_under_the_room`; `friend_in_a_room_is_said_to_be_there` («в голосе» вместо «в сети»); `microphone_and_ears_are_next_to_the_name` (нажатие даёт `Hush`; если выключены уши, микрофон возвращает и их); `new_room_gets_a_name`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: FAIL.
- [ ] **Step 3: Реализовать.** Зачёркивание микрофона и ушей рисуется линией за 280 мс.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): voice rooms in the list`

---

### Task 6: Комната: плитки, кольца, «Зайти» и «Выйти»

**Files:** Create: `crates/ui/src/room/{mod,tiles,meter}.rs`; Modify: `window.rs`, `scene/{caravan,view}.rs`, `words.rs`

**Interfaces:**
- `RoomView::new(commands, faces, landscape, cx)`, `regroup(&Group, cx)`, `hear(Update, window, cx)`, `open(ChannelId, cx)`, `shown() -> Option<ChannelId>`; `room::Event::{Moved, Watch(DeviceId), Sound}`.
- `Meter { hear(f32), step(seconds) , value() -> f32, is_quiet() -> bool }`; `fn voice(loudness: f32) -> f32` = `((l - 0.35) / 0.45).clamp(0, 1)`: ниже −39 дБ тишина.
- `Landscape::speak(Vec<(UserId, f32)>)`: прибавка к высоте `7·v`, жуёт при `v > 0.12`.
- `words::seated(n) -> String`: «никого», «1 человек», «3 человека».

- [ ] **Step 1: Падающие тесты:** `voice_rises_fast_and_falls_slowly`; `quiet_room_is_not_drawn` (в тишине нет ни одного запроса кадра); `talking_redraws_the_room_and_not_the_talk` (у `GroupScreen` счётчик `drawn` стоит); `person_enters_by_the_button_or_by_two_clicks`; `room_with_friends_is_open_from_the_start`; `own_room_comes_to_the_front`; `way_out_is_always_in_sight` (10 человек, окно 1180×480); `two_computers_of_one_friend_are_two_tiles`; `camel_of_the_one_who_talks_jumps_and_chews`; `deleted_room_closes`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Плитка ниже 84 точек ложится в строку: лицо 30 слева, имя рядом.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): a voice room with friends in it`

---

### Task 7: Узкое окно и громкость друга

**Files:** Modify: `room/{mod,tiles}.rs`, `group/mod.rs`, `window.rs`

**Interfaces:**
- `room::is_beside(window) -> bool`: колонка помещается, если окно шире 1000 точек (при тексте 15). Панель лежит рядом с перепиской при ширине от 1080, а вместе с колонкой от 1342.
- Полоса 96 точек над перепиской: плитки в ряд, справа кнопка входа или выхода.
- Кнопка громкости на плитке друга открывает ползунок 0–200 %, шаг 5; `Command::Volume` уходит, когда ползунок отпустили и пока двигают, но не чаще раза в 100 мс.

- [ ] **Step 1: Падающие тесты:** `room_lies_over_the_talk_in_a_narrow_window`; `panel_and_room_share_the_window`; `friend_can_be_made_quieter`; `nobody_makes_themselves_louder` (на своей плитке ползунка нет).
- [ ] **Step 2–4:** как в задаче 6.
- [ ] **Step 5: Commit** `feat(ui): rooms in a narrow window and volumes of friends`

---

### Task 8: Панель «Звук» и «Держи и говори»

**Files:** Create: `crates/ui/src/room/sound.rs`; Modify: `group/mod.rs`, `room/tiles.rs`, `words.rs`

**Interfaces:**
- `Panel::Sound` рядом с `Tune` и `Search`. Открывается из меню на своём имени и шестерёнкой в комнате.
- `SoundPanel::new(commands, window, cx)`, `hear(SoundState, window, cx)`, `loud(f32, cx)`.
- Разделы: «Микрофон» (выбор и полоска громкости), «Колонки», «Обработка» (эхо, шум, ровная громкость, чистый звук), «Кнопка разговора». Чистый звук выключает остальные три, и это видно.
- Экранная кнопка: нажали `Talk(true)`, отпустили где угодно или окно потеряло внимание `Talk(false)`.

- [ ] **Step 1: Падающие тесты:** `microphone_is_chosen`; `lost_microphone_is_named` (выбранного устройства сейчас нет: имя видно, рядом «не подключён»); `clean_sound_turns_the_rest_off`; `key_is_asked_for_and_named`; `no_key_where_the_system_does_not_let` (`Impossible`: слова вместо кнопки); `let_go_outside_of_the_button`; `level_is_seen_only_in_a_room`.
- [ ] **Step 2–4:** как в задаче 6.
- [ ] **Step 5: Commit** `feat(ui): sound settings and a button to talk`

---

### Task 9: Показать экран

**Files:** Create: `crates/ui/src/room/picker.rs`; Modify: `room/{mod,tiles}.rs`, `words.rs`

**Interfaces:**
- Кнопка с монитором рядом с «Выйти». Окошко: экраны и окна строками (значок, название, программа, размер), «Плавно» и «Чётко», 720p, 1080p, 1440p, 4K, «Со звуком компьютера», «Показать». Последний выбор помнится, пока открыто окно.
- Пока показ идёт, на своей плитке «Тебя смотрят: 2» с подсказкой, кто и в каком качестве, и кнопка превращается в «Больше не показывать».

- [ ] **Step 1: Падающие тесты:** `screen_is_chosen_and_shown` (точная команда); `system_asks_itself` (пустой список); `quality_is_remembered`; `list_that_comes_late_is_shown`; `show_is_stopped_by_the_same_button`; `viewers_are_counted_and_named`.
- [ ] **Step 2–4:** как в задаче 6.
- [ ] **Step 5: Commit** `feat(ui): choose a screen and show it`

---

### Task 10: Посмотреть чужой экран

**Files:** Create: `crates/ui/src/room/stage.rs`; Modify: `room/{mod,tiles}.rs`, `group/mod.rs`, `window.rs`, `words.rs`

**Interfaces:**
- `Stage::new(film, name, has_sound, commands, window, cx)`; `size: Size`, `enum Size { Large, Small, Whole }`; `stage::Event::{Moved, Over}`.
- Большой экран стоит на месте переписки: сверху строка с именем, громкостью и кнопками «Уменьшить», «Во весь монитор», «Не смотреть». Маленький под плитками, нажатие возвращает большой. Во весь монитор: двойное нажатие или кнопка, назад Esc, строка прячется через две секунды без мыши.
- `AppWindow` держит `Option<Entity<Stage>>` и раскладывает всех через `arrange`.

- [ ] **Step 1: Падающие тесты:** `friend_shows_and_we_watch` (кнопка «Смотреть» даёт `Watch(Some(_))`, экран на месте переписки, канал не прочитан); `channel_brings_the_talk_back` (экран маленький, фильм идёт); `small_screen_grows_again`; `screen_that_is_over_gives_the_talk_back`; `escape_leaves_the_whole_monitor`; `pictures_do_not_redraw_the_talk`; `nobody_watches_after_leaving_the_room` (`Watch(None)`); `second_show_takes_the_place_of_the_first`.
- [ ] **Step 2–4:** как в задаче 6.
- [ ] **Step 5: Commit** `feat(ui): watch the screen of a friend`

---

### Task 11: Посмотреть, измерить, описать

**Files:** Modify: `crates/ui/examples/look.rs`, `docs/architecture/window.md`, `docs/architecture/README.md`, `docs/guides/window.md`, `docs/design/README.md`, `docs/measurements.md`, `README.md`, если там сказано, чего окно не умеет; `docs/security` или где описано, что программа слушает

- [ ] **Step 1:** Научить `just look` комнатам: друзья говорят по очереди, заходят, выходят и показывают экран с движущейся картинкой 1440p60.
- [ ] **Step 2:** Снять картинки через `driver`: комната, разговор, свой показ, выбор экрана, чужой экран, маленький экран, узкое окно, светлый лист, «Звук». Исправить, что некрасиво.
- [ ] **Step 3:** Измерить: окно без комнаты (как раньше, около 6% одного ядра), разговор на троих (до 10%), чужой экран 1440p60 (до 5% всего процессора и до 200 МБ), закрытое окно в комнате. Дольше держать, если рисуется не то, что меняется.
- [ ] **Step 4:** Описать новое в документах.
- [ ] **Step 5: Run** `just check` — Expected: всё проходит.
- [ ] **Step 6: Commit** `docs: voice rooms and screens in the window`

Дальше общий обзор всей ветки свежим взглядом и один проход исправлений.
