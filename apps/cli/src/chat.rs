//! The chat itself: reads lines, prints what friends write.

use std::collections::HashMap;

use aravan_core::view::{Message, clean, short_id};
use aravan_core::{Core, CoreError, CoreEvent};
use aravan_protocol::{ChannelId, DeviceId, EventId, PROTOCOL_VERSION, Role, UserId};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;

use crate::text;

const HELP: &str = "\
Просто пиши, и сообщение уйдёт всем. А ещё есть команды:
  /invite  ссылка для нового друга, на одного человека
  /device  ссылка, чтобы войти на своём новом компьютере
  /phrase  твои 24 слова
  /people  кто в группе
  /peers   кто сейчас на связи и как
  /quit    выйти";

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

struct Chat<'a> {
    core: &'a Core,
    channel: ChannelId,
    shown: HashMap<EventId, Option<String>>,
}

pub async fn run(core: &Core, input: &mut Input) -> Result<(), CoreError> {
    let mut events = core.subscribe();
    let channels = core.channels().await?;
    let channel = channels.first().ok_or(CoreError::Unknown)?;
    let mut chat = Chat {
        core,
        channel: channel.id,
        shown: HashMap::new(),
    };
    println!("Ты в группе. Команды покажет /help.");
    chat.show_new(AT_START).await?;
    loop {
        tokio::select! {
            line = input.line() => match line.as_deref().map(str::trim) {
                None | Some("/quit") => return Ok(()),
                Some("") => {}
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
        match line {
            "/invite" => {
                println!("Отправь эту ссылку другу лично. Она на одного и живёт семь дней:");
                println!("{}", self.core.invite().await?);
            }
            "/device" => {
                println!("Открой эту ссылку на новом компьютере командой recover:");
                println!("{}", self.core.device_link().await?);
            }
            "/phrase" => {
                println!("Запиши эти слова на бумагу. Кто их знает, тот и есть ты:");
                println!("{}", self.core.phrase());
            }
            "/people" => {
                for person in self.core.people().await? {
                    let role = match person.role {
                        Role::Admin => ", админ",
                        Role::Member => "",
                    };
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
            }
            command if command.starts_with('/') => println!("{HELP}"),
            text => {
                let id = self.core.send(self.channel, text, None).await?;
                self.shown.insert(id, Some(clean(text)));
            }
        }
        Ok(())
    }

    async fn react(&mut self, event: CoreEvent) -> Result<(), CoreError> {
        match event {
            CoreEvent::Message(_) | CoreEvent::GroupChanged => self.show_new(RECENT).await?,
            CoreEvent::PeerConnected(device) => {
                if let Some(name) = self.owner(device).await? {
                    println!("* {name} на связи");
                }
            }
            CoreEvent::PeerDisconnected(device) => {
                if let Some(name) = self.owner(device).await? {
                    println!("* {name} больше не на связи");
                }
            }
            CoreEvent::NotWelcome(_) => {
                println!("* Похоже, тебя больше нет в группе: друзья не принимают соединение.");
            }
            CoreEvent::Incompatible { user, version, .. } => {
                let name = self.name(user).await?;
                if version.major < PROTOCOL_VERSION.major {
                    println!("* {name}: старая версия ARAvan, там нужно обновиться.");
                } else {
                    println!("* {name}: новая версия ARAvan. Обнови свою.");
                }
            }
            CoreEvent::WrongClock { user, ahead_ms } => {
                let name = self.name(user).await?;
                let clock = aravan_words::clock(ahead_ms);
                println!("* {name}: часы {clock} по сравнению с твоими. Проверьте время.");
            }
            CoreEvent::LogForked { user, .. } => {
                let name = self.name(user).await?;
                println!("* {name}: история раздвоилась. Нужно войти заново по 24 словам.");
            }
            CoreEvent::Failed(_) => {}
        }
        Ok(())
    }

    /// Prints messages that are not on the screen yet, and changes in those
    /// that are.
    async fn show_new(&mut self, limit: usize) -> Result<(), CoreError> {
        let messages = self.core.messages(self.channel, None, RECENT).await?;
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

    async fn print(&self, message: &Message, changed: bool) -> Result<(), CoreError> {
        let name = self.name(message.author).await?;
        match &message.text {
            Some(text) if changed => println!("{name} (исправлено): {text}"),
            Some(text) => println!("{name}: {text}"),
            None => println!("{name}: сообщение удалено"),
        }
        Ok(())
    }

    async fn name(&self, user: UserId) -> Result<String, CoreError> {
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
