# ARAvan: выпуски и обновления — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Владелец ставит тег, GitHub собирает установщики для трёх систем и кладёт их в черновик выпуска, а у друзей программа сама говорит, что вышла новая версия, и ставит её по кнопке.

**Architecture:** Новый крейт `crates/updates` знает, что такое выпуск, проверяет его подпись, скачивает и подменяет программу на диске. Им пользуются двое: `apps/desktop` (ищет и ставит) и новая маленькая программа `apps/release` (делает ключ, подписывает, проверяет перед выпуском). Окно только показывает, что вышло, и передаёт выбор человека. Файлы для упаковки лежат в `pack/`, сборка — в `.github/workflows/release.yml`.

**Tech Stack:** ed25519-dalek, sha2, serde_json, semver, flate2, reqwest поверх rustls: всё это уже есть в сборке. Установщик для Windows делает Inno Setup, образ для macOS — `hdiutil`, для Linux — `dpkg-deb` и `appimagetool`.

**Spec:** [ТЗ](../specs/2026-12-08-aravan-design.md), 7.11 (сборка и обновления), 7.12 (проверка перед выпуском), 7.15 (код от друзей и обновления).

## Решения этого плана

- **Своё обновление вместо Velopack и cargo-packager.** Velopack не умеет проверять нашу подпись, а cargo-packager больше года не выпускал версий и ставит обновление запуском установщика. Нам нужно немного: скачать один файл, проверить подпись и подменить программу. Это несколько сотен строк, и их можно проверить тестами на любом компьютере.
- **Обновление подменяет саму программу, а не запускает установщик.** ARAvan — это один файл (на macOS одна папка). Работающую программу можно переименовать на всех трёх системах, поэтому новая встаёт на её место, а старая дорабатывает и убирается при следующем запуске. Если что-то сорвалось, старая возвращается на место.
- **Inno Setup вместо NSIS из ТЗ.** NSIS больше нет на обычных машинах GitHub (`windows-latest`), а Inno Setup есть, и ему нужен короткий файл вместо программы на своём языке. Человек видит то же самое: один `.exe`, который ставит программу без прав администратора.
- **Описание выпуска подписано целиком.** Это файл `aravan.update`: подпись и под ней версия, что нового и список файлов с размерами и SHA-256. Программа берёт только версию новее своей, поэтому старый подписанный выпуск ей не подсунуть.
- **Обновления включены только в сборках с GitHub.** Кто собрал программу сам, обновляет её сам. Пока в `crates/updates/keys.txt` нет ключа, программа вообще не ходит за новостями.
- **Ключей может быть несколько.** Тогда потерянный или украденный можно сменить: сначала выйдет версия, которая знает оба.
- **Пакет `.deb` себя не обновляет,** на это нужны права администратора. Окно говорит о новой версии и открывает страницу выпуска.
- **Сборка выпуска не берёт кэш** и не видит ключ. Ключ достаётся только последнему шагу, а тот живёт в окружении `release`, где владелец подтверждает его своей рукой.

## Global Constraints

- Протокол не меняется. Без `unsafe`. Новых библиотек, которых ещё нет в `Cargo.lock`, не добавлять.
- Из сети берётся только `https`. Описание не больше 64 КБ, файл не больше того, что написано в описании, и не больше 512 МБ.
- Ничего не запускается, пока не сошлись подпись, размер и SHA-256. Проверка повторяется перед самой подменой.
- Обновление никогда не бывает тихим: без нажатия человека ничего не скачивается и не ставится. Разговор и приём файлов оно не прерывает.
- Настоящий ключ создаёт только владелец. В тестах ключи одноразовые, в репозиторий и в вывод закрытый ключ не попадает.
- Действия GitHub закреплены по SHA, права у каждой работы самые узкие, `contents: write` только у последней.
- Строки окна — в `crates/ui/src/words.rs`. Коммиты заканчиваются строкой `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`. Ветка `feat/releases`.

## Review Focus

1. **Файл выпуска подменили, испортили или подсунули старый.** Отказ, на диске ничего не остаётся, программа работает дальше. Тесты: `only_our_releases_are_opened`, `older_release_is_not_news`, `changed_file_is_not_put_on`.
2. **Подмена сорвалась на середине** (нет прав, занято, диск кончился). На месте остаётся старая программа и запускается. Тест: `failed_swap_leaves_the_old_program`.
3. **Программа перезапускается по кругу.** После обновления она не пробует поставить его ещё раз. Тест: `what_is_put_on_is_not_put_on_again`.
4. **Интернета нет, GitHub не отвечает или связь пропала на середине.** Человека не беспокоим, пока он сам не нажал кнопку, а после нажатия говорим, что не вышло. Тесты: `silence_of_github_is_not_a_trouble`, `broken_download_is_offered_again`.
5. **Человек скачал новую версию, а сам в разговоре.** Программа не перезапускается сама. Перед перезапуском она предупреждает, что разговор прервётся. Тест: `call_is_not_torn_without_a_word`.

