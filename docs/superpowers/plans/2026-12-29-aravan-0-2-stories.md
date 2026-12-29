# ARAvan 0.2.0, этап 3: «Истории» — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** У группы появляется общий альбом: события на «Дороге», снимки и видео по дням, дата из самого снимка, оригиналы у всех.

**Architecture:** «Истории» — канал нового вида, а событие и снимок в нём — обычные события протокола. Ядро ведёт из них таблицу `photos` и отдаёт окну альбом целиком. Дату, место съёмки и обложку разбирает программа того, кто добавляет, поэтому друзьям приезжает готовая маленькая копия и им не нужен ни HEIC, ни раскодировщик видео. Оригиналы едут отдельной медленной очередью.

**Tech Stack:** Rust, postcard, SQLite, iroh, GPUI 0.3 через `gpui-kit` 1.1.0. Новые библиотеки: `heifer` 1.12 (HEIC, MIT или Apache-2.0, без `unsafe`), `fs4` (сколько места на диске), на Windows `windows` 0.62 (кадр из видео, в сборке уже есть).

**Spec:** [2026-12-29-aravan-0-2-design.md](../specs/2026-12-29-aravan-0-2-design.md), раздел «Истории». Макет: `docs/design/mockup/next/{stories,create}.js`.

## Что показала проверка HEIC и обложек

HEIC читается без `unsafe`. Библиотека `heifer` открыла образцы libheif, в том числе 10-битный с прозрачностью и сложенный из плиток, а снимок на 12 мегапикселей уменьшила за 31 мс. Обрезанные файлы дают ошибку, а не падение. Библиотека молодая, поэтому обращается к ней один файл.

Обложку видео на Windows отдаёт система: функции WinRT в крейте `windows` безопасные, кадр приходит за 0,2 секунды. На маке есть команда `qlmanage -t`, она стоит в каждой macOS. По рассказам, на файле без видео она зависает, поэтому сначала мы сами смотрим, есть ли внутри видеодорожка, и ждём её не дольше двадцати секунд. На Linux обложки нет, там значок плёнки. Проверить мак можно только на GitHub.

## Решения этого плана, которых нет в дизайне

- **Создать «Истории» может тот, кто создаёт каналы** (`MakePlaces`): это канал. События внутри заводит любой, у кого есть `MakeStories`, а оно по умолчанию у всех.
- **Чужой снимок удаляет `Clean`, а переносит и меняет ему дату `MakeStories`.** Своё можно всегда.
- **Дата бывает трёх видов**: неизвестна, только день, день со временем. Мессенджер часто оставляет в имени один день, и придумывать к нему время не надо. Пояса нет нигде: 15:30 остаётся 15:30 у всех.
- **Дни события считаются по снимкам.** Если человек назвал день сам, событие начинается с него.
- **Место съёмки затирается нулями прямо в файле**, длина не меняется. Поэтому снимок не пережимается, а один и тот же файл у всех получает один и тот же хеш. Убираем из JPEG, PNG, WebP, HEIC, MP4 и MOV.
- **Перед тем как стереть оригинал, программа спрашивает не «есть ли он у тебя», а «хранишь ли ты его».** Иначе трое с маленькими дисками увидели бы его друг у друга и стёрли все трое. Для этого новый вопрос `Ask::Keeps`.
- **Оригиналы не качаются и у того, кто сам в голосовой.** Медленная очередь обходит друзей, которые сидят в комнате: их интернет сейчас нужен разговору.
- **Сам приезжает только снимок до 100 МБ.** Больше бывает либо видео, либо обман, и то и другое по нажатию.
- **В одной пачке до 500 снимков.** Превью всей пачки лежат в памяти, пока человек её смотрит.
- **Уведомление одно на пачку**: «Вася добавляет снимки в „Море“», следующее от того же человека не раньше чем через десять минут.

## Global Constraints

