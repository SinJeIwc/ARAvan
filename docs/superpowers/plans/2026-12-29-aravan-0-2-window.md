# ARAvan 0.2.0, этап 1: окно — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Настройки собраны в одном месте с вкладками, окошки стали красивыми, профиль уходит друзьям по кнопке, файлы приезжают по нажатию, а экран можно показывать в 120 кадров.

**Architecture:** Вместо трёх панелей появляется один каркас `options`: он рисует заголовок, прокрутку и список вкладок на месте каналов, а вкладка рисует только своё содержимое. Окошки так же получают общий каркас `board` с живым пейзажем сверху. Что должно лежать на диске, по-прежнему решает ядро одним списком, меняется только правило, что в него попадает.

**Tech Stack:** GPUI 0.3 через `gpui-kit` 1.1.0, ядро и медиа как есть. Новых библиотек нет.

**Spec:** [2026-12-29-aravan-0-2-design.md](../specs/2026-12-29-aravan-0-2-design.md): «Настройки», «Окошки», «Файлы и картинки в чате», «Показ экрана в 120 кадров». Макет: `docs/design/mockup/next/{options,create,chat}.js`.

## Решения этого плана, которых нет в дизайне

- **Иконка, цвет и общее место канала приходят на втором этапе.** Им нужны новые события протокола. Каркас окошка делается сейчас, и вид канала в нём пока один: пейзаж того места, которое каналу и так досталось.
- **«Роли» и «Мои компьютеры» тоже на втором этапе, «Особенное» на третьем.** Пустых вкладок и серых кнопок не показываем. До тех пор на месте «Моих компьютеров» стоит «Безопасность» с тем, что уже есть.
- **Появляется вкладка «Связь».** Как мы соединены с друзьями, проверка интернета и журнал сейчас живут в «Группе», а в дизайне им места не нашлось.
- **То, что уже лежит на диске, остаётся лежать.** Новое правило «само ничего не приезжает» решает, что скачивать, а не что стирать. Иначе после обновления пропало бы всё, что приехало само раньше, и взять это снова было бы не у кого.
- **Загруженное по нажатию может стереться, отправленное своё нет.** Поэтому у выбора человека появляется третий вид, «попросил», между «хранить» и «ничего». Сутки после нажатия файл не стирается, даже если места не хватило, иначе большой фильм не загрузился бы никогда.
- **«Есть только у Ани» программа не пишет.** Она этого не знает: файл мог загрузить друг, который сейчас не в сети. Пишет то, что знает: «Аня не в сети. Загрузится, когда она появится».
- **Частоту кадров выбирают там же, где размер, в окошке показа.** В «Звуке и голосе» стоит та же настройка, и программа её помнит.

## Global Constraints

- Протокол не меняется: `wire_format` зелёный без правок, версия 3.1.
- Вкладка настроек — один файл и одна строка в списке вкладок. Своего заголовка, крестика и прокрутки у неё нет.
- Внешний вид, звук и место меняются сразу. Профиль уходит друзьям только по кнопке «Сохранить».
- На виду остаётся то, без чего человек ошибётся: что действие нельзя отменить и что файл опасен. Остальные объяснения за знаком «i».
- По умолчанию само не приезжает ничего, даже превью. «До 25 МБ» — это `25 * 1024 * 1024`, опасное по имени не приезжает само никогда.
- Кадров в секунду 30, 60 или 120, по умолчанию 60.
- В окне шириной 720 точек всё видно и нажимается.
- Экраны не содержат своих цветов. Слова лежат в `crates/ui/src/words.rs`. `crates/ui` не знает ни ядра, ни диска. Без `unsafe`.
- Ветка `feat/settings-window`, каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. **Человек обновился с 0.1.0, и у него много файлов, которые приехали сами.** Ничего не стёрлось. Тест: `what_is_here_stays_when_nothing_comes_by_itself` (задача 6).
2. **Пришло сообщение, пока поверх переписки открыты настройки.** Оно не считается прочитанным. Тест: `message_under_the_settings_is_not_read` (задача 3).
3. **Окно закрыли с несохранённым профилем.** Друзьям не ушло ничего. Тест: `closed_window_keeps_the_profile_as_it_was` (задача 4).
4. **Чужая программа прислала картинку без размера, 100000×1 или 0×0.** Мозаика не ломается и не вылезает из листа. Тест: `strange_shapes_fit_into_the_mosaic` (задача 7).
5. **В пачке есть запрещённый админом файл или программа под видом картинки.** Одно нажатие загружает остальные, а этот нет. Тест: `press_leaves_out_what_is_forbidden` (задача 7).

