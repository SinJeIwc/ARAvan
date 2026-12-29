//! Runs the real program, one process per person.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

fn command(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_aravan-cli"));
    command
        .args(["--local", "--data-dir"])
        .arg(dir)
        .arg("--save-to")
        .arg(dir.join("saved"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

struct Terminal {
    process: Child,
    input: Option<ChildStdin>,
    lines: Receiver<String>,
}

impl Terminal {
    fn open(dir: &Path, args: &[&str]) -> Terminal {
        let mut process = command(dir, args).spawn().unwrap();
        let (send, lines) = channel();
        let output = BufReader::new(process.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                let _ = send.send(line);
            }
        });
        let input = process.stdin.take();
        Terminal {
            process,
            input,
            lines,
        }
    }

    fn enter(&mut self, line: &str) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
    }

    /// The first line that contains `text`.
    fn wait_for(&self, text: &str) -> String {
        let mut seen = vec![];
        while let Ok(line) = self.lines.recv_timeout(Duration::from_secs(15)) {
            if line.contains(text) {
                return line;
            }
            seen.push(line);
        }
        panic!("no «{text}» in {seen:#?}");
    }

    /// The 24 words, after `/phrase`.
    fn words(&self) -> String {
        loop {
            let line = self.lines.recv_timeout(Duration::from_secs(15)).unwrap();
            if line.split_whitespace().count() == 24 && line.is_ascii() {
                return line;
            }
        }
    }

    /// Asks again and again, because news from friends takes a while to come.
    fn asks_until(&mut self, question: &str, text: &str) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(15) {
            self.enter(question);
            let next = Duration::from_millis(300);
            while let Ok(line) = self.lines.recv_timeout(next) {
                if line.contains(text) {
                    return;
                }
            }
        }
        panic!("no «{text}» after {question}");
    }

    fn quit(mut self) {
        self.enter("/quit");
        assert!(self.process.wait().unwrap().success());
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.process.kill();
    }
}

fn run(dir: &Path, args: &[&str], input: &str) -> Output {
    let mut process = command(dir, args).spawn().unwrap();
    let mut stdin = process.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    process.wait_with_output().unwrap()
}

fn link(line: &str) -> String {
    let start = line.find("aravan://").unwrap();
    line[start..].trim().to_string()
}

#[test]
fn two_profiles_chat() {
    let (at_anya, at_borya) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut anya = Terminal::open(at_anya.path(), &["create", "Друзья", "--name", "Аня"]);
    let address = anya.wait_for("Адрес: ").replace("Адрес: ", "");
    anya.enter("/invite");
    let invite = link(&anya.wait_for("aravan://join/"));

    let args = ["--known", &address, "join", &invite, "--name", "Боря"];
    let mut borya = Terminal::open(at_borya.path(), &args);
    borya.wait_for("Ты в группе");
    borya.enter("привет");
    anya.wait_for("Боря: привет");
    anya.enter("и тебе");
    borya.wait_for("Аня: и тебе");
    borya.enter("/people");
    borya.wait_for("Аня, админ");
    borya.asks_until("/peers", "Аня: напрямую");
    borya.enter("/network");
    borya.wait_for("Проверить не вышло");
    borya.enter("/invite");
    borya.wait_for("Попроси админа");
    borya.enter("/find ТЕБ");
    borya.wait_for("Аня: и тебе");
    borya.enter("/find собака");
    borya.wait_for("Ничего не нашлось");
    borya.enter("секрет");
    anya.wait_for("Боря: секрет");
    borya.enter("/delete");
    anya.wait_for("Боря: сообщение удалено");
    borya.enter("/что-то");
    borya.wait_for("/quit");
    borya.quit();
    anya.quit();

    let again = Terminal::open(at_anya.path(), &["run"]);
    again.wait_for("Боря: привет");
    again.wait_for("Аня: и тебе");
    again.quit();
}

