# ARAvan: живое окно, этап 4 — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Каждый выбирает рамку, два цвета имени, статус и появление в комнате, и друзья видят его таким.

**Architecture:** Облик едет к друзьям новым обычным событием `profile.look`, протокол становится 3.1. Ядро отдаёт облик вместе с остальным профилем, окно превращает его в `Guise`: известные рамку и появление и цвета, которые можно прочитать. Всё, что живёт само, рисует один слой поверх окна (`Finery`). Переписка, комната и панель только отмечают в нём, где стоят лица и имена, и сами не перерисовываются: GPUI перерисовывает вместе с видом всех, внутри кого он лежит, поэтому отдельный вид внутри переписки тянул бы её за собой тридцать раз в секунду.

**Tech Stack:** GPUI 0.3 через `gpui-kit` 1.1.0. Новых библиотек нет.

**Spec:** [2026-12-25-aravan-living-window-design.md](../specs/2026-12-25-aravan-living-window-design.md), этап 4 и «Как настройки доходят до друзей». Макет: `docs/design/mockup/window/{app.js,frames.js}`.

## Решения этого плана, которых нет в дизайне

- **Кто ничего не выбирал, выглядит спокойно.** Рамки и появления нет, имя окрашено в цвет попоны его верблюда. Цвет считается из номера человека, поэтому у всех он один и тот же.
- **У человека один цвет.** Если он выбрал свои, первый из них становится и попоной верблюда, и цветом плитки в комнате, и светом, который пробегает по его сообщению.
- **К появлениям добавлено «Тихо».** Иначе от фейерверка нельзя отказаться.
- **Событие хранится вечно, поэтому пишется не на каждое движение ползунка.** У себя человек видит облик сразу, а к друзьям он уходит, когда две секунды ничего не менялось, или когда окно закрывают. Если всё вернулось как было, не пишется ничего.
- **Готовые пары цветов.** Восемь пар из макета одним нажатием, и рядом два своих цвета.
- **Рамка живёт там, где лицо стоит отдельно:** у сообщений, в списке друзей, у своего имени, на плитках комнаты и в панели. В стопке лиц под названием комнаты, в поиске и в списке после `@` её нет: там лица мелкие и лежат друг на друге. У тех, кто не в сети, рамки в списке тоже нет.
- **Появление играет раз в минуту на человека.** У друга с плохой связью плитка может пропадать и возвращаться, и каждый раз салют никому не нужен. Больше трёх сразу тоже не играет.
- **Статус стоит под именем** в списке друзей и под своим именем.
- **Время рамок общее с пейзажем.** Он встал, и они встали. Своих часов у них нет.

## Global Constraints

- Старшая версия протокола остаётся 3, младшая становится 1. Старые байты не меняются: `wire_format` дополняется, но не правится.
- Номера рамок: 0 никакой, 1 караван, 2 костёр, 3 орбиты, 4 сияние, 5 сугроб, 6 венок, 7 пиксели. Номера появлений: 0 тихо, 1 искры, 2 салют, 3 молния, 4 метель, 5 верхом. Неизвестный номер хранится как есть, а рисуется как 0.
- Статус до 40 знаков.
- Имя читается с контрастом не меньше 4,5 на любом листе, пейзаже, картинке и подсветке, какие бы цвета ни прислал друг.
- Рамка рисуется в квадрате 1,62 от лица. Появление длится не дольше 2,6 секунды.
- Пейзаж и рамки не чаще 30 кадров в секунду, появления идут с частотой экрана. Когда ничего не движется, окно не просит кадров.
- «Спокойно»: рамки идут медленнее, имена не переливаются, появлений нет. «Без него»: рамки стоят.
- В экранах нет `rgb`, `rgba` и `hsla`: цвета берутся из темы и из `Guise`.
- Строки на русском, в `crates/ui/src/words.rs`. `crates/ui` не знает ни ядра, ни диска. Без `unsafe`.
- Ветка `feat/window-me`, каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. **Друг прислал чёрные, белые или одинаковые цвета.** Имя читается и на тёмном, и на светлом листе, и над пейзажем. Тест: `any_name_is_read_anywhere` (задача 3).
2. **Над лицами открылись панель, просмотр картинки или меню.** Рамки не рисуются поверх них. Тест: `nothing_shines_through_the_panel` (задача 4).
3. **Человек крутит цвет минуту, передумывает или сразу закрывает окно.** В историю уходит не больше одного события, а при закрытии окна выбранное не теряется. Тесты: `look_is_sent_once_and_not_while_it_changes`, `closed_window_sends_the_look` (задача 7).
4. **Друг с плохой связью выпадает и возвращается каждые десять секунд.** Салют не повторяется. Тест: `lost_line_is_not_celebrated` (задача 6).
5. **История получена старой программой, потом программу обновили.** Облики друзей, которые она сохранила и не поняла, появляются. Тест: `looks_kept_by_an_older_program_are_seen` (задача 2).

