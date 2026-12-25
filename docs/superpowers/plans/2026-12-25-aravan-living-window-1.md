# ARAvan: живое окно, этап 1 — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** За окном программы настоящий пейзаж с караваном, а вид окна каждый настраивает под себя: место, время суток, погоду, лист, цвет, размеры и сколько всего двигается.

**Architecture:** Пейзаж состоит из двух частей. Одна считает, где земля и какого она цвета, и ничего не знает об окне, поэтому проверяется обычными тестами. Вторая рисует это фигурами GPUI в отдельном виде, который перерисовывает только себя. Настройки лежат в одной структуре `Taste`; окно меняет её сразу, а программа записывает на диск.

**Tech Stack:** GPUI 0.3 через `gpui-kit` 1.1.0, `jiff` для часов, `serde` для файла с настройками (уже есть в дереве зависимостей).

**Spec:** [2026-12-25-aravan-living-window-design.md](../specs/2026-12-25-aravan-living-window-design.md). Макет, с которого переносим: `docs/design/mockup/window/{scene,app}.js`.

## Решения этого плана, которых нет в дизайне

- **Числа берём из макета.** Высоты слоёв, цвета неба, скорость камеры и формы земли в `scene.js` уже подобраны глазами. В Rust переносятся они же, а не новые.
- **Старая тема превращается в настройки.** Если файла `look.json` нет, а файл `theme` есть, один раз переводим: «Сияние» — обычный вид, «День» — светлый лист и день, «Полночь» — ночь без движения, «Камин» — вечер в барханах с искрами, «Как в системе» — лист как в системе. Старый файл не трогаем.
- **Ползунок плотности листа начинается с 70, а не с 55.** Ниже текст на ярком небе перестаёт читаться, и тест это подтверждает.
- **Верблюд пока подпрыгивает от сообщения.** Голос и «печатает» появятся в этапах 2 и 3.
- **Пока человек не выбрал цвет, попону красим в один из восьми цветов макета** по номеру участника, у всех друзей одинаково.

## Global Constraints

- «В фоне до 60 МБ памяти, в простое почти 0% процессора»; окно открывается быстрее секунды.
- Окно перед глазами, где никто ничего не делает: не больше 5% одного ядра. Окно с движением «Без него» стоит столько же, сколько пустое окно GPUI.
- Пейзаж не чаще 30 кадров в секунду на любом мониторе, без фокуса останавливается через 5 секунд.
- Контраст текста на листе и на пейзаже: основной 7, приглушённый 4,5, едва заметный 3, на кнопке главного цвета 4,5. Для любого места, часа, листа и цвета.
- В коде экранов нет `rgb`, `rgba` и `hsla`; цвета лежат в `crates/ui/src/look` и `crates/ui/src/scene`.
- Настройки с диска могут быть испорчены или из будущей версии. Непонятное поле берётся по умолчанию, остальные сохраняются.
- Строки экранов на русском, в `crates/ui/src/words.rs`.
- `#![forbid(unsafe_code)]`, `gpui-kit = "=1.1.0"`.
- Ветка `feat/window-look`. Каждый коммит заканчивается строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.

## Review Focus

1. **Ползунки двигают быстро и туда-обратно.** На диск уходит последнее значение, а не сотня промежуточных. Тест: `dragging_a_slider_writes_once` (задача 5).
2. **Файл настроек испорчен или в нём число вне границ.** Программа открывается, вид обычный или прижат к границе. Тест: `damaged_taste_is_repaired` (задача 5).
3. **Своя картинка почти белая, полосатая или весит сто мегабайт.** Текст читается, программа не падает. Тест: `any_picture_keeps_the_text_readable` (задача 8).
4. **Окно сжали до 720×480 или развернули на 4K.** Верблюды стоят на земле, список друзей не налезает на дорогу. Тест: `caravan_stays_on_the_road` (задача 4).
5. **Канал переключают десять раз подряд, пока камера едет.** Она не дёргается и приезжает к последнему. Тест: `hurried_travel_ends_at_the_last_place` (задача 1).

---

## Файлы