- Версия протокола остаётся 4.0: она ещё не вышла. Новые виды и значения добавляются в конец, строки событий в `wire_format.txt` не меняются.
- «Истории» у группы одни: действуют те, что созданы раньше.
- Маленькая копия до 100 КБ, она приезжает сразу. Оригиналы не быстрее 20 Мбит/с, ждут, пока человек в голосовой комнате или показывает экран, и останавливаются, когда на диске меньше 5 ГБ.
- «Истории» не входят в предел для чата, программа их сама не стирает. В режиме «маленькие копии» оригинал уходит, только если его хранят ещё хотя бы двое.
- Видео загружается по нажатию.
- Поля `photo.add` стираются при удалении, как текст сообщения. Удалили событие — снимки остаются «Без события».
- Место съёмки по умолчанию убирается и в «Историях», и в чате.
- Экраны не содержат своих цветов, слова лежат в `crates/ui/src/words.rs`, `crates/ui` не знает ядра и диска, без `unsafe`, чужие байты не вызывают паники.
- Ветка `feat/stories`, каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`. На GitHub без «да» владельца ничего не уходит.

## Review Focus

1. **В снимке испорчен или нарочно закручен EXIF** (ссылка на саму себя, смещение за концом). Снимок добавляется без даты, программа не падает и не зависает. Тест: `broken_exif_is_no_date` (задача 2).
2. **Двое без связи создали «Истории» одновременно, и второй уже выложил снимки.** Видно одни, снимки второго не пропали, и их предлагают перенести. Тест: `second_stories_wait_to_be_moved` (задача 4), `strays_move_once` (задача 5).
3. **Три друга с маленькими дисками сразу решили освободить место.** Последние копии не стёрлись. Тест: `small_disks_do_not_count_each_other` (задача 6).
4. **У друга другой часовой пояс.** Снимок стоит в том же дне и с тем же временем. Тест: `time_of_a_shot_is_the_same_everywhere` (задача 9).
5. **Событие удалили, пока другой добавлял в него пачку.** Снимки легли «Без события», ни один не потерялся. Тест: `photos_of_a_deleted_story_stay` (задача 4).

---

## Файлы

```
crates/protocol/src/stories.rs              # StoryCard, Taken
crates/core/src/files/shot/{mod,exif,film,name}.rs  # дата, место, длина
crates/core/src/files/cover/{mod,windows,macos}.rs  # кадр из видео
crates/core/src/album.rs                    # таблица снимков и альбом
crates/core/src/api/stories.rs              # что умеют «Истории»
crates/core/src/net/{album,pace}.rs         # кто хранит, медленная очередь
apps/desktop/src/engine/album.rs            # альбом для окна, пачки
crates/ui/src/stories/{mod,road,wall,event,adding,arrange,when}.rs
docs/protocol/stories.md
```

### Task 1: События «Историй» в протоколе

**Files:** Create `crates/protocol/src/stories.rs`, `docs/protocol/stories.md`. Modify `body.rs`, `verdict.rs`, `ask.rs`, `testkit.rs`, `lib.rs`, `tests/wire_format.txt`, `docs/protocol/{README,events,roles,files,chat}.md`.

**Produces:**

```rust
pub struct StoryCard { pub name: String, pub day: Option<i32>, pub place: u8, pub hour: u8 }
pub enum Taken { Unknown, Day(i32), Moment(i64) }   // дни и секунды от 1970, местные, без пояса
ChannelKind::Stories                                 // третий
Body::StoryCreate(StoryCard)
Body::StoryEdit { target: EventId, card: StoryCard }
Body::StoryDelete { target: EventId }
Body::PhotoAdd { story: Option<EventId>, file: Attachment, taken: Taken, seconds: Option<u32> }
Body::PhotoEdit { target: EventId, story: Option<EventId>, taken: Taken }
Body::PhotoDelete { target: EventId }
Ask::Keeps(BlobHash)                                 // ответ: один байт 1 или пусто
pub const MAX_STORY_SIGNS: usize = 60;
```

`photo.add` можно стереть, остальные нет. У `*.edit` и `*.delete` цель стоит в событии. `Taken::day(self) -> Option<i32>`.

- [ ] Тест `stories_are_judged_by_rights` в `verdict.rs`: с правами «Всех друзей» `{MakeStories}` участник создаёт событие и добавляет снимок, канал создать не может; без `MakeStories` свой `story.edit` принят, чужой `NotAllowed`; чужой `photo.edit` принят с `MakeStories` и отвергнут без него; чужой `photo.delete` принят только с `Clean`. Без цели все четыре дают `NeedTarget`.
- [ ] Дополнить `sample_bodies`, `kind_names_match_spec`, `target_is_not_in_the_body`, `at_and_over` (имя 60/61 знак), `erased_event_is_judged_like_the_whole_one` (`photo.add`). Увидеть, что не собирается, затем падает.
- [ ] Написать код. `just test -p aravan-protocol` зелёный, старые строки `wire_format.txt` не тронуты, новые добавлены.
- [ ] Документы: `stories.md` — что за канал, три вида даты, почему без пояса, одновременное создание, кто что может, вопрос `Keeps`. Коммит `feat(protocol): add stories, events and photos`.

### Task 2: Дата и место внутри снимка

**Files:** Create `crates/core/src/files/shot/{mod,exif,film,name}.rs`. Modify `files/mod.rs`, `files/shelf.rs` (читает через `Washed`), `api/files.rs`, `files/index.rs` (настройка).

**Produces:**

```rust
pub struct Patch { pub at: u64, pub bytes: Vec<u8> }
pub struct Facts { pub taken: Taken, pub seconds: Option<u32>, pub has_film: bool, pub place: Vec<Patch> }
pub fn facts(file: &mut (impl Read + Seek), name: &str) -> io::Result<Facts>;  // порча внутри — не ошибка
pub struct Washed<R>;  // Read, кладёт заплаты на ходу
name::taken(name: &str) -> Taken
Core::washes() -> bool, Core::set_washes(bool)     // по умолчанию true
```

EXIF ищем в JPEG (APP1), PNG (`eXIf`, с новой CRC), WebP (`EXIF`), HEIC (блок после `Exif\0\0`). Дата: `DateTimeOriginal`, потом `DateTimeDigitized`, потом `DateTime`; нули и год раньше 1990 — нет даты. Место: обнуляется весь GPS IFD со значениями, на которые он указывает; в XMP — значения `exif:GPS*`. В MP4 и MOV: `mvhd` (длина, время UTC), `com.apple.quicktime.creationdate` (местное, важнее), место — `©xyz`, `loci` и ключи с `location`. Ограничения: не глубже 8 ящиков, не больше 4096 записей, `moov` до 64 МБ, IFD дважды не читаем.

- [ ] Тесты `exif.rs` на собранных в тесте байтах, оба порядка байтов: `date_is_read_as_the_camera_wrote_it`, `place_is_zeros_and_nothing_else_changes` (отличаются только байты GPS, картинка раскодируется в те же точки), `broken_exif_is_no_date`, proptest `no_bytes_break_it` (случайные байты и испорченный настоящий снимок).
- [ ] Тесты `film.rs`: `film_tells_when_and_how_long`, `place_of_a_film_is_erased`, `sound_alone_is_no_film`.
- [ ] Тест `name.rs`: `IMG_20260620_153012.jpg`, `PXL_20260620_123012345.jpg`, `Screenshot_2026-06-20-15-30-12.png`, `photo_2026-06-20_15-30-12.jpg`, `WhatsApp Image 2026-06-20 at 15.30.12.jpeg`, `20260620_153012.heic` — момент; `IMG-20260620-WA0001.jpg` — день; `DSC_0042.jpg`, `99999999.jpg`, `20261340_1.jpg` — неизвестно.
- [ ] Тест ядра `photo_in_the_chat_loses_its_place` и `place_stays_if_the_person_wants`.
- [ ] Код, все тесты зелёные, коммит `feat(core): read when a photo was taken and forget where`.

### Task 3: HEIC и обложка видео

**Files:** Modify `files/preview.rs`, `api/files.rs`, `crates/core/Cargo.toml`, `deny.toml`, если понадобится. Create `files/heic.rs`, `files/cover/{mod,windows,macos}.rs`, `crates/core/testdata/{film.mp4,photo.heic}` (сделаны нами, до 10 КБ каждый).

**Produces:** `preview(file: &[u8]) -> Option<Preview>` понимает HEIC; `cover::cover(path: &Path) -> Option<DynamicImage>`; `Core::show_file` отдаёт HEIC как JPEG со стороной до 2560.

- [ ] Тесты: `heic_has_a_preview`, `broken_heic_has_none` (обрезан в десяти местах), `heic_that_claims_too_much_is_refused`, `film_has_a_cover` (Windows и macOS; кадр того цвета, что в файле), `cover_of_a_text_is_nothing`.
- [ ] Код. `qlmanage` пишет во временную папку, через 20 секунд убивается. На Windows кадр берётся, только если система вернула картинку, а не значок.
- [ ] Окно: `Cargo` в `engine/files.rs` считает HEIC картинкой. Коммит `feat(core): show photos from an iPhone and covers of films`.

### Task 4: Альбом в базе

**Files:** Create `crates/core/src/album.rs`. Modify `store.rs` (схема 6, переход с 5), `journal/mod.rs`, `unread.rs`, `view.rs`.

**Produces:**

```rust
pub struct Story { pub id: EventId, pub author: UserId, pub card: StoryCard, pub made_ms: u64 }
pub struct Photo { pub id: EventId, pub author: UserId, pub at: Hlc, pub story: Option<EventId>,
                   pub file: Attached, pub taken: Taken, pub seconds: Option<u32> }