---

## Файлы

```
crates/protocol/src/body.rs          # событие profile.look
crates/core/src/view.rs              # облик в профиле человека
crates/core/src/api/mod.rs           # set_look
crates/ui/src/guise/mod.rs           # Guise, Frame, Entrance: что значит облик в окне
crates/ui/src/guise/frames.rs        # как нарисованы рамки
crates/ui/src/guise/entrance.rs      # как нарисованы появления
crates/ui/src/guise/finery.rs        # слой поверх окна и отметки в нём
crates/ui/src/guise/name.rs          # имя двумя цветами
crates/ui/src/faces.rs               # лица и облики, свой черновик
crates/ui/src/tune/me.rs             # вкладка «Я»
```

---

### Task 1: Событие `profile.look`

**Files:** Modify: `crates/protocol/src/{body,verdict,version,testkit,event,lib}.rs`, `crates/protocol/tests/{wire_format.rs,wire_format.txt}`, `docs/protocol/{events,README}.md`

**Interfaces:** Produces:
```rust
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Look {
    pub frame: u16,
    pub colours: [[u8; 3]; 2],
    pub shines: bool,
    pub entrance: u16,
    pub status: String,
}
Body::ProfileLook(Look)              // kind "profile.look", 21-й по счёту
pub const MAX_STATUS_CHARS: usize = 40;
```

- [ ] **Step 1: тесты.** `kind_names_match_spec` ждёт 21 имя, последнее `profile.look`; в `at_and_over` статус из 40 и 41 знака «я» (счёт в знаках, а не в байтах); `sample_bodies()` получает облик; в таблице `event.rs` `("profile.look", false)`; в `wire_format` новая строка с байтами, старые строки не тронуты; в `verdict` облик принимается без канала и отвергается с каналом.
- [ ] **Step 2:** `cargo test -p aravan-protocol --all-features` не собирается: нет `ProfileLook`.
- [ ] **Step 3: код.** Вариант добавляется после `FileBlock`, до `Erased`. `PROTOCOL_VERSION` 3.1.
- [ ] **Step 4:** тесты и `cargo build -p aravan-protocol --target wasm32-unknown-unknown` проходят. В `git diff wire_format.txt` только добавленные строки (и строки, где записана сама версия, если они есть).
- [ ] **Step 5: документация и коммит** `feat(protocol): add how a person looks to friends`.

### Task 2: Облик в ядре и в программе

**Files:** Modify: `crates/core/src/{view.rs,api/mod.rs,net/hub.rs}`, `crates/ui/src/link.rs`, `apps/desktop/src/engine/mod.rs`, все места, где строится `Person`; Test: `crates/core/src/journal/tests.rs`, `crates/core/tests/network`, `apps/desktop/src/engine/tests.rs`

**Interfaces:** Consumes: `Look`. Produces: `view::Person.look: Option<Look>`, `Core::set_look(&self, look: Look) -> Result<(), CoreError>` (не пишет ничего, если облик такой же), `link::Person.look: Option<Look>`, `Command::Wear(Look)` (`Command::Look` уже занят).

- [ ] **Step 1: тесты.** `last_look_counts`: два облика подряд, виден второй, статус очищен `clean_line`, имя и картинка не потеряны. `same_look_is_not_written_again`: после второго `set_look` с тем же обликом событий столько же. `looks_kept_by_an_older_program_are_seen`: события, записанные как непонятые с `judged_by` 3.0, после открытия новой программой видны в `people()`. В сети: облик друга доходит, и приходит `CoreEvent` о группе. В программе: `Command::Wear` возвращается в `Update::Group`.
- [ ] **Step 2:** не собирается. **Step 3: код.** `profiles()` читает оба вида событий одним запросом. **Step 4:** тесты проходят.
- [ ] **Step 5: коммит** `feat(core): keep and share how a person looks`.