```
crates/ui/src/scene/mod.rs       # Scene: где мы, который час, куда едем
crates/ui/src/scene/place.rs     # места и формы земли
crates/ui/src/scene/hour.rs      # небо, солнце и свет по часам
crates/ui/src/scene/paint.rs     # рисует Scene фигурами GPUI
crates/ui/src/scene/weather.rs   # снег, дождь, светлячки, лепестки, искры
crates/ui/src/scene/camel.rs     # верблюд и караван
crates/ui/src/scene/view.rs      # Landscape: вид, который сам себя перерисовывает
crates/ui/src/look/taste.rs      # Taste: всё, что настраивает человек
crates/ui/src/look/dress.rs      # из места, часа и Taste собирает тему
crates/ui/src/tune/mod.rs        # панель «Вид»
crates/ui/src/tune/controls.rs   # переключатель, ползунок, ряд картинок
crates/ui/src/motion.rs          # пружина и правило «сколько двигать»
apps/desktop/src/taste.rs        # look.json вместо theme
docs/architecture/window.md      # как окно устроено
```

Уходят `look/light.rs`, `look/scheme.rs`, `look/preview.rs`, `group/themes.rs`, `apps/desktop/src/theme.rs` и `assets/light`.

---

### Task 1: Земля и небо в числах

**Files:** Create: `crates/ui/src/scene/{mod,place,hour}.rs`

**Interfaces:**
- `enum Place { Dunes, Peaks, Forest, Sea, Steppe }`, `Place::ALL`, `Place::of(&ChannelId) -> Place` (первый байт по модулю 5, как у `Light::of`), `Place::weather(self) -> Weather`.
- `enum Weather { Clear, Snow, Rain, Fireflies, Petals, Embers }`. Барханы и море ясные, в горах снег, в лесу светлячки, в степи лепестки.
- `enum Hour { Morning, Day, Evening, Night }`, `Hour::at(hour: i8) -> Hour`: ночь до 5 и с 22, утро до 11, день до 17, вечер.
- `struct Scene`, `Scene::new(Place, Hour)`, `go(&mut self, Place)`, `turn_to(&mut self, Hour)`, `advance(&mut self, seconds: f32)`, `is_travelling(&self) -> bool`, `place(&self) -> Place`.
- `Scene::ground(&self, layer: usize, x: f32) -> f32`: высота земли от верха окна, доля его высоты; `x` тоже в высотах окна. `Scene::colour(&self, layer: usize) -> Hsla`, `Scene::sky(&self) -> [Hsla; 4]`, `Scene::accent(&self) -> Hsla`.

- [ ] **Step 1: Падающие тесты:** `everyone_sees_the_same_place`; `hours_cover_the_whole_day` (4→ночь, 5→утро, 11→день, 17→вечер, 22→ночь); `ground_never_leaves_the_window` (все места, слои и 2000 точек дороги: от 0,3 до 1,0); `ground_has_no_steps` (соседние точки через 0,002 отличаются меньше чем на 0,02); `hurried_travel_ends_at_the_last_place` (десять `go` через 0,1 с, потом 2 с: место последнее, а между кадрами по 1/30 с земля ни разу не сдвинулась больше чем на 0,08).
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features scene` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** по `scene.js`: `noise`, `dune`, `peaks`, `hill`, `flat`, `PLACES`, `HOURS`, `BASE`, `DEPTH`, `ground`.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): places along the road`

---

### Task 2: Пейзаж за окном

**Files:** Create: `crates/ui/src/scene/{paint,view}.rs`; Modify: `window.rs`, `group/mod.rs`

**Interfaces:**
- `struct Landscape` с `Render`; `Landscape::new(cx) -> Self`, `show(&mut self, Place, Hour, cx)`, `pace(&mut self, Motion, cx)`, `frames(&self) -> u64` (сколько раз нарисован, для тестов).
- `enum Motion { All, Calm, Still }` в `motion.rs`; `Motion::allowed(self, cx: &App) -> Motion` отдаёт `Still`, если система просит не двигать.