#[test]
fn admin_gives_a_role() {
    let (at_anya, at_borya) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut anya = Terminal::open(at_anya.path(), &["create", "Друзья", "--name", "Аня"]);
    let address = anya.wait_for("Адрес: ").replace("Адрес: ", "");
    anya.enter("/invite");
    let invite = link(&anya.wait_for("aravan://join/"));
    let args = ["--known", &address, "join", &invite, "--name", "Боря С"];
    let mut borya = Terminal::open(at_borya.path(), &args);
    borya.wait_for("Ты в группе");
    borya.enter("/roles");
    borya.wait_for("Админ: можно всё");
    borya.wait_for("Все друзья: только писать, говорить и слать файлы");
    borya.enter("/role Аня");
    borya.wait_for("только админ");

    anya.asks_until("/people", "Боря С");
    anya.enter("/role Гена админ");
    anya.wait_for("Такого человека нет");
    anya.enter("/role Боря С повар");
    anya.wait_for("Такой роли нет");
    anya.enter("/role Боря С админ");
    anya.wait_for("Готово");
    borya.asks_until("/people", "Боря С, админ");
    anya.enter("/role Боря С");
    anya.wait_for("Готово");
    borya.asks_until("/invite", "Попроси админа");
}

#[test]
fn files_go_between_friends() {
    let (at_anya, at_borya) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut anya = Terminal::open(at_anya.path(), &["create", "Друзья", "--name", "Аня"]);
    let address = anya.wait_for("Адрес: ").replace("Адрес: ", "");
    anya.enter("/invite");
    let invite = link(&anya.wait_for("aravan://join/"));
    let args = ["--known", &address, "join", &invite, "--name", "Боря"];
    let mut borya = Terminal::open(at_borya.path(), &args);
    borya.wait_for("Ты в группе");

    let (recipe, game) = (
        at_anya.path().join("мой рецепт.txt"),
        at_anya.path().join("игра.exe"),
    );
    std::fs::write(&recipe, "яйца и мука").unwrap();
    std::fs::write(&game, b"MZ and so on").unwrap();
    // Dragging a file into a terminal puts quotes around its name.
    anya.enter(&format!("/file \"{}\"", recipe.display()));
    borya.wait_for("[1] мой рецепт.txt, 20 Б");
    borya.enter("/save 1");
    let saved = borya.wait_for("Сохранено: ").replace("Сохранено: ", "");
    assert_eq!(
        std::fs::read_to_string(saved.trim()).unwrap(),
        "яйца и мука"
    );

    anya.enter(&format!("/file {}", game.display()));
    borya.wait_for("[2] игра.exe, 12 Б, это программа");
    borya.enter("/check 2");
    borya.wait_for("ещё не скачан");
    borya.enter("/save 2");
    borya.wait_for("Скачиваю");
    let saved = borya.wait_for("Сохранено: ").replace("Сохранено: ", "");
    assert_eq!(std::fs::read(saved.trim()).unwrap(), b"MZ and so on");
    borya.enter("/check 2");
    borya.wait_for("https://www.virustotal.com/gui/file/");
    borya.enter("/save 3");
    borya.wait_for("Такого файла нет");
    anya.enter("/file нет такого.txt");
    anya.wait_for("нет такого.txt");
    anya.enter("/block 2");
    anya.wait_for("Файл заблокирован");
    borya.wait_for("Админ заблокировал «игра.exe». Если ты его сохранил");
    borya.enter("/save 2");
    borya.wait_for("Админ заблокировал этот файл");
    borya.quit();
    anya.quit();
}