pub struct Album { pub channel: ChannelId, pub author: UserId, pub stories: Vec<Story>,
                   pub photos: Vec<Photo>, pub strays: usize }
Journal::album(&self, me: &UserId) -> Result<Option<Album>, JournalError>
Journal::channels()  // без «Историй»; их отдаёт Journal::stories_channel() -> Option<Channel>
```

Таблица `photos` заполняется там же, где `describe`. Повтор хеша в одном событии показан один раз, раньше добавленный. `strays` — сколько моих снимков лежит во вторых «Историях».

- [ ] Тесты: `history_of_0_1_0_gets_a_place_for_photos` (переход 5→6), `album_is_the_same_in_any_order` (proptest: события вразнобой дают тот же альбом), `photos_of_a_deleted_story_stay`, `second_stories_wait_to_be_moved`, `deleted_photo_leaves_no_words` (имя файла не найти в файле базы), `deleted_stories_erase_their_photos`, `same_photo_is_shown_once`, `photos_are_counted_as_new`, `photo_in_a_chat_channel_is_nothing`.
- [ ] Код, коммит `feat(core): keep an album of stories`.

### Task 5: Что можно делать с «Историями»

**Files:** Create `crates/core/src/api/stories.rs`. Modify `api/mod.rs`, `crates/words/src/lib.rs`.

**Produces:**

```rust
pub struct Shot { pub source: Source, pub name: String, pub mime: String, pub facts: Facts,
                  pub size: u64, pub preview: Option<Vec<u8>>, pub pixels: Option<(u32, u32)> }