- [ ] **Step 1: Падающие тесты** с поддельными часами GPUI: `landscape_draws_at_most_thirty_times_a_second` (за 2 с от 50 до 60 кадров); `landscape_rests_when_nobody_looks` (через 5 с без фокуса число кадров больше не растёт, с фокусом растёт снова); `still_landscape_is_drawn_once`; `landscape_does_not_redraw_the_messages` (счётчик отрисовок переписки не меняется за 2 с).
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features landscape` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Небо — три полосы `linear_gradient`, солнце — `paint_drop_shadows`, слои — `paint_path` с шагом 6 точек, звёзды — `paint_quad`. Часы пейзажа — таймер на 33 мс, а не `request_animation_frame`: на мониторе 240 Гц тот стоит впятеро дороже.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Измерить** программу в release: перед глазами, без фокуса, «Без него». Записать в `docs/measurements.md`. Expected: пределы из Global Constraints. Если не выходит, сначала искать, кто будит окно, и только потом упрощать рисунок.
- [ ] **Step 6: Выбрать реализацию GPUI.** Тот же замер с `gpui-kit = { default-features = false, features = ["gpui-fast", "component", "assets", "x11"] }`, плюс закрытое окно и все тесты `aravan-ui` и `aravan-desktop`. Переходим, если тесты зелёные, закрытое окно укладывается в 60 МБ и открытое в простое стоит меньше. Решение и числа — в `docs/measurements.md`, причина — в описании PR.
- [ ] **Step 7: Commit** `feat(ui): a landscape behind the window`, а смену реализации, если она нужна, отдельно: `perf(ui): let the window sleep when nothing moves`

---

### Task 3: Что растёт на земле и что падает с неба

**Files:** Create: `crates/ui/src/scene/weather.rs`; Modify: `scene/paint.rs`

**Interfaces:**
- `struct Fall`, `Fall::new(Weather)`, `advance(&mut self, seconds: f32)`, `bits(&self) -> impl Iterator<Item = Bit>`; `Bit` — место, размер и цвет одной частицы.
- Украшения мест: тени барханов и пальмы, снег на вершинах и ёлки, лес, блики и парус, юрты с дымом.

- [ ] **Step 1: Падающие тесты:** `weather_never_runs_out` (после 10 минут частиц столько же, все в пределах окна с запасом 0,05); `weather_has_a_limit` (не больше 170 при любом окне); `every_place_can_be_painted` (все места × часы × погоды рисуются в окне 720×480 и 3840×2160 без паники).
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features scene` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** по `deco`, `stand` и `fall`.
- [ ] **Step 4: Run** та же команда — Expected: PASS. Снять картинки пяти мест через `driver` и сравнить с макетом глазами.
- [ ] **Step 5: Commit** `feat(ui): trees, yurts and weather`

---

### Task 4: Караван

**Files:** Create: `crates/ui/src/scene/camel.rs`; Modify: `scene/view.rs`, `group/{mod,sidebar}.rs`

**Interfaces:**
- `struct Walker { id: UserId, rug: Hsla }`; `Landscape::walk(&mut self, Vec<Walker>, cx)`, `Landscape::hop(&mut self, UserId, cx)`, `Landscape::road(&mut self, Bounds<Pixels>, cx)` — где под списком друзей есть место.
- `rug(user: UserId) -> Hsla`.

- [ ] **Step 1: Падающие тесты:** `everyone_online_walks` (двое в сети — два верблюда, один вышел — один); `caravan_stays_on_the_road` (от 1 до 10 верблюдов в дороге шириной 180 и 400 точек: не выходят за края, стоят на земле с точностью до 4 точек); `friend_who_writes_hops`; `everyone_sees_the_same_rug`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features caravan` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать** по `camel` и `walk`. Новый друг догоняет караван справа, ушедший отстаёт.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): friends travel as a caravan`

---

### Task 4а: Живой логотип

Владелец попросил, чтобы логотип с именем в окне постоянно немного жил.

**Files:** Create: `crates/ui/src/scene/badge.rs`; Modify: `window.rs`, `welcome.rs`

**Interfaces:**
- `struct Badge` с `Render`: верблюд из второго логотипа и слово ARAvan. Верблюд неспешно шагает, раз в несколько секунд моргает или жуёт, а по буквам изредка проходит свет цвета неба за окном. `Badge::pace(&mut self, Motion, cx)`.
- Отдельный вид, как пейзаж: перерисовывает только себя, отдыхает вместе с ним.

- [ ] **Step 1: Падающие тесты:** `badge_moves_by_itself` (кадры идут, счётчик переписки стоит); `badge_rests_with_the_window`; `still_badge_stands`; `badge_is_read_as_a_name` (для чтеца экрана это «ARAvan»).
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features badge` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Стоит слева вверху окна и крупно на первом экране.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): the logo is alive`