---

### Task 1: Что такое выпуск

**Files:** Create `crates/updates/{Cargo.toml,keys.txt,src/lib.rs,src/release.rs,src/keys.rs}`; Modify `Cargo.toml`.

**Interfaces — Produces:**
`Release { version: semver::Version, news: String, parts: Vec<Part> }`, `Part { target: String, file: String, size: u64, sha256: String }`;
`seal(&Release, &SigningKey) -> Vec<u8>`; `unseal(&[u8], &[VerifyingKey]) -> Result<Release, Refusal>`; `Release::part(&self, target: &str) -> Option<&Part>`; `Part::of(target, file_name, bytes) -> Part`; `Part::fits(&self, bytes: &[u8]) -> bool`; `target() -> &'static str` (`windows-x86_64`, `macos`, `linux-x86_64`); `keys::ours() -> Vec<VerifyingKey>`, `keys::parse(&str) -> Vec<VerifyingKey>`.

- [ ] Тест `only_our_releases_are_opened`: чужой ключ, изменённый байт в любом месте, обрезанный файл, файл больше 64 КБ, пустой список ключей — везде отказ; свой открывается и равен исходному.
- [ ] Тест `names_of_files_stay_in_their_folder`: `../a`, `a/b`, `C:a`, пустое имя, `.` — отказ, хотя подпись верна.
- [ ] Тест `keys_are_read_line_by_line`: пустые строки и строки с `#` пропускаются, мусор — ошибка сборки теста `our_keys_can_be_read`.
- [ ] Реализация. Формат: строка с подписью в hex, перевод строки, JSON. Подписываются байты `aravan update\n` и JSON. `verify_strict`.
- [ ] Коммит `feat(desktop): describe and sign a release`.

### Task 2: Подмена программы

**Files:** Create `crates/updates/src/{home.rs,shelf.rs}`.

**Interfaces — Produces:** `enum Home { Alone(PathBuf), Kept }` (`Kept` — программу ставил кто-то другой: пакет, `cargo`), `Home::find() -> Home`; `home::swap(place: &Path, new: &Path) -> io::Result<()>`; `home::tidy(place: &Path)`; `Shelf::new(PathBuf)`, `Shelf::keep(&self, sealed: &[u8], part: &Part, bytes: &[u8]) -> io::Result<()>`, `Shelf::take(&self, keys, running: &Version) -> Option<Ready>`, `Shelf::clear()`; `Ready { release: Release, .. }`, `Ready::put_on(&self, place: &Path) -> io::Result<()>`.

- [ ] Тесты во временной папке: `new_program_takes_the_place_of_the_old` (файл заменён, старый лежит как `*.old`, `tidy` его убирает), `failed_swap_leaves_the_old_program`, `running_program_can_be_replaced` (копия настоящего `.exe` запущена и заменена), `changed_file_is_not_put_on` (байт на полке изменён после скачивания), `what_is_put_on_is_not_put_on_again` (версия на полке не новее нынешней — полка пустеет), `bundle_is_replaced_whole` (только macOS), `appimage_of_another_program_is_not_ours` (`APPIMAGE` есть, но программа запущена не из него).
- [ ] Реализация. Новый файл пишется рядом со старым, чтобы переименование было на одном диске: `X.new`, потом `X → X.old`, `X.new → X`; если второе не вышло, первое отменяется.
- [ ] Коммит `feat(desktop): replace the program with a new one`.

### Task 3: Скачивание

**Files:** Create `crates/updates/src/shop.rs` (feature `net`).

**Interfaces — Produces:** `Shop::github() -> Option<Shop>` (нет ключей или сборка не с GitHub — `None`), `Shop::at(url, keys)` для тестов, `Shop::look(&self, running: &Version) -> Result<Option<Found>, Trouble>`, `Found { release, sealed }`, `Shop::fetch(&self, &Found, target, heard: impl Fn(u64)) -> Result<Vec<u8>, Trouble>`.

- [ ] Тесты с сервером на `127.0.0.1`: `news_is_found_and_fetched`, `older_release_is_not_news`, `endless_answer_is_cut_off` (сервер шлёт больше обещанного), `broken_download_is_a_trouble`, `redirect_to_plain_http_is_refused`.
- [ ] Реализация. Описание: `https://github.com/SinJeIwc/ARAvan/releases/latest/download/aravan.update`, файлы: `…/releases/download/vX/ИМЯ`. `https_only`, 15 с на соединение, 60 с тишины. Представляется как `ARAvan`, больше ничего о человеке не говорит.
- [ ] Коммит `feat(desktop): fetch a release from github`.