pub enum Source { Disk(PathBuf), Here(BlobHash) }
Core::create_stories() -> Result<ChannelId, CoreError>          // StoriesExist, если уже есть
Core::album() -> Result<Option<Album>, CoreError>
Core::add_story(StoryCard), Core::change_story(EventId, StoryCard), Core::delete_story(EventId)
Core::examine(Source) -> Result<Shot, CoreError>                // NotAPhoto: не снимок и не видео
Core::add_photo(&Shot, Option<EventId>, Taken, wash: bool) -> Result<EventId, CoreError>
Core::change_photos(Vec<(EventId, Option<EventId>, Taken)>)     // пишет только то, что поменялось
Core::delete_photo(EventId)
Core::gather_strays() -> Result<usize, CoreError>
```

- [ ] Тесты: `photo_goes_to_a_friend_with_its_date`, `same_file_in_chat_and_album_lies_once`, `program_is_not_a_photo`, `strays_move_once` (события с тем же именем сливаются, повторный вызов ничего не делает), `only_one_stories_can_be_made`.
- [ ] Код, фразы для новых ошибок, коммит `feat(core): add photos and events to the stories`.

### Task 6: Оригиналы у всех

**Files:** Create `net/pace.rs`, `net/album.rs`. Modify `net/files.rs`, `net/download.rs`, `files/index.rs`, `files/plan.rs`, `net/session.rs` (ответ на `Keeps`), `api/files.rs`, `lib.rs`.

**Produces:**

```rust
pub enum Keeping { Originals, Small }             // Core::keeping(), Core::set_keeping()
pub struct AlbumSize { pub taken: u64, pub coming: usize, pub is_tight: bool }
Core::album_size() -> AlbumSize; CoreEvent::Album  // место кончилось или освободилось
Wanted { hash, size, has_place, is_slow }
Config { album_speed: u64, free_space: u64, … }   // 2_500_000 байт/с и 5 ГБ, в тестах другие
```

Порядок: попрошенное, превью, потом медленная очередь по одному файлу. `Pace::take(bytes)` считает общую скорость очереди. Вошли в комнату или показываем экран — медленные загрузки прерываются, начатое остаётся.

- [ ] Тесты: `small_copies_come_first`, `originals_wait_while_we_talk`, `originals_are_not_taken_from_whoever_talks`, `slow_queue_keeps_its_speed`, `film_comes_when_asked`, `loading_stops_when_the_disk_is_full`, `album_is_not_in_the_limit_of_the_chat`, `small_disk_keeps_the_last_copy`, `small_disks_do_not_count_each_other`, `opened_photo_does_not_wait_in_the_slow_queue`.
- [ ] Код, `docs/architecture/core/files.md`, коммит `feat(core): keep the originals of the album at everyone`.

### Task 7: Альбом между программой и окном

**Files:** Create `apps/desktop/src/engine/album.rs`, `tests/album.rs`. Modify `link.rs`, `engine/{mod,news,obey,files,porter,group}.rs`.

**Produces** (в `link.rs`, без `Debug`):

```rust
Update::Album(Option<Arc<Album>>)
Update::Shots(Vec<Shot>)          // разобранные по мере готовности; Shot { path, trouble, taken, … }
Update::Adding { done: usize, all: usize, failed: usize }
Command::{MakeStories, ReadStories, Examine(Vec<PathBuf>), ExamineFile { file, name }, ForgetShots,
          AddShots { shots: Vec<Chosen>, wash: bool }, AddStory { card, .. }, ChangeStory, DeleteStory,
          ChangePhotos, DeletePhotos(Vec<EventId>), Keep(BlobHash), SaveStory { story, folder },
          GatherStrays, Keeping(Keeping), Wash(bool)}
