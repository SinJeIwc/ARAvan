//! The chat itself: reads lines, prints what friends write.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use aravan_core::files::{Attached, Choice, FileState};
use aravan_core::identity::IdentityError;
use aravan_core::room::Seated;
use aravan_core::screen::Source;
use aravan_core::view::{Decision, Message, clean, short_id};
use aravan_core::{Core, CoreError, CoreEvent};
use aravan_protocol::{BlobHash, ChannelId, ChannelKind, DeviceId, EventId, Ticket, UserId};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

use crate::roles::role_of;
use crate::screen::Cinema;
use crate::text;

const HELP: &str = "\
Просто пиши, и сообщение уйдёт всем. А ещё есть команды:
  /invite  ссылка для нового друга, на одного человека
  /invites приглашения, по которым ещё никто не вошёл
  /cancel  отменить приглашение: /cancel 2 или /cancel и сама ссылка
  /find    найти сообщения: /find собака
  /delete  удалить своё последнее сообщение у всех
  /file    отправить файл: /file и путь к нему, можно просто перетащить его сюда
  /save    скачать файл и сохранить: /save 1, номера стоят перед файлами
  /check   что о файле говорит VirusTotal: /check 1
  /block   удалить файл у всех и больше не пускать: /block 1
  /join    зайти в голосовую комнату: /join или /join и её название
  /leave   выйти из неё
  /rooms   кто где сидит, а /room болталка создаст новую комнату
  /mute    выключить и включить микрофон
  /deaf    никого не слышать и снова слышать
  /volume  сделать друга громче или тише: /volume Боря 50
  /sound   выбрать микрофон и колонки, сделать микрофон громче или тише
  /screens какие экраны и окна можно показать
  /show    показать: /show 1, а с текстом чётче: /show 1 text
           со звуком компьютера: /show 1 sound
  /stop    перестать показывать
  /watch   смотреть экран друга: /watch Боря, а просто /watch закончит
  /device  ссылка, чтобы войти на своём новом компьютере
  /computers твои компьютеры
  /phrase  твои 24 слова, а /phrase done сотрёт их отсюда, когда запишешь
  /stolen  что решали с других твоих компьютеров, если какой-то украли
           а если украли у друга, админ наберёт /stolen Боря
  /people  кто в группе
  /roles   какие есть роли и что они разрешают
  /role    дать другу роль: /role Боря админ, а просто /role Боря её заберёт
  /peers   кто сейчас на связи и как
  /network как этот компьютер видно из интернета
  /quit    выйти";

const ENTER_WORDS: &str = "Введи свои 24 слова в одну строку. Если передумал, просто нажми Enter.";
const SAY_YES: &str = "Набери «да», если уверен. Если передумал, просто нажми Enter.";

const DISOWNED: &str =
    "Готово. Всё, что тот компьютер написал начиная с этого, больше не считается.";

/// How many messages to look through for news and to show at the start.
const RECENT: usize = 50;
const AT_START: usize = 20;

/// Lines from the keyboard. They are read on their own thread, because a read
/// that waits for a person cannot be cancelled.
pub struct Input(mpsc::UnboundedReceiver<String>);

impl Input {
    pub fn new() -> Input {
        let (send, lines) = mpsc::unbounded_channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    return;
                }
            }
        });
        Input(lines)
    }

    /// `None` when there will be no more.
    pub async fn line(&mut self) -> Option<String> {
        self.0.recv().await
    }
}

pub struct Chat<'a> {
    pub core: &'a Core,
    channel: ChannelId,
    shown: HashMap<EventId, Option<String>>,
    /// Those that are on the screen. People see numbers from one.
    files: Vec<Attached>,
    downloads: PathBuf,
    /// Are saved when they come.
    asked: HashSet<BlobHash>,
    /// What the person has read about friends. Their computers go on calling,
    /// and it is the same at every call.
    warned: HashSet<String>,
    pub muted: bool,
    pub deaf: bool,
    /// Friends in the voice rooms, as the person has seen them last.
    pub seats: BTreeMap<UserId, Seated>,
    /// What can be shown. People see numbers from one.
    pub sources: Vec<Source>,
    /// Friends who watch our screen.
    pub viewers: BTreeSet<UserId>,
    pub cinema: Option<Cinema>,
    /// The 24 words are on the screen or were there. Until then there is nothing
    /// to erase.
    has_shown_words: bool,
    /// Waits for the 24 words, or for a yes if it was a friend who decided this.
    /// Until the words are right or the person has changed their mind, no line
    /// goes into the chat: it may be a part of them.
    disowned: Option<Decision>,
}