---

## Файлы

```
crates/ui/src/hint.rs              # знак «i» и то, что из него всплывает
crates/ui/src/options/mod.rs       # каркас настроек и список вкладок
crates/ui/src/options/parts.rs     # заголовок, пояснение, строка-действие, две строки
crates/ui/src/options/me.rs        # «Профиль» (из tune/me.rs)
crates/ui/src/options/safety.rs    # «Безопасность» (из household), рядом oath.rs
crates/ui/src/options/sound.rs     # «Звук и голос» (из room/sound.rs)
crates/ui/src/options/space.rs     # «Файлы и место»
crates/ui/src/options/ways.rs      # «Связь» (из household/links.rs)
crates/ui/src/options/friends.rs   # «Друзья» (из household/people.rs)
crates/ui/src/options/about.rs     # «О программе»
crates/ui/src/tune/                # «Внешний вид»: без каркаса, движение внутри
crates/ui/src/board/mod.rs         # каркас окошка: пейзаж, знак, кнопки
crates/ui/src/board/asks.rs        # «точно удалить?» и другие вопросы
crates/ui/src/group/news.rs        # что экран группы делает с новостями (из mod.rs)
crates/ui/src/group/mosaic.rs      # как картинки одного сообщения делят место
crates/core/src/files/{index,plan}.rs  # что должно быть на этом компьютере
crates/media/src/screen/format.rs  # 30, 60 и 120
```

---

### Task 1: Пузыри по умолчанию

**Files:** Modify: `crates/ui/src/look/taste.rs`, `crates/ui/tests/chat.rs`, `docs/guides/window.md`

- [ ] **Step 1: тесты.** В `taste.rs`: `Taste::default().talk == Talk::Bubbles`; `chosen_talk_stays`: вид, сохранённый в файл с `"talk": "roomy"`, читается как `Roomy`; файл без `talk` даёт `Bubbles`.
- [ ] **Step 2:** `cargo test -p aravan-ui --all-features talk` падает на первом утверждении.
- [ ] **Step 3: код.** `#[default]` переезжает на `Bubbles`, и `Bubbles` встаёт первым в списке на вкладке. Готовые наборы, где вид сообщений не указан, получают пузыри.
- [ ] **Step 4:** тесты окна проходят. Те, что проверяли просторный вид и не говорили об этом, теперь выбирают его сами.
- [ ] **Step 5: коммит** `feat(ui): show messages as bubbles unless told otherwise`.

### Task 2: Знак «i»

**Files:** Create: `crates/ui/src/hint.rs`. Modify: `crates/ui/src/lib.rs`, `crates/ui/tests/tune.rs`

**Interfaces:** Produces:
```rust
/// A small sign that says more when it is pressed.
pub fn hint(id: &'static str, title: &'static str, text: &'static str) -> impl IntoElement
```
Сам знак — кнопка с подписью `title` для чтения вслух, объяснение живёт в элементе `("hint", id)`.

- [ ] **Step 1: тесты.** `sign_tells_more_when_pressed`: на вкладке «Окно» текста `LOGO_ABOUT` не видно; после нажатия на знак рядом с «Логотип» он виден; Escape и нажатие мимо убирают его, а панель остаётся открытой.
- [ ] **Step 2:** падает: знака нет.
- [ ] **Step 3: код** на `Popover` из `gpui_kit::component`. Ширина 300, текст набран как `note`.
- [ ] **Step 4:** тест проходит. **Step 5: коммит** `feat(ui): hide long explanations behind a sign`.

### Task 3: Один каркас для настроек