Chosen { path: PathBuf, story: Where, taken: Taken }
enum Where { None, Story(EventId), New(usize) }    // новые события пачки идут списком карточек
```

Разбор идёт в четыре потока. Альбом рассказывается не чаще трёх раз в секунду.

- [ ] Тесты: `batch_makes_its_events_first`, `one_bad_file_does_not_stop_the_batch`, `closed_window_does_not_stop_the_batch`, `friend_hears_about_a_batch_once`, `event_is_saved_into_a_folder`.
- [ ] Код, коммит `feat(desktop): carry the album to the window`.

### Task 8: «Что-то особенное» и место «Историй» в окне

**Files:** Create `crates/ui/src/stories/mod.rs`. Modify `board/naming.rs`, `group/{mod,channels,sidebar,dialogs}.rs`, `options/roles/mod.rs`, `words.rs`.

Третий кусочек переключателя в окошке нового канала — «Особенное»: ночь в дюнах и гирлянда, которая загорается лампочка за лампочкой; поля имени нет; если «Истории» уже есть, кнопка говорит «Уже есть» и не нажимается. Строка «Истории» стоит над каналами, со счётчиком. Экран «Историй» занимает место переписки, как настройки, и закрывается каналом. В ролях появляется переключатель «Создавать события в „Историях“».

- [ ] Тесты: `special_is_offered_beside_a_channel`, `second_stories_are_not_offered`, `stories_stand_above_the_channels`, `stories_give_way_to_a_channel`, `empty_stories_invite_to_begin`.
- [ ] Код, снимок окна, коммит `feat(ui): make stories out of the dialog for channels`.

### Task 9: Стена снимков и просмотр

**Files:** Create `stories/{wall,when}.rs`. Modify `group/{gallery,viewer}.rs` (просмотр умеет открывать не только сообщение).

`wall::rows(shapes: &[f32], width: f32, height: f32) -> Vec<Row>`: ряд тянется на всю ширину, последний остаётся своего размера. `when::{day_of, title, moment, parse}` работают с `Taken` без пояса. «Все снимки»: дни от новых к старым, рисуется только видимое. На видео длина и, если оно есть у одного, «только у Ани». В просмотре: влево и вправо по альбому, кто и когда, сохранить, «Хранить у себя» для видео, поменять дату, перенести в другое событие, удалить.

- [ ] Тесты: `last_row_keeps_its_size`, `rows_fill_the_width`, `time_of_a_shot_is_the_same_everywhere`, `dates_are_read_as_people_write_them` (`20.06.2026 15:30`, `20 июня 2026`), `album_opens_a_photo_and_goes_on`, `foreign_photo_is_not_offered_to_delete`.
- [ ] Код, снимок окна, коммит `feat(ui): show all photos of the album`.

### Task 10: Событие

**Files:** Create `stories/event.rs`. Modify `board/naming.rs` или `stories/card.rs` (окошко события: имя, когда, где, время дня, удалить).

Сверху обложка с пейзажем места, имя, даты, лица тех, кто снимал, и кнопки «Добавить снимки», «Изменить», «Сохранить всё в папку». Ниже дни, в конце «Без даты» со знаком «i». «Без события» открывается так же, но без пейзажа и без изменения.

- [ ] Тесты: `event_is_divided_by_days`, `undated_are_at_the_end`, `event_shows_who_was_there`, `deleting_an_event_says_that_photos_stay`, `button_to_change_is_only_for_those_who_may`.
- [ ] Код, снимок окна, коммит `feat(ui): open an event of the stories`.

### Task 11: «Дорога»

**Files:** Create `stories/road.rs`. Modify `group/mod.rs` (`outside` отдаёт место и час остановки).

События слева направо по дате. Та, что посередине, крупная; колесо, стрелки, перетаскивание и щелчок переводят к соседней, пейзаж за окном едет в её место и час. Внизу шкала по месяцам. Открывается на последнем событии. Со «спокойной» анимацией переход мгновенный.

- [ ] Тесты: `road_opens_at_the_last_event`, `landscape_goes_with_the_road`, `keys_go_along_the_road`, `months_stand_by_their_time`, `event_without_photos_has_a_place_on_the_road`.
- [ ] Код, снимок окна, коммит `feat(ui): walk from event to event`.

### Task 12: Добавить снимки

**Files:** Create `stories/{adding,arrange}.rs`.

```rust
arrange(shots: &[Taken], spans: &[(EventId, i32, i32)]) -> Vec<Pile>   // Pile { place: Where, shots: Vec<usize> }
```

День внутри события или рядом с ним (±1) — туда; остальное собирается в новые события, дни подряд вместе; без даты — «Без события». Внутри события всё идёт в него. В окошке: перетащить или выбрать, кучки с превью и списком «куда», имя нового события, дата у отдельного снимка, сдвиг времени всей пачки (день, час, минута в обе стороны), переключатель «Убрать место съёмки», знак «i» у недатированных, строка про файлы, которые не снимки. Кнопка «Добавить 48 снимков», потом ход пачки на экране «Историй».

- [ ] Тесты: `batch_goes_to_events_of_its_days`, `days_in_a_row_are_one_event`, `undated_go_nowhere_by_themselves`, `shift_moves_the_whole_batch`, `person_changes_where_a_pile_goes`, `inside_an_event_everything_goes_into_it`, `not_a_photo_is_said_and_left_out`.
- [ ] Код, снимок окна, коммит `feat(ui): sort a batch of photos before it is added`.

### Task 13: Настройки, снимок из чата, вторые «Истории»

**Files:** Modify `options/space.rs`, `group/{messages,gallery}.rs`, `stories/mod.rs`, `words.rs`.

В настройках: сколько занимают «Истории», «оригиналы у меня» или «маленькие копии», предупреждение, когда меньше 5 ГБ, «Убирать место съёмки». У снимка в чате правой кнопкой «Добавить в „Истории“». Полоска «Вы создали „Истории“ одновременно, твои 12 снимков лежат отдельно» с кнопкой «Перенести».

- [ ] Тесты: `size_of_the_album_is_apart`, `picture_of_the_chat_goes_to_the_stories`, `strays_are_offered_to_move`, `little_space_is_said`.
- [ ] Код, коммит `feat(ui): settle where the album lives`.

### Task 14: Документы и проба

- [ ] `docs/architecture/{window,apps}.md`, `docs/guides/window.md`, `docs/guides/cli.md` (терминал «Истории» не показывает), `docs/how-it-works.md`; в дизайне отметить, что HEIC и обложки получились. Коммит `docs: describe the stories`.
- [ ] Две настоящие программы: событие, пачка из тридцати снимков, видео, удаление. В голосовую не заходить: она включает микрофон.
- [ ] Альбом из 5000 снимков: сколько занимает рассказ окну и прокрутка. Числа в `docs/measurements.md`.

## Проверка всего этапа

`cargo test --workspace --all-features`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo build -p aravan-protocol --target wasm32-unknown-unknown`, `cargo fmt --check` по нашим крейтам, `cargo deny check`. Expected: без ошибок и предупреждений. Потом одно ревью всей ветки свежим взглядом и один проход исправлений.