pub async fn run(core: &Core, input: &mut Input, downloads: PathBuf) -> Result<(), CoreError> {
    let mut events = core.subscribe();
    let channels = core.channels().await?;
    let mut texts = channels
        .iter()
        .filter(|channel| channel.kind == ChannelKind::Text);
    let channel = texts.next().ok_or(CoreError::Unknown)?;
    let mut chat = Chat {
        core,
        channel: channel.id,
        shown: HashMap::new(),
        files: vec![],
        downloads,
        asked: HashSet::new(),
        warned: HashSet::new(),
        muted: false,
        deaf: false,
        seats: BTreeMap::new(),
        sources: vec![],
        viewers: BTreeSet::new(),
        cinema: None,
        has_shown_words: false,
        disowned: None,
    };
    println!("Ты в группе. Команды покажет /help.");
    if core.phrase()?.is_some() {
        println!("Запиши свои 24 слова, их покажет /phrase. Без них сюда не вернуться.");
    }
    chat.show_new(AT_START).await?;
    loop {
        tokio::select! {
            line = input.line() => match line.as_deref().map(str::trim) {
                None | Some("/quit") => return Ok(()),
                Some("") if chat.disowned.is_none() => {}
                Some(line) => {
                    if let Err(e) = chat.enter(line).await {
                        println!("{}", text::explain(&e));
                    }
                }
            },
            event = events.recv() => match event {
                Ok(CoreEvent::Failed(e)) => {
                    println!("Историю больше не получается записать, закрываюсь: {e}");
                    return Ok(());
                }
                Ok(event) => chat.react(event).await?,
                Err(RecvError::Lagged(_)) => chat.show_new(RECENT).await?,
                Err(RecvError::Closed) => return Ok(()),
            },
        }
    }
}