---

### Task 5: Настройки, которые помнятся

**Files:** Create: `crates/ui/src/look/taste.rs`, `apps/desktop/src/taste.rs`; Modify: `link.rs`, `engine.rs`, `program.rs`, `main.rs`; Delete: `apps/desktop/src/theme.rs`

**Interfaces:**
- `struct Taste { place: Option<Place>, picture: bool, hour: Option<Hour>, weather: Option<Weather>, sheet: Sheet, glass: u8, accent: Option<u32>, radius: u8, text: u8, talk: Talk, motion: Motion }`; `None` значит «как у канала» или «по часам». `enum Sheet { Dark, Light, System }`, `enum Talk { Roomy, Dense, Bubbles }`.
- Границы: `glass` 70–100, `radius` 0–24, `text` 13–18. По умолчанию 100, 14, 15, лист тёмный, `Roomy`, `All`.
- `Taste::from_json(&str) -> Taste` (не падает никогда), `to_json(&self) -> String`, `Taste::from_theme(name: &str) -> Taste`; `taste(cx: &App) -> &Taste`, `change(cx: &mut App, impl FnOnce(&mut Taste))`.
- `Command::Theme(Scheme)` становится `Command::Taste(Taste)`. `apps/desktop/src/taste.rs`: `read(folder) -> Taste`, `write(folder, &Taste) -> io::Result<()>` через временный файл и переименование.

- [ ] **Step 1: Падающие тесты:** `damaged_taste_is_repaired` (мусор, пустой файл, `"glass": 5` → 70, `"place": "moon"` → по каналу, а соседние поля целы); `taste_survives_a_restart`; `old_theme_becomes_a_taste` (все пять имён); `dragging_a_slider_writes_once` (сто изменений за полсекунды — одна запись, последняя); `closing_the_window_keeps_the_last_change`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui -p aravan-desktop --all-features taste` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.**
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): remember how a person likes the window`

---

### Task 6: Лист, воздух и цвета

**Files:** Create: `crates/ui/src/look/dress.rs`; Modify: `look/mod.rs`, `window.rs`, `group/*.rs`, `welcome.rs`, `assets/themes`; Delete: `look/{light,scheme}.rs`, `assets/light`

**Interfaces:**
- `dress(taste: &Taste, scene: &Scene, cx: &mut App)` собирает тему: лист из тёмного `#15101f` с 6% ближней земли или светлого `#fbf8f3` с 10% дымки, главный цвет с неба или свой.
- `air(cx: &App) -> Air` — цвета того, что лежит прямо на пейзаже; `veil(scene: &Scene) -> [f32; 2]` — насколько затемнить пейзаж под каналами и под заголовком.
- `legible(colour: Hsla, on: Hsla, least: f32) -> Hsla` сдвигает яркость, пока контраст не станет достаточным.

- [ ] **Step 1: Падающие тесты:** `text_is_readable_everywhere` (места × часы × листы × плотности 70 и 100, пределы из Global Constraints, и на листе, и в воздухе); `any_accent_is_legible` (чёрный, белый, `#ffff00`, `#0000ff` на обоих листах); `system_sheet_follows_the_system`; `long_words_do_not_widen_the_window` остаётся зелёным.
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Каналы, друзья и имя лежат в воздухе, переписка на одном листе. Рамок у колонок нет.
- [ ] **Step 4: Run** та же команда — Expected: PASS. Картинка через `driver` рядом с макетом.
- [ ] **Step 5: Commit** `feat(ui): one sheet over the landscape`

---

### Task 7: Панель «Вид»

**Files:** Create: `crates/ui/src/tune/{mod,controls}.rs`; Modify: `words.rs`, `group/{mod,sidebar}.rs`; Delete: `group/themes.rs`, `look/preview.rs`

**Interfaces:**
- `struct Tune` с `Render`, открывается справа шестерёнкой рядом с именем, закрывается ей же и клавишей Esc. Вкладки «Моё окно» и «Движение».
- `segments(id, items, chosen, on_pick)`, `slider(id, label, range, value, on_change)`, `Vista { place, hour }` — маленький живой пейзаж на кнопке места.