**Files:** Create: `crates/ui/src/options/*`, `crates/ui/src/group/news.rs`, `crates/ui/tests/options.rs`. Modify: `crates/ui/src/{window,lib,words}.rs`, `crates/ui/src/group/{mod,sidebar}.rs`, `crates/ui/src/tune/mod.rs`, `crates/ui/src/room/mod.rs`, `crates/ui/examples/look/*`, тесты окна, `docs/architecture/window.md`. Delete: `crates/ui/src/household/`, `crates/ui/src/room/sound.rs`

**Interfaces:** Consumes: `hint`. Produces:
```rust
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab { Me, Safety, Look, Sound, Space, Ways, Friends, About }

/// What a tab does when it comes before the eyes and when it goes away.
pub trait Page: Render {
    fn begin(&mut self, _: &mut Window, _: &mut Context<Self>) {}
    fn end(&mut self, _: &mut Window, _: &mut Context<Self>) {}
    /// Told to every tab, open or not.
    fn hear(&mut self, _: &Update, _: &mut Window, _: &mut Context<Self>) {}
}

pub struct Options { /* open: Option<Tab>, leaves: Vec<Leaf> */ }
impl Options {
    pub fn show(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>);
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>);
    pub fn tab(&self) -> Option<Tab>;
    pub fn show_friend(&mut self, friend: UserId, window: &mut Window, cx: &mut Context<Self>);
}
```
Элементы: лист `options`, список вкладок `tabs`, вкладка в нём `("tab", n)` с подписью из `words::options`, содержимое `me-tab`, `look-tab` и так далее, `close-options`. В `group::Panel` остаётся только поиск.

- [ ] **Step 1: тесты** в `tests/options.rs`:
  - `settings_take_the_place_of_the_chat`: шестерёнка открывает `options` и `tabs`, `chat` и каналов нет; `close-options` и Escape возвращают их, и курсор снова в поле сообщения;
  - `every_tab_opens`: по очереди все вкладки, у каждой свой `…-tab`, прокрутка начинается сверху;
  - `sound_opens_from_the_voice_room`: кнопка звука в комнате открывает `sound-tab`, уходит `AskDevices`, при закрытии `StopAsking`;
  - `message_under_the_settings_is_not_read`: с открытыми настройками уходит `Look(None)`, после закрытия снова `Look(Some(..))`;
  - `settings_shrink_the_screen_of_a_friend`: большой показ уступает место, как при выборе канала;
  - `settings_fit_into_a_small_window`: 720×480, каждая вкладка нажимается;
  - имя друга в списке слева открывает «Друзей» с его карточкой.
- [ ] **Step 2:** падают: `options` нет.
- [ ] **Step 3: код.** `Leaf` держит вкладку как `AnyView` и вызывает `begin`, `end` и `hear`, список собирается в одном месте по строке на вкладку. `Household` распадается на `Safety`, `Ways`, `Space`, `Friends`: у каждого только своё состояние, общие строки в `parts.rs`. «Движение» становится разделом «Внешнего вида». `LOGO_ABOUT`, `THEME_ABOUT`, `MUSIC_ABOUT`, `SPACE_ABOUT`, `OWN_DECISIONS_ABOUT` и похожие уходят за знак «i»; советы «Украли компьютер» и «Поймал вирус» остаются на виду. Новости в `group/mod.rs` переезжают в `news.rs`.
- [ ] **Step 4:** старые тесты `tune`, `me`, `sound`, `household`, `safety`, `links`, `sets` следуют за новыми именами и проходят, ни одна проверка поведения не выброшена.
- [ ] **Step 5:** снимки `just look` всех вкладок в 1180×760 и 720×480, на тёмном и светлом листе. Рядом с макетом они выглядят не хуже.
- [ ] **Step 6: документация и коммиты** `refactor(ui): split the news of the group screen`, `feat(ui): gather the settings in one place`.

### Task 4: Профиль по кнопке

**Files:** Modify: `crates/ui/src/{faces,window}.rs`, `crates/ui/src/options/{mod,me}.rs`, `crates/ui/src/group/sidebar.rs`, `crates/ui/tests/me.rs`, `docs/architecture/window.md`