#[test]
fn friends_meet_in_a_voice_room() {
    let (at_anya, at_borya) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut anya = Terminal::open(at_anya.path(), &["create", "Друзья", "--name", "Аня"]);
    let address = anya.wait_for("Адрес: ").replace("Адрес: ", "");
    anya.enter("/join");
    anya.wait_for("Голосовых комнат пока нет");
    anya.enter("/room болталка");
    anya.wait_for("Комната «болталка» создана");
    anya.enter("/invite");
    let invite = link(&anya.wait_for("aravan://join/"));
    let args = ["--known", &address, "join", &invite, "--name", "Боря"];
    let mut borya = Terminal::open(at_borya.path(), &args);
    borya.wait_for("Ты в группе");

    // There is only one, so the name is not needed.
    borya.enter("/join");
    borya.wait_for("Ты в «болталка»");
    anya.wait_for("Боря теперь в «болталка»");
    anya.enter("/join нет такой");
    anya.wait_for("Такой комнаты нет");
    anya.enter("/join БОЛТ");
    anya.wait_for("Ты в «болталка»");
    borya.wait_for("Аня теперь в «болталка»");
    borya.enter("/mute");
    borya.wait_for("Тебя не слышно");
    anya.asks_until("/rooms", "болталка: Аня, Боря (без микрофона)");
    borya.enter("/deaf");
    borya.wait_for("Ты никого не слышишь");
    anya.asks_until("/rooms", "Боря (не слушает)");
    borya.enter("/deaf");
    borya.wait_for("Ты снова слышишь");
    borya.enter("/mute");
    borya.wait_for("Тебя снова слышно");
    anya.asks_until("/rooms", "болталка: Аня, Боря");

    anya.enter("/volume Боря 50");
    anya.wait_for("Громкость Боря: 50%");
    anya.enter("/volume Боря громко");
    anya.wait_for("Напиши имя и число");
    anya.enter("/sound");
    anya.wait_for("Микрофон: как в системе");
    anya.enter("/sound music");
    anya.wait_for("Чистый звук включён");
    anya.enter("/sound speakers 0");
    anya.wait_for("Готово");
    anya.enter("/sound mic 5");
    anya.wait_for("Такого микрофона нет");
    anya.enter("/sound volume 500");
    anya.wait_for("Громкость микрофона: 200%");
    anya.enter("/sound threshold 30");
    anya.wait_for("Порог: 30%");
    anya.enter("/sound threshold громко");
    anya.wait_for("Напиши число");
    anya.enter("/sound threshold 0");
    anya.wait_for("Порог: выключен");
    anya.enter("/sound");
    anya.wait_for("Громкость микрофона: 200%");

    // Nothing is really shown: that would be the screen of whoever runs this.
    anya.enter("/show");
    anya.wait_for("Напиши номер");
    anya.enter("/show 1000000");
    anya.wait_for("Такого экрана нет");
    anya.enter("/stop");
    anya.wait_for("Ты ничего не показываешь");
    borya.enter("/watch Аня");
    borya.wait_for("Аня ничего не показывает");
    borya.enter("/watch Кеша");
    borya.wait_for("Такого человека нет");

    borya.enter("/leave");
    borya.wait_for("Ты больше не в комнате");
    anya.wait_for("Боря больше не в «болталка»");
    borya.quit();
    anya.quit();
}

#[test]
fn person_comes_back_with_the_phrase() {
    let (at_anya, at_borya) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut anya = Terminal::open(at_anya.path(), &["create", "Друзья", "--name", "Аня"]);
    let address = anya.wait_for("Адрес: ").replace("Адрес: ", "");
    anya.enter("/invite");
    let invite = link(&anya.wait_for("aravan://join/"));
    let args = ["--known", &address, "join", &invite, "--name", "Боря"];
    let mut borya = Terminal::open(at_borya.path(), &args);
    borya.wait_for("Ты в группе");
    borya.enter("/phrase");
    let phrase = borya.words();
    borya.enter("/phrase done");
    borya.wait_for("Слова стёрты");
    borya.enter("/phrase");
    borya.wait_for("Слов здесь уже нет");
    borya.quit();

    anya.enter("/device");
    let device = link(&anya.wait_for("aravan://device/"));
    let new_home = tempfile::tempdir().unwrap();
    let args = ["--known", &address, "recover", &device];
    let mut borya = Terminal::open(new_home.path(), &args);
    borya.enter(&phrase);
    borya.wait_for("Ты в группе");
    borya.enter("я с нового компьютера");
    anya.wait_for("Боря: я с нового компьютера");
}