### Task 4: Программа для выпуска

**Files:** Create `apps/release/{Cargo.toml,src/main.rs,src/changes.rs,src/licences.rs}`, `CHANGELOG.md`; Modify `justfile`.

**Interfaces — Produces:** команды `aravan-release key FILE`, `check TAG`, `news VERSION`, `seal DIR VERSION`, `licences OUT`.

- [ ] Тесты: `new_key_signs_what_the_program_opens` (ключ → `seal` → `unseal`), `key_is_never_overwritten`, `news_of_a_version_are_found` (раздел `## 0.2.0` из `CHANGELOG.md` до следующего), `version_without_news_is_not_released`, `tag_and_program_have_one_version`, `key_that_the_program_does_not_know_is_refused`.
- [ ] Закрытый ключ `seal` берёт из `ARAVAN_RELEASE_KEY`. `key` пишет его в файл вне репозитория, а открытый дописывает в `crates/updates/keys.txt`.
- [ ] `just release-key`, `just release-check`.
- [ ] Коммит `feat: prepare and sign releases with one tool`.

### Task 5: Программа находит и ставит

**Files:** Create `apps/desktop/src/engine/renewal.rs`; Modify `apps/desktop/src/{main.rs,args.rs,autostart.rs,single.rs,program.rs,engine/mod.rs}`, `crates/ui/src/link.rs`.

**Interfaces — Produces:** `Command::{FetchNews, Restart, ReleasePage}`, `Update::News(News)`, `News { version, about, step }`, `Step::{ByHand, Offered, Coming(u8), Ready}`, `Errand::Restart`; скрытый ключ запуска `--after-update`.

- [ ] Тесты: `silence_of_github_is_not_a_trouble`, `nothing_is_fetched_without_asking`, `broken_download_is_offered_again`, `fetched_version_waits_for_a_restart`, `next_start_puts_it_on`, `whoever_waits_gets_the_door`.
- [ ] Первый взгляд через полминуты после запуска, потом раз в шесть часов. По кнопке «Скачать» новая версия ложится на полку. Дальше либо кнопка «Перезапустить» (подменить, закрыться, запуститься снова), либо `main` поставит её при следующем запуске, до того как откроет историю.
- [ ] Автозапуск у AppImage указывает на сам файл `.AppImage`, а не внутрь него.
- [ ] Коммит `feat(desktop): find and put on new versions`.

### Task 6: Окно

**Files:** Create `crates/ui/src/news.rs`; Modify `crates/ui/src/{window.rs,words.rs,household/links.rs}`, `crates/ui/examples/look`.

- [ ] Тесты: `news_waits_in_the_bar` (кнопка «Вышла версия 0.2.0» есть и на первом экране, и в группе), `person_decides` (сначала «Скачать», потом «Перезапустить»), `call_is_not_torn_without_a_word`, `progress_is_seen`, `where_it_cannot_renew_itself_it_opens_the_page`.
- [ ] Кнопка в верхней полосе, по ней диалог: что нового, «Скачать» и «Потом». Когда скачано, в полосе «Перезапустить». Внизу вкладки «Связь» — версия программы.
- [ ] Снимки в тёмном и светлом виде.
- [ ] Коммит `feat(ui): tell about a new version`.

### Task 7: Упаковка и сборка

**Files:** Create `pack/{windows/aravan.iss,macos/bundle.sh,macos/Info.plist,linux/deb.sh,linux/appimage.sh,linux/aravan.desktop}`, `.github/workflows/release.yml`, `.cargo/config.toml`; Modify `Cargo.toml`.

- [ ] Windows: библиотека C внутри программы (`+crt-static`), иначе на чистом компьютере нет `VCRUNTIME140.dll`. Проверка: `dumpbin /dependents`.
- [ ] Сборка: теги `v*` и запуск руками. Работы `check` → `build` (три системы) → `release` (только для тега, окружение `release`, черновик).
- [ ] Коммит `ci: build installers and a draft release`.

### Task 8: Документация и общая проверка

**Files:** Create `docs/guides/{install.md,release.md}`, `docs/architecture/updates.md`; Modify `README.md`, `docs/README.md`, `docs/architecture/{README,apps}.md`, `docs/how-it-works.md`, `docs/guides/window.md`, `CONTRIBUTING.md`.

- [ ] «Как поставить» (SmartScreen, Smart App Control, Gatekeeper, AppImage), «Как выпустить версию» (ключ, окружение, тег, ручной список проверок, замер памяти, что делать, если ключ потерян или выпуск плохой).
- [ ] `just check`, проверка вживую: программа обновляет сама себя с сервера на этом же компьютере.
- [ ] Коммит `docs: explain how to install and release`.