**Interfaces:** Produces:
```rust
/// How the person would look to the friends.
#[derive(Clone, PartialEq)]
pub struct Draft { pub name: String, pub look: Look, pub picture: Option<Portrait> }
pub enum Portrait { New(Arc<RenderImage>, Vec<u8>), Drawn }
impl Faces {
    pub fn try_on(&mut self, change: impl FnOnce(&mut Draft), cx: &mut Context<Self>);
    /// What differs from what the friends see, in words.
    pub fn unsaved(&self) -> Vec<&'static str>;
    pub fn save(&mut self, cx: &mut Context<Self>);
    pub fn forget(&mut self, cx: &mut Context<Self>);
}
```
`Page` получает `fn may_leave(&self, _: &App) -> bool { true }`. `faces::Event` остаётся прежним и дополняется `Picture(Option<Vec<u8>>)`.

- [ ] **Step 1: тесты** в `tests/me.rs`:
  - `nothing_is_told_until_saved`: меняем имя, рамку, цвет, статус и ждём минуту — команд нет, полоса говорит «Не сохранено: имя, рамка, цвета, статус»;
  - `saved_once`: «Сохранить» отправляет одно `SetName` и одно `Wear`, полоса исчезает;
  - `taken_back`: «Отменить» возвращает карточку и поля;
  - `friends_list_shows_the_old_look`: пока не сохранено, в списке друзей и в переписке человек выглядит по-старому, новое видно только на карточке;
  - `leaving_asks`: переход на другую вкладку, Escape и канал спрашивают «Сохранить / Не сохранять / Остаться»;
  - `closed_window_keeps_the_profile_as_it_was`;
  - `empty_name_is_not_saved`;
  - `change_from_another_computer_is_seen`: пришёл новый облик, а черновика нет — карточка показывает его; черновик есть — он остаётся.
- [ ] **Step 2:** падают: черновик уходит сам через две секунды.
- [ ] **Step 3: код.** Таймер и `unsent` уходят. Фотография выбирается здесь, меню у имени ведёт на эту вкладку. Полоса `save-bar` стоит под прокруткой.
- [ ] **Step 4:** тесты проходят. **Step 5: коммит** `feat(ui): tell friends about a new look only when asked to`.

### Task 5: Окошки

**Files:** Create: `crates/ui/src/board/{mod,asks}.rs`, `crates/ui/tests/boards.rs`. Modify: `crates/ui/src/{naming,news,words}.rs`, `crates/ui/src/group/{dialogs,channels,voice,cargo}.rs`, `crates/ui/src/room/picker.rs`, `crates/ui/src/tune/sets.rs`, `crates/ui/src/options/{friends,safety}.rs`, `docs/architecture/window.md`

**Interfaces:** Produces:
```rust
/// What stands on the landscape: an icon and what it is about.
pub struct Sign { pub icon: IconName, pub name: SharedString }

/// The frame that every dialog has: the landscape with a sign above, and what
/// is said under it.
pub fn board(dialog: Dialog, scenery: Scenery, sign: Sign, cx: &App) -> Dialog
pub enum Scenery { Here, At(Place) }

/// A question about something that cannot be undone.
pub struct Ask { pub title: SharedString, pub about: SharedString, pub yes: (&'static str, SharedString), pub icon: IconName }
impl Ask { pub fn ask(self, then: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App); }

/// Presses once to ask and once more to do.
pub fn twice(id: &'static str, label: &'static str, sure: &'static str, does: impl Fn(&mut Window, &mut App) + 'static) -> Twice
```

- [ ] **Step 1: тесты** в `tests/boards.rs`:
  - `new_place_is_a_channel_or_a_room`: `new-channel` открывает `board` с выбором «Переписка» и «Голос»; имя появляется на знаке по мере набора; «Создать» отправляет `CreateChannel` или `CreateRoom`; пустое имя не создаёт;
  - `channel_is_changed_and_deleted_in_one_place`: «Изменить» открывает то же окошко без выбора вида, «Удалить» видит только админ, первое нажатие меняет надпись на «Точно удалить?», второе отправляет `DeleteChannel`; если между ними курсор ушёл из кнопки, вопрос забывается;
  - `board_fits_into_a_small_window`: 720×480, кнопки внизу видны, середина прокручивается;
  - `still_board_does_not_ask_for_frames`: при «Без движения» окошко не просит кадров.