#[test]
fn person_sits_at_two_computers() {
    let (at_home, laptop) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut first = Terminal::open(at_home.path(), &["create", "Друзья", "--name", "Аня"]);
    let address = first.wait_for("Адрес: ").replace("Адрес: ", "");
    first.enter("/phrase");
    let phrase = first.words();
    first.enter("/computers");
    first.wait_for("этот компьютер");
    first.enter("/device");
    let device = link(&first.wait_for("aravan://device/"));
    let args = ["--known", &address, "recover", &device, "--keep"];
    let mut second = Terminal::open(laptop.path(), &args);
    second.enter(&phrase);
    second.wait_for("Ты в группе");
    second.enter("пишу из кафе");
    first.wait_for("пишу из кафе");
    first.enter("пишу из дома");
    second.wait_for("пишу из дома");
    second.asks_until("/computers", ", в сети");
}

#[test]
fn bad_link_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(
        dir.path(),
        &["join", "aravan://join/мусор", "--name", "Вася"],
        "",
    );
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("Ссылка"), "{error}");
    assert!(!error.contains("Error"), "{error}");
}

#[test]
fn run_without_a_group_says_what_to_do() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(dir.path(), &["run"], "");
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("create") && error.contains("join"),
        "{error}"
    );
}

/// Arguments stay in the history of the terminal.
#[test]
fn phrase_is_not_an_argument() {
    let dir = tempfile::tempdir().unwrap();
    let link = "aravan://device/AAAA";
    let output = run(dir.path(), &["recover", link, "abandon", "ability"], "");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("abandon"));
}

/// The thief of Borya's computer has let in Vasya, and Borya is not there to undo
/// it.
#[test]
fn admin_undoes_what_the_thief_of_a_friend_has_done() {
    let homes: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let create = ["create", "Друзья", "--name", "Аня"];
    let mut anya = Terminal::open(homes[0].path(), &create);
    let address = anya.wait_for("Адрес: ").replace("Адрес: ", "");
    anya.enter("/invite");
    let invite = link(&anya.wait_for("aravan://join/"));
    let args = ["--known", &address, "join", &invite, "--name", "Боря"];
    let mut stolen = Terminal::open(homes[1].path(), &args);
    let address = stolen.wait_for("Адрес: ").replace("Адрес: ", "");
    stolen.enter("привет");
    anya.wait_for("Боря: привет");
    anya.enter("/stolen Боря");
    anya.wait_for("От имени «Боря» группу никто не менял");

    anya.enter("/invite");
    let invite = link(&anya.wait_for("aravan://join/"));
    stolen.asks_until("/invites", "1. ");
    let args = ["--known", &address, "join", &invite, "--name", "Вася"];
    let vasya = Terminal::open(homes[2].path(), &args);
    vasya.wait_for("Ты в группе");
    anya.asks_until("/people", "Вася");
    anya.enter("/stolen Боря");
    anya.wait_for("1. ");
    anya.enter("/stolen Боря 2");
    anya.wait_for("Такого решения нет");
    stolen.enter("/stolen Аня 1");
    stolen.wait_for("Набери «да»");
    stolen.enter("да");
    stolen.wait_for("только админ");
    anya.enter("/stolen Боря 1");
    anya.wait_for("Отменю «новый человек в группе: Вася»");
    anya.enter("");
    anya.wait_for("Ничего не отменено");
    anya.enter("/stolen Боря 1");
    anya.wait_for("Набери «да»");
    anya.enter("подожди");
    anya.wait_for("Ничего не отменено");
    vasya.wait_for("Аня: подожди");
    anya.enter("/stolen Боря 1");
    anya.wait_for("Набери «да»");
    anya.enter("Да");
    anya.wait_for("больше не считается");
    anya.enter("/stolen Вася");
    anya.wait_for("Такого человека нет");
}