---

## Что решили по ходу

Здесь всё, чего не было ни в дизайне, ни в плане, и во что это обойдётся, если решение окажется неудачным.

### Снимки и события

- Кто меняет чужое событие без права, получает тот же ответ, что и с чужим сообщением: «это не твоё».
- Снимок, который уже лежит в этом событии, второй раз не записывается. Если двое добавили его, не видя друг друга, виден один, а про остальные ядро говорит окну. Дату меняем и удаляем сразу у всех, которые человеку можно трогать. Цена: копия друга останется, и окошко предупреждает об этом заранее.
- Тот, кто завёл событие, меняет и удаляет его и без права на «Истории».
- Место и час, которых человек не трогал, в событие не записываются.
- Если в событии две недели никто не снимал, это время ему не принадлежит. Цена: в отпуске с таким перерывом снимки из середины попросят себе новое событие.
- Событие без имени называется своими днями вместе с годом.
- На «Дороге» событие с одним снимком из 2015 года встанет в 2015 год, пока кто-нибудь не поправит дату.

### Место съёмки

- Exif ищем по всему файлу, а не по коробкам каждого формата. Цена: файл читается ещё раз.
- В необработанных снимках (DNG) место тоже вырезается. Если рядом с координатами лежит что-то незнакомое, координаты всё равно закрываем.
- Маршрут, который GoPro пишет прямо в поток видео, остаётся. Об этом сказано в `files.md`.