- [ ] **Step 1: Падающие тесты:** `every_setting_changes_the_window_at_once` (каждая кнопка панели меняет `taste` и шлёт `Command::Taste`); `panel_closes_with_escape`; `panel_works_from_the_keyboard` (Tab обходит все элементы, стрелки двигают ползунок и переключатель); `panel_leaves_room_for_the_chat` (720×480: панель ложится поверх, а не сжимает переписку до нуля).
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features tune` — Expected: ошибка компиляции.
- [ ] **Step 2а: Свои темы.** `Command::SaveLook(Taste)` и `Command::OpenLook` спрашивают файл `*.aravan-look`, `Update::Look(Taste)` возвращает прочитанное. Внутри тот же JSON, что в `look.json`, с именем; чужой файл проходит через `Taste::from_json`, поэтому испорченный или слишком новый не ломает окно. Тест: `look_of_a_friend_is_worn` (в том числе файл с мусором и файл на сто мегабайт).
- [ ] **Step 3: Реализовать.** Слова из макета: «Место за окном», «Который там час», «Погода», «Лист», «Главный цвет», «Сообщения», «Сколько движения».
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): make the window your own`

---

### Task 8: Своя картинка вместо пейзажа

**Files:** Modify: `scene/view.rs`, `tune/mod.rs`, `link.rs`, `apps/desktop/src/{engine,taste}.rs`

**Interfaces:**
- `prepare_view(file: &[u8]) -> Result<Vec<u8>, NotAPicture>`: не больше 2560 точек по длинной стороне, JPEG, те же пределы на вход, что у `face::prepare`.
- `Command::Picture(Option<Vec<u8>>)`, `Update::Picture(Arc<[u8]>)`; файл `background.jpg` рядом с `look.json`.

- [ ] **Step 1: Падающие тесты:** `any_picture_keeps_the_text_readable` (белая, чёрная, в чёрно-белую полоску: `veil` подбирается по самым ярким местам); `huge_or_broken_picture_is_refused` (заголовок на 100000×100000, обрезанный файл); `picture_survives_a_restart`; `missing_picture_falls_back_to_the_landscape`.
- [ ] **Step 2: Run** `cargo test -p aravan-ui -p aravan-desktop --all-features picture` — Expected: ошибка компиляции.
- [ ] **Step 3: Реализовать.** Картинку видит только сам человек, друзьям она не уходит.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): a picture of your own behind the window`

---

### Task 9: Движение в переписке

**Files:** Modify: `motion.rs`, `group/{sidebar,messages,feed,composer}.rs`

**Interfaces:**
- `spring(stiffness: f32, damping: f32) -> SpringConfig` для GPUI `with_spring`; значения из макета: полоска канала 320/25, всплывание 260/12, переключатель 340/26.
- `appears(element, id, Motion) -> AnyElement`.

- [ ] **Step 1: Падающие тесты:** `only_new_messages_arrive_with_a_sweep` (загруженная страница и подгруженная старина стоят на месте, пришедшее при нас движется); `nothing_moves_when_asked_not_to` (`Still`: после любого события один кадр); `channel_mark_slides_to_the_chosen_channel` (в конце стоит ровно под ним, даже если переключить на полпути).
- [ ] **Step 2: Run** `cargo test -p aravan-ui --all-features` — Expected: FAIL в новых тестах.
- [ ] **Step 3: Реализовать:** полоска канала, счётчик непрочитанного, приход и удаление сообщения, отправка, нажатие кнопок.
- [ ] **Step 4: Run** та же команда — Expected: PASS.
- [ ] **Step 5: Commit** `feat(ui): the chat moves when something happens`

---

### Task 10: Описание и проверка целиком

**Files:** Create: `docs/architecture/window.md`, `docs/guides/window.md`; Modify: `README.md`, `docs/README.md`, `docs/design/README.md`, `docs/architecture/{README,apps}.md`, `AGENTS.md` (Layout), `justfile` (`just run`)

- [ ] **Step 1:** Описать, как окно устроено и как его настроить, словами, как другу. Сюда же входит задача 8 прошлого плана окна.
- [ ] **Step 2:** Повторить замер из задачи 2 с полной программой: перед глазами, без фокуса, «Без него», закрытое окно. Expected: пределы из Global Constraints.
- [ ] **Step 3: Run** `just check` — Expected: всё проходит.
- [ ] **Step 4: Commit** `docs: how the window works`

Дальше общий обзор всей ветки свежим взглядом и один проход исправлений.