- [ ] **Step 2:** падают. **Step 3: код.** Пейзаж — `Vista` с медленно идущей камерой, движение подчиняется настройке. Все четырнадцать мест, где открывалось окошко библиотеки, переходят на `board` или `Ask`; `open_alert_dialog` в `crates/ui/src` больше не встречается.
- [ ] **Step 4:** тесты и снимки каждого окошка. **Step 5: коммит** `feat(ui): give dialogs a landscape and one frame`.

### Task 6: Само ничего не приезжает

**Files:** Modify: `crates/core/src/files/{mod,index,plan}.rs`, `crates/core/src/net/files.rs`, `crates/core/src/api/files.rs`, `crates/core/tests/core/files.rs`, `crates/ui/src/{link,words}.rs`, `crates/ui/src/options/space.rs`, `apps/desktop/src/engine/{mod,files}.rs`, `apps/cli/src/chat.rs`, `docs/architecture/core/files.md`

**Interfaces:** Produces:
```rust
// core
pub enum Automatic { #[default] Nothing, Pictures, Small }
pub enum Choice { Nothing, Keep, /** May go when it is old. */ Asked, Drop }
impl Core { pub async fn automatic(&self) -> Result<Automatic, CoreError>;
            pub async fn set_automatic(&self, what: Automatic) -> Result<(), CoreError>; }
pub(crate) fn wanted_files(&self, here: &HashSet<BlobHash>, now_ms: u64) -> Result<Vec<Wanted>, JournalError>
// link
pub struct Space { pub taken: u64, pub limit: u64, pub automatic: Automatic }
Command::LoadByItself(Automatic)
```

- [ ] **Step 1: тесты** в `index.rs` и `tests/core/files.rs`:
  - `nothing_comes_by_itself`: Боря получает сообщение с картинкой, через секунду `FileState::Absent` и у неё, и у превью; после `choose_file(Asked)` приезжают оба;
  - `pictures_come_if_told_to`: при `Pictures` приезжает `кот.jpg`, но не `смета.pdf` и не `кот.jpg.exe`; при `Small` всё до 25 МБ, кроме опасного по имени;
  - `what_is_here_stays_when_nothing_comes_by_itself`: файл приехал при `Small`, выбрали `Nothing`, перезапустили — он `Here`;
  - `asked_goes_when_it_is_old`: место кончилось, стирается попрошенное давно, а своё отправленное и попрошенное сегодня остаются;
  - `asked_is_loaded_even_if_it_is_larger_than_the_place`;
  - `asked_again_after_it_went`: стёртое по старости загружается снова по нажатию.
- [ ] **Step 2:** падают. **Step 3: код.** `Asked` хранится числом 3, `choose_file(Asked)` ставит и `used`. `automatic` лежит в `meta` рядом с `file_limit`. Настройка на вкладке «Файлы и место» — `segments`.
- [ ] **Step 4:** тесты ядра, программы и окна проходят; те, что ждали файл без просьбы, просят его или включают `Small`.
- [ ] **Step 5: документация и коммит** `feat(core): load files only when they are asked for`.

### Task 7: Мозаика

**Files:** Create: `crates/ui/src/group/mosaic.rs`. Modify: `crates/ui/src/group/{cargo,gallery,viewer,messages}.rs`, `crates/ui/src/link.rs`, `apps/desktop/src/engine/files.rs`, `crates/ui/tests/files.rs`, `docs/architecture/window.md`

**Interfaces:** Consumes: `Choice::Asked`. Produces:
```rust
/// Where each of the pictures goes, in points from the corner.
pub fn mosaic(shapes: &[Option<(u32, u32)>], width: f32, tallest: f32) -> (Vec<Bounds<f32>>, f32)
```
`File.picture: Option<Shape>` есть у любой картинки и у любого видео, загружены они или нет: `Shape { preview: Option<BlobHash>, pixels: Option<(u32, u32)>, plays: bool }`.