### Task 3: Цвета и имена

**Files:** Create: `crates/ui/src/guise/{mod,name}.rs`; Modify: `crates/ui/src/{faces.rs,look/dress.rs,group/*,room/{mod,tiles}.rs,words.rs}`

**Interfaces:** Produces:
```rust
pub enum Frame { None, Caravan, Fire, Orbit, Aurora, Snow, Petals, Pixels }   // ALL, number(), of(u16)
pub enum Entrance { Quiet, Sparks, Salute, Bolt, Blizzard, Camel }            // так же
pub struct Guise { pub frame: Frame, pub colours: [Hsla; 2], pub shines: bool, pub entrance: Entrance, pub status: SharedString }
impl Guise { pub fn new(user: UserId, look: Option<&Look>) -> Guise; pub fn own(&self) -> Hsla }
Faces::guise(&self, user: UserId) -> Guise
look::Ground { Sheet, Air }
look::written(colour: Hsla, on: Ground, cx: &App) -> Hsla     // контраст не меньше 4,5
guise::nick(name: SharedString, guise: &Guise, on: Ground, cx: &App) -> StyledText
```

- [ ] **Step 1: тесты.** `any_name_is_read_anywhere` в `dress.rs`: чёрный, белый, жёлтый, синий, серый и сетка оттенков; все места, часы и худшие картинки; листы тёмный и светлый; подсветки `called` и `lit`; смесь двух цветов в середине имени тоже читается. `unknown_numbers_are_nothing_special`. `nobody_has_chosen_yet`: без облика цвет равен `rug(user)`. `one_colour_everywhere`: попона, плитка и имя берут первый цвет. `status_stands_under_the_name` в списке друзей и у себя.
- [ ] **Step 2:** не собирается. **Step 3: код.** Имя красится по буквам: a → b → a. **Step 4:** тесты проходят.
- [ ] **Step 5: коммит** `feat(ui): give names two colours and a status`.

### Task 4: Живые рамки

**Files:** Create: `crates/ui/src/guise/{frames,finery}.rs`; Modify: `crates/ui/src/{window.rs,faces.rs,scene/{mod,easel,camel}.rs}`, места, где стоят лица

**Interfaces:** Produces:
```rust
pub enum Layer { Group, Room }
impl Finery { pub fn begin(&mut self, layer: Layer); pub fn cover(&mut self, layer: Layer, bounds: Bounds<Pixels>); }
guise::dressed(face: Img, points: f32, guise: &Guise, layer: Layer, faces: &Entity<Faces>, cx: &App) -> AnyElement
frames::paint(frame: Frame, colours: [Hsla; 2], time: f64, half: Half, easel: &mut Easel)   // Half::{Back, Front}
```
Отметка ставится при рисовании лица, а не при раскладке: список раскладывает строки по нескольку раз. Слой чистится, когда вид рисуется заново, и остаётся как был, когда вид взят из памяти. Слой окна рисует заднюю половину рамки, лицо поверх неё и переднюю половину.

- [ ] **Step 1: тесты.** `frames_live_without_the_messages`: за секунду пейзаж рисовался больше двадцати раз, а `GroupScreen.drawn` не вырос. `nothing_shines_through_the_panel`: узкое окно, открыта панель, под ней отметок нет. `every_frame_can_be_painted`: все рамки, все размеры от 24 до 96, время 0, 1e6 и цвета с нулевой насыщенностью. `still_frames_stand`: в «Без него» окно не просит кадров.
- [ ] **Step 2:** не собирается. **Step 3: код** по `frames.js`. **Step 4:** тесты проходят. Снимки всех рамок сравнить с макетом.
- [ ] **Step 5: замер** тактов с восемью рамками на экране и без них. Если рамки стоят больше двух процентов ядра, упростить фигуры.
- [ ] **Step 6: коммит** `feat(ui): put living frames around faces`.

### Task 5: Имя переливается

**Files:** Modify: `crates/ui/src/guise/{name,finery}.rs`