### Файлы

- То, что попросил человек, едет раньше любых маленьких копий, и в чате тоже. Иначе открытый файл ждал бы две тысячи копий альбома.
- Оригиналы у всех едут в разном порядке, чтобы друзья не тянули один и тот же снимок с его автора. Цена: самые новые приедут не первыми.
- Файл с именем программы сам не приезжает и в альбом.
- Файл, которого ни у кого не нашлось, спрашиваем снова через 5, 10, 20 секунд и дальше реже, до десяти минут. Раньше ждали сразу десять минут, и друг, соединённый через третьего, видел пустой альбом.
- Обложка у видео теперь есть и в чате.
- Открытый снимок, которого здесь нет, едет сразу. На маленьком диске иначе его бы никто не попросил.
- Событие сохраняется в новую папку с его именем.

### Окно

- Вместо «только у Ани» написано «хранит только Аня» и «хранишь только ты»: программа не умеет склонять имена.
- Кто хранит видео, спрашиваем, когда плитка попала на экран, и ещё раз, когда кто-то пришёл или ушёл.
- Дата и событие снимка меняются в одном окошке.
- Событие открывается ещё и из «Всех снимков», по имени рядом с днём, а «Назад» ведёт туда, откуда пришли.
- Без событий дороги нет, видны сразу все снимки.
- Стопку на дороге рисует сама программа: повернуть картинку GPUI не умеет. Цена: до двенадцати готовых картинок в памяти.
- В узком окне соседние стопки лежат наполовину под средней, а имя есть только у неё.
- Щелчок мимо окошка «Добавить снимки» его не закрывает, иначе одним промахом пропала бы разложенная сотня.
- То, что человек решил сам, программа не переделывает: ни место снимка, ни дату, вписанную рукой.
- Когда пачка легла удачно, программа молчит. Говорит только о том, что не вышло.
- «Добавить в „Истории“» есть в меню, только если картинка уже загружена.
- В настройках чат и альбом считаются отдельно, а часть про «Истории» появляется вместе с ними.
- Ctrl+F в «Историях» ведёт в поиск по каналу: искать по снимкам нечего.
- Снимки, которые быстро пролистали, больше не разбираются, и в чате тоже. Раньше окно после рывка через пять тысяч снимков работало ещё десять секунд и занимало гигабайт.