- [ ] **Step 1: тесты.** `mosaic.rs`: от одной до десяти картинок занимают всю ширину без дыр и не перекрываются; `strange_shapes_fit_into_the_mosaic` с `None`, `(0, 0)`, `(100_000, 1)`, `(1, 100_000)`. `tests/files.rs`:
  - `pictures_wait_for_a_press`: пять картинок — пять пустых клеток, подпись «5 фото, 18 МБ», команд нет;
  - `one_press_loads_all`: нажатие отправляет `Fetch` на каждую;
  - `press_leaves_out_what_is_forbidden`;
  - `next_press_opens_the_viewer`; стрелки листают в пределах сообщения, Escape закрывает;
  - `viewer_saves_to_the_computer`: `viewer-save` отправляет `Save` для той картинки, что на экране;
  - `loading_is_seen`: пока едет, верблюд идёт по нижнему краю пачки, а подпись говорит, сколько приехало.
- [ ] **Step 2–4:** падают, код, проходят. Снимки пачек по 1, 2, 3, 5 и 10.
- [ ] **Step 5: коммит** `feat(ui): gather the pictures of a message in a mosaic`.

### Task 8: Файлы и подделки

**Files:** Modify: `crates/ui/src/group/{cargo,enclose}.rs`, `crates/ui/src/{link,words}.rs`, `crates/core/src/files/content.rs`, `apps/desktop/src/engine/{files,porter}.rs`, `crates/ui/tests/{files,enclose}.rs`, `docs/architecture/core/files.md`, `docs/guides/window.md`

**Interfaces:** Produces: `Command::Take(File)` — загрузить и положить в «Загрузки»; `Update::Looked { path: PathBuf, danger: Option<Danger>, pretends: bool }` — что внутри у того, что человек собрался отправить; `Command::LookInside(PathBuf)`; `File.pretends: bool`.

- [ ] **Step 1: тесты.** `file_goes_straight_to_downloads`: одно нажатие, файл едет и сам оказывается в «Загрузках»; программа под видом документа сначала спрашивает, как сейчас. `absent_author_is_named`: «Аня не в сети. Загрузится, когда она появится». `false_picture_is_told_to_the_sender`: `котик.jpg` с программой внутри в поле сообщения получает предупреждение до отправки. `false_picture_is_not_shown`: у получателя после загрузки вместо снимка предупреждение, «Открыть» нет.
- [ ] **Step 2–4:** падают, код, проходят.
- [ ] **Step 5: коммит** `feat: put files into downloads and tell about false pictures`.

### Task 9: 120 кадров

**Files:** Modify: `crates/media/src/screen/{mod,format,capture,paint}.rs`, `crates/ui/src/{link,words}.rs`, `crates/ui/src/room/picker.rs`, `crates/ui/src/options/sound.rs`, `apps/desktop/src/engine/{mod,screen}.rs`, `docs/architecture/core/rooms.md`, `docs/guides/window.md`, `docs/measurements.md`

**Interfaces:** Produces: `Plan { look, lines, fps: u32 }`; `Formats::new(look, lines, fps, width, height)`; `Command::ShowScreen { which, sharp, lines, fps, sound }`; `Sound.fps: u32` и `SoundChange::Fps(u32)`.

- [ ] **Step 1: тесты** в `format.rs`: при 120 первый формат 120 кадров, следующий тот же размер в 60, дальше как раньше; при 30 выше тридцати нет; `Sharp` не меняется. В `paint.rs`: кодировщик, который не успевает, через две секунды получает 60 и не возвращается к 120 до конца показа; VP8 выше 60 не берётся. В окне: выбор в `picker` уходит в команде и запоминается.
- [ ] **Step 2–4:** падают, код, проходят.
- [ ] **Step 5: замер** на этом компьютере примером `film`: сколько кадров доходит при 120, время кодирования, доля видеокарты. Число с датой в `docs/measurements.md`.
- [ ] **Step 6: коммит** `feat(media): show the screen in 120 frames`.

### Task 10: Проверка целиком

- [ ] Руководство `docs/guides/window.md` описывает то, что есть: настройки, профиль, файлы, показ.
- [ ] `just check` и сборка протокола под wasm проходят.
- [ ] Настоящая программа с двумя своими папками: `--data-dir … --local`. Картинки приезжают по нажатию, профиль уходит по кнопке, настройки открываются из комнаты.
- [ ] Ревью всей ветки одним свежим взглядом, исправления, готово к PR.