- [ ] **Step 1: тесты.** `shining_name_moves_with_the_landscape`: цвета букв в момент 0 те же, что у спокойного имени, через полпериода (1,7 с) другие; `long_name_shines_only_where_it_is_seen`: у обрезанного имени буквы после многоточия не рисуются; `calm_name_does_not_shine`.
- [ ] **Step 2:** падают. **Step 3: код.** Период 3,4 секунды. **Step 4:** проходят. **Step 5: коммит** `feat(ui): let a name shine`.

### Task 6: Появления

**Files:** Create: `crates/ui/src/guise/entrance.rs`; Modify: `crates/ui/src/{window.rs,room/{mod,tiles}.rs,guise/finery.rs}`

**Interfaces:** Produces:
```rust
pub enum Arena { Tile(DeviceId), Card }
impl Finery { pub fn celebrate(&mut self, who: UserId, arena: Arena, guise: &Guise, cx: &mut Context<Self>); pub fn is_playing(&self, cx: &App) -> bool }
entrance::paint(entrance: Entrance, seconds: f32, arena: Bounds<Pixels>, colours: [Hsla; 2], seed: u64, window: &mut Window)
```
Каждая искра считается из времени и номера, без памяти между кадрами.

- [ ] **Step 1: тесты.** `friend_comes_with_a_salute`: вход друга в открытую комнату запускает показ, и он кончается сам, после чего окно не просит кадров. `those_who_are_there_already_are_quiet`: открытая комната с людьми ничего не запускает. `lost_line_is_not_celebrated`: второй вход через десять секунд тихий, через минуту с показом. `no_more_than_three_at_once`. `calm_window_is_not_lit_up`. `every_entrance_ends`: через 2,6 секунды ни одна искра не видна, ни в какой момент нет NaN.
- [ ] **Step 2:** падают. **Step 3: код** по `enter` из `app.js`. **Step 4:** проходят, снимки в середине каждого показа. **Step 5: коммит** `feat(ui): greet friends who enter a room`.

### Task 7: Вкладка «Я»

**Files:** Create: `crates/ui/src/tune/me.rs`; Modify: `crates/ui/src/{faces.rs,window.rs,words.rs,tune/{mod,controls}.rs,group/{mod,sidebar}.rs}`; Test: `crates/ui/tests/me.rs`

**Interfaces:** Produces:
```rust
impl Faces { pub fn try_on(&mut self, change: impl FnOnce(&mut Look), cx: &mut Context<Self>); pub fn unsent(&mut self) -> Option<Look> }
faces::Event::Look(Look)      // две секунды ничего не менялось
```
Вкладка стоит между «Окно» и «Движение». Сверху карточка: пейзаж 104 точки высотой, лицо 72 с рамкой, имя, статус. Ниже рамка (4 в ряд, своё лицо 34), имя (готовые пары, два цвета, «Имя переливается»), статус (поле на 40 знаков), появление (нажатие играет его на карточке и прокручивает к ней). В меню своего имени есть пункт «Как меня видят», он открывает эту вкладку.

- [ ] **Step 1: тесты.** `every_choice_is_seen_at_once` (рамка, пара, цвет, переключатель, появление, статус), `look_is_sent_once_and_not_while_it_changes`, `closed_window_sends_the_look`, `nothing_is_sent_if_nothing_changed`, `news_do_not_undo_what_is_being_chosen` (пока человек выбирает, пришла группа со старым обликом), `status_is_forty_signs_long`, `entrance_can_be_tried`, всё доступно с клавиатуры.
- [ ] **Step 2:** падают. **Step 3: код.** **Step 4:** проходят, снимки на тёмном и светлом листе.
- [ ] **Step 5: коммит** `feat(ui): choose how friends see you`.

### Task 8: Документация, пример, замеры

**Files:** Modify: `docs/{how-it-works,measurements,README}.md`, `docs/architecture/window.md`, `docs/guides/window.md`, `README.md`, `docs/design/window.jpg`, `crates/ui/examples/look`

- [ ] У друзей в `just look` облики из макета, часть друзей без облика.
- [ ] `docs/guides/window.md`: как выглядеть для друзей. `docs/architecture/window.md`: слой поверх окна и почему он один, как добавить рамку и появление. `docs/measurements.md`: сколько стоят рамки.
- [ ] Полная проверка: `cargo fmt --check`, clippy, тесты, wasm. Коммит `docs: describe how friends see each other`.