### Как писали

- `jiff` стал зависимостью ядра, раньше он был только у окна. Для пробы слишком большой картинки тестам нужен кодировщик из `heifer`, для обложек на Windows — `bmp` в `image`.
- Пачка выбирается номерами, а не путями: у картинки из чата пути нет. Команды «прочитал „Истории“» нет, хватает обычной `Look`. Добавились `AskKeepers` и `Keepers`.
- Папка, брошенная в окно, значит файлы прямо в ней.
- Два старых теста движка иногда не дожидались ответа, когда рядом шли сотни других: `second_start_calls_the_first` и `loud_friend_is_heard_of_and_silence_is_told_once`. Теперь они ждут сколько нужно, а сам код проверен отдельно и был в порядке.
- Код обложек для Mac здесь собрать не на чем, его проверит GitHub.
- Когда компьютер очень занят, Windows сначала отдаёт вместо обложки значок проигрывателя. Программа спрашивает ещё раз, но не дольше двадцати секунд. Если компьютер загружен вдвое больше, чем может, и этого мало, тогда видео уйдёт без обложки.
- После починки обложек настоящие программы ещё раз не запускали, есть только тест `cover_is_the_same_the_second_time`.

### Осталось мелочью

- Один файл, который не вышло записать, обрывает сохранение всего события в папку.
- Испорченный HEIC, на котором споткнулась библиотека, записывается как падение программы, и при следующем запуске она скажет, что в прошлый раз что-то сломалось. На деле она продолжала работать.
- Пачка в пятьсот снимков в альбом из нескольких тысяч ложится на несколько секунд дольше, чем могла бы: перед каждым снимком альбом читается заново.
- Окошко «Добавить снимки» заново собирает список событий для каждой стопки. Со ста разными днями в одной пачке оно может стать задумчивым.
- Загрузка, которую отменили в чате, не приедет сама и в альбом. По нажатию приедет.
- Снимки, отмеченные «Не добавлять», всё равно считаются в пятистах.
- Рамка стопки белая в любой теме.
- Два события об одном дне нельзя слить, снимки переезжают по одному.
- На маленьком диске нельзя загрузить всё событие одной кнопкой.
- Снимки из вторых «Историй» может перенести только тот, кто их добавил. Если этого человека в группе уже нет, их не увидит никто. Событие при переносе теряется, если заводить события человеку нельзя.