/// Somebody has made a link on the stolen computer of Anya.
#[test]
fn owner_of_a_stolen_computer_undoes_what_the_thief_has_done() {
    let homes: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let create = ["create", "Друзья", "--name", "Аня"];
    let mut stolen = Terminal::open(homes[0].path(), &create);
    let address = stolen.wait_for("Адрес: ").replace("Адрес: ", "");
    stolen.enter("/phrase done");
    stolen.wait_for("ещё не видел");
    stolen.enter("/phrase");
    stolen.wait_for("Запиши эти слова");
    let words = stolen.words();
    stolen.enter("/invite");
    let invite = link(&stolen.wait_for("aravan://join/"));
    let args = ["--known", &address, "join", &invite, "--name", "Боря"];
    let mut borya = Terminal::open(homes[1].path(), &args);
    let address = borya.wait_for("Адрес: ").replace("Адрес: ", "");
    stolen.enter("/invite");
    let bad = link(&stolen.wait_for("aravan://join/"));
    borya.asks_until("/invites", "1. ");
    stolen.quit();

    borya.enter("/device");
    let device = link(&borya.wait_for("aravan://device/"));
    let args = ["--known", &address, "recover", &device];
    let mut anya = Terminal::open(homes[2].path(), &args);
    anya.enter(&words);
    anya.wait_for("Ты в группе");
    anya.enter("/stolen");
    anya.wait_for("новый человек в группе: Боря");
    let last = anya.wait_for("новое приглашение");
    let number = last.trim().split('.').next().unwrap().to_string();
    let ask = format!("/stolen {number}");
    anya.enter(&ask);
    anya.wait_for("24 слова");
    let (first, second) = words.split_at(words.len() / 2);
    for wrong in [words.replacen(' ', " x", 1).as_str(), first, second] {
        anya.enter(wrong);
        anya.wait_for("Фраза не подходит");
    }
    anya.enter("");
    anya.wait_for("Ничего не отменено");
    anya.enter(&words);
    anya.wait_for("не отправлено");
    anya.enter(&ask);
    anya.wait_for("24 слова");
    // A command is not a phrase.
    anya.enter("/people");
    anya.wait_for("Аня, админ");
    anya.enter("привет");
    borya.wait_for("привет");
    anya.enter(&ask);
    anya.wait_for("24 слова");
    anya.enter(&words);
    anya.wait_for("больше не считается");
    anya.enter(&format!("/cancel {bad}"));
    anya.wait_for("Такого приглашения нет");
    borya.asks_until("/invites", "Открытых приглашений нет");
    // The greeting is the only thing that has come from there.
    let start = words.split(' ').next().unwrap();
    borya.enter(&format!("/find {start}"));
    borya.wait_for("Ничего не нашлось");
}

#[test]
fn invite_can_be_cancelled() {
    let (at_anya, at_borya) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut anya = Terminal::open(at_anya.path(), &["create", "Друзья", "--name", "Аня"]);
    let address = anya.wait_for("Адрес: ").replace("Адрес: ", "");
    anya.enter("/invites");
    anya.wait_for("Открытых приглашений нет");
    let mut invites = vec![];
    for _ in 0..3 {
        anya.enter("/invite");
        invites.push(link(&anya.wait_for("aravan://join/")));
    }
    anya.enter("/invites");
    anya.wait_for("3. ");
    anya.enter("/cancel 1");
    anya.wait_for("отменено");
    // The second one is the first now.
    anya.enter(&format!("/cancel {}", invites[2]));
    anya.wait_for("отменено");
    anya.enter("/cancel 2");
    anya.wait_for("Такого приглашения нет");
    anya.enter("/cancel aravan://join/мусор");
    anya.wait_for("Ссылка не подходит");

    let join = |invite: &str| {
        let args = ["--known", &address, "join", invite, "--name", "Боря"];
        let output = run(at_borya.path(), &args, "/quit\n");
        String::from_utf8_lossy(&output.stdout).to_string()
            + &String::from_utf8_lossy(&output.stderr)
    };
    for cancelled in [&invites[0], &invites[2]] {
        let answer = join(cancelled);
        assert!(answer.contains("отменили"), "{answer}");
    }
    let answer = join(&invites[1]);
    assert!(answer.contains("Ты в группе"), "{answer}");
}