impl Chat<'_> {
    async fn enter(&mut self, line: &str) -> Result<(), CoreError> {
        if let Some(decision) = self.disowned.take() {
            if line.is_empty() {
                println!("Хорошо, забыли. Ничего не отменено.");
                return Ok(());
            }
            if line.starts_with('/') {
                // They have changed their mind.
            } else if decision.author == self.core.user() {
                return self.disown(decision, Some(line)).await;
            } else if line.to_lowercase() == "да" {
                return self.disown(decision, None).await;
            } else {
                println!("Ничего не отменено.");
            }
        }
        match line {
            "/invite" => {
                println!("Отправь эту ссылку другу лично. Она на одного и живёт семь дней:");
                println!("{}", self.core.invite().await?);
            }
            "/invites" => {
                let open = self.core.invites().await?;
                if open.is_empty() {
                    println!("Открытых приглашений нет.");
                }
                for (number, invite) in (1..).zip(open) {
                    let left = invite.expires_ms.saturating_sub(self.core.node().now_ms());
                    println!("  {number}. Действует ещё {}", text::duration(left));
                }
            }
            "/delete" => match self.last_own().await? {
                Some(message) => {
                    self.core.delete(message).await?;
                    self.shown.insert(message, None);
                    println!("Удалено.");
                }
                None => println!("Удалять нечего."),
            },
            "/device" => {
                println!("Открой эту ссылку на новом компьютере командой recover:");
                println!("{}", self.core.device_link().await?);
            }
            "/computers" => {
                for computer in self.core.computers().await? {
                    let state = match (computer.is_this, computer.is_online) {
                        (true, _) => ", этот компьютер",
                        (_, true) => ", в сети",
                        _ => "",
                    };
                    println!(
                        "  {}{state}",
                        computer.name.as_deref().unwrap_or("Без имени")
                    );
                }
            }
            "/phrase" => match self.core.phrase()? {
                Some(words) => {
                    self.has_shown_words = true;
                    println!("Запиши эти слова на бумагу. Кто их знает, тот и есть ты:");
                    println!("{words}");
                    println!("Когда запишешь, набери /phrase done, и программа их сотрёт.");
                }
                None => println!("Слов здесь уже нет, они только там, где ты их записал."),
            },
            "/phrase done" if !self.has_shown_words && self.core.phrase()?.is_some() => {
                println!("Ты их ещё не видел. Сначала набери /phrase и запиши слова.");
            }
            "/phrase done" => {
                self.core.forget_phrase()?;
                println!("Слова стёрты с этого компьютера. Береги бумагу.");
                println!("Выше в этом окне они ещё видны, поэтому потом закрой его.");
            }
            "/stolen" => self.show_own_decisions().await?,
            command if command.starts_with("/stolen ") => {
                self.stolen(command.trim_start_matches("/stolen ").trim())
                    .await?;
            }
            "/people" => {
                let roles = self.core.roles().await?;
                for person in self.core.people().await? {
                    let role = role_of(&person, &roles).map(|role| format!(", {role}"));
                    let role = role.unwrap_or_default();
                    let state = if person.suspended {
                        ", приостановлен"
                    } else {
                        ""
                    };
                    println!("  {}{role}{state}", person.name);
                }
            }
            "/peers" => {
                let peers = self.core.peers().await?;
                if peers.is_empty() {
                    println!("Сейчас никого нет на связи.");
                }
                for peer in peers {
                    let way = match peer.direct {
                        true => "напрямую",
                        false => "через ретранслятор",
                    };
                    let rtt = peer.rtt_ms.map(|ms| format!(", {ms} мс"));
                    let name = self.name(peer.user).await?;
                    println!("  {name}: {way}{}", rtt.unwrap_or_default());
                }
                self.show_quality().await?;
            }
            "/network" => {
                println!("Смотрю, это займёт несколько секунд…");
                let network = aravan_words::network(&self.core.surroundings().await);
                println!("{}. {}", network.verdict, network.about);
                if network.fits_a_node {
                    println!("Этот компьютер подойдёт и для узла группы.");
                }
                for (what, value) in network.details {
                    println!("  {what}: {value}");
                }
            }
            command if command.starts_with("/cancel ") => {
                let which = command.trim_start_matches("/cancel ").trim();
                match self.find_invite(which).await? {
                    Some(invite) => {
                        self.core.cancel_invite(invite).await?;
                        println!("Приглашение отменено, по этой ссылке никто не войдёт.");
                    }
                    None => println!("Такого приглашения нет. Посмотри номера в /invites."),
                }
            }
            command if command.starts_with("/find ") => {
                let words = command.trim_start_matches("/find ");
                let found = self.core.search(words, None, None, RECENT).await?;
                if found.is_empty() {
                    println!("Ничего не нашлось.");
                }
                for (_, message) in found.iter().rev() {
                    self.print(message, false).await?;
                }
            }
            command if command.starts_with("/file ") => {
                let path = command.trim_start_matches("/file ").trim();
                let path = path.trim_matches(['"', '\'']).into();
                let files = vec![path];
                self.core.send_files(self.channel, "", None, files).await?;
                self.show_new(RECENT).await?;
            }
            command if command.starts_with("/save ") => {
                if let Some(file) = self.find_file(command) {
                    self.save(file).await?;
                }
            }
            command if command.starts_with("/check ") => {
                if let Some(file) = self.find_file(command) {
                    println!("{}", self.core.virustotal_link(file.hash).await?);
                }
            }
            command if command.starts_with("/block ") => {
                if let Some(file) = self.find_file(command) {
                    self.core.block_file(file.hash).await?;
                    println!("Файл заблокирован, у всех он удалится.");
                }
            }
            command if command.starts_with('/') => {
                let known = self.enter_roles(command).await?
                    || self.enter_voice(command).await?
                    || self.enter_screen(command).await?;
                if !known {
                    println!("{HELP}");
                }
            }
            text => {
                let id = self.core.send(self.channel, text, None).await?;
                self.shown.insert(id, Some(clean(text)));
            }
        }
        Ok(())
    }

    /// A number from our own list, or a friend and maybe a number from theirs.
    async fn stolen(&mut self, what: &str) -> Result<(), CoreError> {
        let me = self.core.user();
        let everyone = self.core.everyone().await?;
        let find = |name: &str| {
            let person = everyone.iter().find(|(_, known)| known == name);
            person.map(|(user, _)| *user)
        };
        let of_friend = what.rsplit_once(' ').and_then(|(name, number)| {
            let user = find(name.trim())?;
            Some((user, number.parse().ok()?))
        });
        // A name may end with a number too.
        let (user, number): (_, usize) = match (what.parse(), find(what), of_friend) {
            (Ok(number), _, _) => (me, number),
            (_, Some(user), _) if user == me => return self.show_own_decisions().await,
            (_, Some(user), _) => return self.show_decisions_of(user, what).await,
            (_, _, Some(chosen)) => chosen,
            _ => {
                println!("Такого человека нет. Все имена покажет /people.");
                return Ok(());
            }
        };
        let mut decisions = self.core.decisions_of(user).await?.into_iter();
        let index = number.checked_sub(1);
        let Some(decision) = index.and_then(|index| decisions.nth(index)) else {
            println!("Такого решения нет. Посмотри номера в том же списке.");
            return Ok(());
        };
        let what = aravan_words::decision(&decision);
        println!("Отменю «{what}» и всё, что тот компьютер написал после.");
        println!("{}", if user == me { ENTER_WORDS } else { SAY_YES });
        self.disowned = Some(decision);
        Ok(())
    }

    async fn disown(&mut self, decision: Decision, words: Option<&str>) -> Result<(), CoreError> {
        let disowned = self.core.disown(&decision, words).await;
        if let Err(CoreError::Identity(IdentityError::BadPhrase)) = &disowned {
            self.disowned = Some(decision);
        }
        disowned?;
        println!("{DISOWNED}");
        Ok(())
    }

    async fn show_own_decisions(&self) -> Result<(), CoreError> {
        let decisions = self.core.decisions_of(self.core.user()).await?;
        if decisions.is_empty() {
            println!("С других твоих компьютеров группу никто не менял.");
            return Ok(());
        }
        println!("Вот что решали с других твоих компьютеров:");
        self.show_decisions(&decisions);
        println!("Если что-то из этого не ты, набери номер первого такого: /stolen 1.");
        Ok(())
    }

    async fn show_decisions_of(&self, user: UserId, name: &str) -> Result<(), CoreError> {
        let decisions = self.core.decisions_of(user).await?;
        if decisions.is_empty() {
            println!("От имени «{name}» группу никто не менял.");
            return Ok(());
        }
        println!("Вот что решали от имени «{name}»:");
        self.show_decisions(&decisions);
        println!("Если что-то из этого решил вор, набери номер первого такого: /stolen {name} 1.");
        Ok(())
    }

    fn show_decisions(&self, decisions: &[Decision]) {
        for (number, decision) in (1..).zip(decisions) {
            let ago = self.core.node().now_ms().saturating_sub(decision.at_ms);
            let what = aravan_words::decision(decision);
            println!("  {number}. {} назад, {what}", text::duration(ago));
        }
    }

    /// By its number in `/invites` or by the link itself.
    async fn find_invite(&self, which: &str) -> Result<Option<EventId>, CoreError> {
        let Ok(number) = which.parse::<usize>() else {
            return Ok(Some(Ticket::from_link(which)?.invite));
        };
        let open = self.core.invites().await?;
        let found = number.checked_sub(1).and_then(|i| open.get(i));
        Ok(found.map(|invite| invite.id))
    }

    fn find_file(&self, command: &str) -> Option<Attached> {
        let number = command.split(' ').next_back()?.parse::<usize>().ok();
        let found = number.and_then(|number| self.files.get(number.checked_sub(1)?));
        if found.is_none() {
            println!("Такого файла нет. Номера стоят перед файлами в чате.");
        }
        found.cloned()
    }

    async fn save(&mut self, file: Attached) -> Result<(), CoreError> {
        if self.core.file(file.hash) == FileState::Here {
            let path = self.core.save_file(&file, &self.downloads).await?;
            println!("Сохранено: {}", path.display());
            if file.danger.is_some() {
                println!("{}", aravan_words::OPEN_WITH_CARE);
            }
            return Ok(());
        }
        self.core.choose_file(file.hash, Choice::Asked).await?;
        self.asked.insert(file.hash);
        println!("Скачиваю. Как только придёт, сохраню.");
        Ok(())
    }

    /// Saves it if the person has asked for that.
    async fn file_came(&mut self, hash: BlobHash) -> Result<(), CoreError> {
        if self.core.file(hash) != FileState::Here || !self.asked.remove(&hash) {
            return Ok(());
        }
        let found = self.files.iter().find(|file| file.hash == hash).cloned();
        match found {
            Some(file) => self.save(file).await,
            None => Ok(()),
        }
    }

    async fn last_own(&self) -> Result<Option<EventId>, CoreError> {
        let messages = self.core.messages(self.channel, None, RECENT).await?;
        let own = |m: &&Message| m.author == self.core.user() && m.text.is_some();
        Ok(messages.iter().rev().find(own).map(|message| message.id))
    }

    async fn react(&mut self, event: CoreEvent) -> Result<(), CoreError> {
        match event {
            CoreEvent::Message(_)
            | CoreEvent::MessageChanged(_)
            | CoreEvent::GroupChanged
            | CoreEvent::Files => self.show_new(RECENT).await?,
            CoreEvent::PeerConnected(device) => {
                if let Some(name) = self.owner(device).await? {
                    println!("* {name} на связи");
                }
            }
            CoreEvent::PeerDisconnected(device) => {
                self.show_seats().await?;
                if let Some(name) = self.owner(device).await? {
                    println!("* {name} больше не на связи");
                }
            }
            CoreEvent::Incompatible { user, .. }
            | CoreEvent::WrongClock { user, .. }
            | CoreEvent::LogForked { user, .. } => {
                let name = self.name(user).await?;
                self.warn_once(&event, &name);
            }
            CoreEvent::NotWelcome(_) => self.warn_once(&event, ""),
            CoreEvent::File(hash) => {
                if let Err(e) = self.file_came(hash).await {
                    println!("{}", text::explain(&e));
                }
            }
            CoreEvent::Presence => self.show_seats().await?,
            CoreEvent::Viewers => self.show_viewers().await?,
            // Everything is on the screen anyway.
            CoreEvent::Notice(_) | CoreEvent::Read => {}
            // There is nowhere to show photos.
            CoreEvent::Album => {}
            CoreEvent::Failed(_)
            | CoreEvent::FilesFailed(_)
            | CoreEvent::SoundTrouble(_)
            | CoreEvent::RoomTakenOver
            | CoreEvent::ScreenEnded => {
                if let Some(text) = aravan_words::trouble(&event, "") {
                    println!("* {text}");
                }
            }
        }
        Ok(())
    }

    fn warn_once(&mut self, event: &CoreEvent, name: &str) {
        let text = aravan_words::trouble(event, name);
        if let Some(text) = text.filter(|text| self.warned.insert(text.clone())) {
            println!("* {text}");
        }
    }

    /// Prints messages that are not on the screen yet, and changes in those
    /// that are.
    async fn show_new(&mut self, limit: usize) -> Result<(), CoreError> {
        let messages = self.core.messages(self.channel, None, RECENT).await?;
        for file in messages.iter().flat_map(|message| &message.files) {
            self.tell_if_blocked(file);
        }
        let skip = messages.len().saturating_sub(limit);
        for (i, message) in messages.into_iter().enumerate() {
            let old = self.shown.insert(message.id, message.text.clone());
            if i < skip || old.as_ref() == Some(&message.text) {
                continue;
            }
            self.print(&message, old.is_some()).await?;
        }
        Ok(())
    }

    fn tell_if_blocked(&mut self, file: &Attached) {
        let same = |shown: &&mut Attached| shown.hash == file.hash && !shown.blocked;
        let mut is_new = false;
        for shown in self.files.iter_mut().filter(same) {
            is_new |= file.blocked;
            shown.blocked = file.blocked;
        }
        if is_new {
            let name = &file.name;
            println!("* Админ заблокировал «{name}». Если ты его сохранил, удали и не открывай.");
        }
    }

    async fn print(&mut self, message: &Message, changed: bool) -> Result<(), CoreError> {
        let name = self.name(message.author).await?;
        match &message.text {
            Some(text) if text.is_empty() => println!("{name}:"),
            Some(text) if changed => println!("{name} (исправлено): {text}"),
            Some(text) => println!("{name}: {text}"),
            None => println!("{name}: сообщение удалено"),
        }
        for file in &message.files {
            let same = self
                .files
                .iter()
                .position(|shown| (shown.hash, &shown.name) == (file.hash, &file.name));
            let number = same.unwrap_or(self.files.len()) + 1;
            if same.is_none() {
                self.files.push(file.clone());
            }
            let danger = match file.blocked {
                true => Some("его заблокировал админ"),
                false => file.danger.map(aravan_words::danger),
            };
            let danger = danger.map(|danger| format!(", {danger}"));
            let size = aravan_words::size(file.size);
            println!(
                "  [{number}] {}, {size}{}",
                file.name,
                danger.unwrap_or_default()
            );
        }
        Ok(())
    }

    pub async fn name(&self, user: UserId) -> Result<String, CoreError> {
        let people = self.core.people().await?;
        let found = people.into_iter().find(|person| person.user == user);
        Ok(found.map_or_else(|| short_id(&user), |person| person.name))
    }

    async fn owner(&self, device: DeviceId) -> Result<Option<String>, CoreError> {
        match self.core.node().owner(device).await? {
            Some(user) => Ok(Some(self.name(user).await?)),
            None => Ok(None),
        }
    }
}
