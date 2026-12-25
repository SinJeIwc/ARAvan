//! Owns the core and works without a window. A window may come and go: when it
//! comes, it is told everything it has to show.

use std::collections::HashMap;
use std::sync::Arc;
use std::thread::JoinHandle;

use aravan_core::view::Message as Said;
use aravan_core::{Config, Core, CoreError, CoreEvent};
use aravan_protocol::{BlobHash, ChannelId, ChannelKind, EventId, Role, UserId};
use aravan_ui::link::{
    Avatar, Channel, Command, Group, Link, Message, Person, Question, Reply, Update,
};
use aravan_ui::words;
use aravan_words::{explain, trouble};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinSet;

use crate::autostart::Autostart;
use crate::taste::Keeper;

/// How many events to handle at once: after a month away there are thousands,
/// and the window needs only the outcome.
const BATCH: usize = 500;
/// Even one-line messages fill the tallest screen.
const PAGE: usize = 100;

/// Friends have written, and the person does not see it.
#[derive(Clone, PartialEq, Eq)]
pub struct Notice {
    pub channel: ChannelId,
    pub channel_name: String,
    pub author: String,
    pub text: String,
    /// How many messages have come, this one being the last.
    pub count: usize,
}

pub struct Engine {
    requests: UnboundedSender<Request>,
    thread: JoinHandle<()>,
}

enum Request {
    Attach(Window),
    Show(ChannelId),
    Stop,
}

/// The engine's end of a [`Link`].
struct Window {
    commands: UnboundedReceiver<Command>,
    updates: UnboundedSender<Update>,
}

impl Engine {
    pub fn start(
        config: Config,
        autostart: Autostart,
        notices: UnboundedSender<Notice>,
    ) -> std::io::Result<Engine> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let (requests, inbox) = mpsc::unbounded_channel();
        let worker = Worker {
            taste: Keeper::new(&config.data_dir),
            config,
            autostart,
            notices,
            window: None,
            state: State::Outside(None),
            events: None,
            entering: JoinSet::new(),
            seen: None,
            show: None,
            words_wait: false,
            unread: HashMap::new(),
            avatars: HashMap::new(),
        };
        let thread = std::thread::Builder::new()
            .name("engine".into())
            .spawn(move || runtime.block_on(worker.run(inbox)))?;
        Ok(Engine { requests, thread })
    }

    /// For a new window. The one before it hears nothing more.
    pub fn attach(&self) -> Link {
        let (commands, inbox) = mpsc::unbounded_channel();
        let (outbox, updates) = mpsc::unbounded_channel();
        let window = Window {
            commands: inbox,
            updates: outbox,
        };
        let _ = self.requests.send(Request::Attach(window));
        Link { commands, updates }
    }

    /// Opens a channel in the window that is there or in the next one.
    pub fn show(&self, channel: ChannelId) {
        let _ = self.requests.send(Request::Show(channel));
    }

    /// Finishes what has been started and closes the history.
    pub fn stop(self) {
        let _ = self.requests.send(Request::Stop);
        let _ = self.thread.join();
    }
}

enum State {
    /// Not in a group, perhaps because something went wrong.
    Outside(Option<String>),
    Entering,
    Inside(Arc<Core>),
    Broken(String),
}

struct Worker {
    config: Config,
    taste: Keeper,
    autostart: Autostart,
    notices: UnboundedSender<Notice>,
    window: Option<Window>,
    state: State,
    events: Option<broadcast::Receiver<CoreEvent>>,
    entering: JoinSet<Result<Core, CoreError>>,
    /// The channel that is before the eyes of the person.
    seen: Option<ChannelId>,
    /// The channel to open as soon as there is a window.
    show: Option<ChannelId>,
    /// The person has asked to be shown the 24 words another time.
    words_wait: bool,
    unread: HashMap<ChannelId, usize>,
    avatars: HashMap<BlobHash, Arc<[u8]>>,
}

enum Next {
    Request(Option<Request>),
    Command(Option<Command>),
    Event(Result<CoreEvent, RecvError>),
    Entered(Box<Result<Core, CoreError>>),
    /// It is time to write down how the person likes the window.
    Taste,
}

impl Worker {
    async fn run(mut self, mut requests: UnboundedReceiver<Request>) {
        match Core::open(copy(&self.config)).await {
            Ok(Some(core)) => self.enter(core).await,
            Ok(None) => {}
            Err(e @ CoreError::KeysLost) => self.state = State::Outside(Some(explain(&e))),
            Err(e) => self.state = State::Broken(explain(&e)),
        }
        loop {
            let commands = async {
                match &mut self.window {
                    Some(window) => window.commands.recv().await,
                    None => std::future::pending().await,
                }
            };
            let events = async {
                match &mut self.events {
                    Some(events) => events.recv().await,
                    None => std::future::pending().await,
                }
            };
            let next = tokio::select! {
                // What the person did comes before what happened meanwhile: a
                // message is news if they have looked away before it came.
                biased;
                request = requests.recv() => Next::Request(request),
                command = commands => Next::Command(command),
                () = self.taste.due() => Next::Taste,
                Some(result) = self.entering.join_next() => match result {
                    Ok(result) => Next::Entered(Box::new(result)),
                    Err(_) => continue,
                },
                event = events => Next::Event(event),
            };
            match next {
                Next::Request(Some(Request::Attach(window))) => {
                    self.finish_commands().await;
                    self.seen = None;
                    self.window = Some(window);
                    if let Some(picture) = self.taste.picture() {
                        self.tell(Update::Picture(picture.into()));
                    }
                    self.tell_everything().await;
                }
                Next::Request(Some(Request::Show(channel))) => {
                    self.show = Some(channel);
                    self.tell_what_to_show();
                }
                Next::Request(Some(Request::Stop) | None) => break,
                Next::Command(Some(command)) => self.obey(command).await,
                // The window is closed.
                Next::Command(None) => {
                    self.window = None;
                    self.seen = None;
                }
                Next::Event(event) => self.react(event).await,
                Next::Taste => self.keep_the_taste(),
                Next::Entered(result) => {
                    match *result {
                        Ok(core) => self.enter(core).await,
                        Err(e) => self.state = State::Outside(Some(explain(&e))),
                    }
                    self.tell_everything().await;
                }
            }
        }
        self.finish_commands().await;
        self.keep_the_taste();
        self.entering.shutdown().await;
        self.leave().await;
    }

    fn keep_the_taste(&mut self) {
        if self.taste.write().is_err() {
            self.tell(Update::Trouble(words::look::NOT_KEPT.into()));
        }
    }

    /// The last message may still be on its way when the window closes.
    async fn finish_commands(&mut self) {
        if let Some(mut window) = self.window.take() {
            while let Ok(command) = window.commands.try_recv() {
                self.obey(command).await;
            }
        }
    }

    async fn enter(&mut self, core: Core) {
        self.events = Some(core.subscribe());
        self.unread = unread(&core).await.unwrap_or_default();
        self.state = State::Inside(Arc::new(core));
    }

    async fn leave(&mut self) {
        self.events = None;
        if let State::Inside(core) = std::mem::replace(&mut self.state, State::Outside(None))
            && let Some(core) = Arc::into_inner(core)
        {
            core.stop().await;
        }
    }

    fn core(&self) -> Option<Arc<Core>> {
        match &self.state {
            State::Inside(core) => Some(core.clone()),
            _ => None,
        }
    }

    // ---------- telling the window ----------

    fn tell(&self, update: Update) {
        if let Some(window) = &self.window {
            // It may have been closed a moment ago.
            let _ = window.updates.send(update);
        }
    }

    async fn tell_everything(&mut self) {
        match &self.state {
            State::Outside(trouble) => self.tell(Update::Outside {
                trouble: trouble.clone(),
            }),
            State::Entering => self.tell(Update::Busy),
            State::Broken(why) => self.tell(Update::Broken(why.clone())),
            State::Inside(_) => {
                self.tell_words();
                self.tell_group().await;
                self.tell(Update::Unread(self.unread.clone()));
                self.tell_autostart();
                self.tell_what_to_show();
            }
        }
    }

    /// Comes before the group, or the person would see the group for a moment.
    fn tell_words(&self) {
        let Some(core) = self.core().filter(|_| !self.words_wait) else {
            return;
        };
        match core.phrase() {
            Ok(Some(words)) => self.tell(Update::Words(words)),
            Ok(None) => {}
            Err(e) => self.tell(Update::Trouble(explain(&e))),
        }
    }

    fn tell_autostart(&self) {
        if let Some(on) = self.autostart.is_on() {
            self.tell(Update::Autostart(on));
        }
    }

    fn tell_what_to_show(&mut self) {
        if self.window.is_some()
            && let Some(channel) = self.show.take()
        {
            self.tell(Update::Show(channel));
        }
    }

    async fn tell_group(&mut self) {
        let Some(core) = self.core().filter(|_| self.window.is_some()) else {
            return;
        };
        match self.group(&core).await {
            Ok(group) => self.tell(Update::Group(group)),
            Err(e) => self.tell(Update::Trouble(explain(&e))),
        }
    }

    async fn group(&mut self, core: &Core) -> Result<Group, CoreError> {
        let online: Vec<UserId> = core.peers().await?.iter().map(|peer| peer.user).collect();
        let mut people = vec![];
        for person in core.people().await? {
            let avatar = match person.avatar {
                Some(hash) => self.avatar(core, hash).await?,
                None => None,
            };
            people.push(Person {
                id: person.user,
                name: person.name,
                admin: person.role == Role::Admin,
                suspended: person.suspended,
                online: person.user == core.user() || online.contains(&person.user),
                avatar,
            });
        }
        let channels = core.channels().await?.into_iter().map(|channel| Channel {
            id: channel.id,
            name: channel.name,
        });
        Ok(Group {
            name: core.group_name().await?,
            me: core.user(),
            channels: channels.collect(),
            people,
        })
    }

    async fn avatar(&mut self, core: &Core, hash: BlobHash) -> Result<Option<Avatar>, CoreError> {
        if !self.avatars.contains_key(&hash)
            && let Some(data) = core.picture(hash).await?
        {
            self.avatars.insert(hash, data.into());
        }
        let data = self.avatars.get(&hash).cloned();
        Ok(data.map(|data| Avatar { hash, data }))
    }

    // ---------- commands ----------

    async fn obey(&mut self, command: Command) {
        // These do not need a group.
        match command {
            Command::Autostart(on) => {
                if self.autostart.set(on).is_err() {
                    self.tell(Update::Trouble(words::AUTOSTART_FAILED.into()));
                }
                return self.tell_autostart();
            }
            Command::Taste(taste) => return self.taste.put(taste),
            Command::Picture(picture) => {
                if self.taste.hang(&picture).is_err() {
                    self.tell(Update::Trouble(words::look::PICTURE_NOT_KEPT.into()));
                }
                return self.tell(Update::Picture(picture.into()));
            }
            _ => {}
        }
        let draft = match &command {
            Command::Send { draft, .. } | Command::Edit { draft, .. } => Some(*draft),
            _ => None,
        };
        match self.carry_out(command).await {
            Ok(()) => {
                if let Some(draft) = draft {
                    self.tell(Update::Sent { draft });
                }
            }
            Err(e) => self.tell(Update::Failed {
                draft,
                text: explain(&e),
            }),
        }
    }

    async fn carry_out(&mut self, command: Command) -> Result<(), CoreError> {
        let Some(core) = self.core() else {
            self.get_in(command);
            return Ok(());
        };
        match command {
            Command::Create { .. } | Command::Join { .. } | Command::Recover { .. } => {
                return Err(CoreError::AlreadyInGroup);
            }
            // Work outside of a group too, so they have been done already.
            Command::Autostart(_) | Command::Taste(_) | Command::Picture(_) => {}
            Command::Look(channel) => {
                self.seen = channel;
                if let Some(channel) = channel {
                    core.mark_read(channel).await?;
                    self.count_unread(&core).await?;
                }
            }
            Command::Load { channel, count } => {
                self.tell_page(&core, channel, None, count.max(PAGE))
                    .await?;
            }
            Command::Older { channel, before } => {
                self.tell_page(&core, channel, Some(before), PAGE).await?;
            }
            Command::Send {
                channel,
                text,
                reply_to,
                ..
            } => {
                core.send(channel, &text, reply_to).await?;
            }
            Command::Edit { id, text, .. } => core.edit(id, &text).await?,
            Command::Delete(id) => core.delete(id).await?,
            Command::AddChannel(name) => {
                let channel = core.add_channel(&name, ChannelKind::Text).await?;
                self.tell_group().await;
                self.tell(Update::Show(channel));
            }
            Command::Avatar(picture) => core.set_avatar(picture).await?,
            Command::Ask(question) => {
                let answer = match question {
                    Question::Invite => core.invite().await?,
                    Question::DeviceLink => core.device_link().await?,
                };
                self.tell(Update::Secret(question, answer));
            }
            Command::WordsSeen { written: true } => core.forget_phrase()?,
            Command::WordsSeen { written: false } => self.words_wait = true,
        }
        Ok(())
    }

    /// Looking for friends takes a while, so it goes on by itself.
    fn get_in(&mut self, command: Command) {
        if !matches!(self.state, State::Outside(_)) {
            return;
        }
        let config = copy(&self.config);
        match command {
            Command::Create { group, name } => {
                let create = async move { Core::create(config, &group, &name).await };
                self.entering.spawn(create);
            }
            Command::Join { link, name } => {
                let join = async move { Core::join(config, &link, &name).await };
                self.entering.spawn(join);
            }
            Command::Recover { phrase, link } => {
                let recover = async move { Core::recover(config, &phrase, &link).await };
                self.entering.spawn(recover);
            }
            _ => return,
        }
        self.state = State::Entering;
        self.tell(Update::Busy);
    }

    async fn tell_page(
        &self,
        core: &Core,
        channel: ChannelId,
        before: Option<aravan_protocol::OrderKey>,
        count: usize,
    ) -> Result<(), CoreError> {
        // One more than needed tells whether there is anything before.
        let mut said = core.messages(channel, before, count + 1).await?;
        let whole = said.len() <= count;
        if !whole {
            said.remove(0);
        }
        let mut messages = vec![];
        for message in said {
            messages.push(shown(core, message).await?);
        }
        self.tell(Update::Page {
            channel,
            messages,
            whole,
            older: before.is_some(),
        });
        Ok(())
    }

    // ---------- news ----------

    async fn react(&mut self, first: Result<CoreEvent, RecvError>) {
        let Some(core) = self.core() else {
            return;
        };
        let mut next = Some(first);
        let mut said = vec![];
        let (mut people, mut everything) = (false, false);
        for _ in 0..BATCH {
            let Some(event) = next else { break };
            match event {
                Ok(CoreEvent::Message(id)) => remember(&mut said, id, true),
                Ok(CoreEvent::MessageChanged(id)) => remember(&mut said, id, false),
                Ok(CoreEvent::GroupChanged) => everything = true,
                Ok(CoreEvent::PeerConnected(_) | CoreEvent::PeerDisconnected(_)) => people = true,
                // The window does not show files yet.
                Ok(CoreEvent::File(_) | CoreEvent::Files) => {}
                Ok(CoreEvent::Failed(e)) => {
                    let why = trouble(&CoreEvent::Failed(e), "").unwrap_or_default();
                    drop(core);
                    self.leave().await;
                    self.state = State::Broken(why);
                    return self.tell_everything().await;
                }
                Ok(event) => self.warn(&core, &event).await,
                Err(RecvError::Lagged(_)) => everything = true,
                Err(RecvError::Closed) => return,
            }
            let events = self.events.as_mut();
            next = events.and_then(|events| match events.try_recv() {
                Ok(event) => Some(Ok(event)),
                Err(broadcast::error::TryRecvError::Lagged(n)) => Some(Err(RecvError::Lagged(n))),
                Err(_) => None,
            });
        }
        if people || everything {
            self.tell_group().await;
        }
        if everything {
            self.tell(Update::Stale);
        }
        if let Err(e) = self.spread(&core, said, everything).await {
            self.tell(Update::Trouble(explain(&e)));
        }
    }

    /// The history on the disk may be ahead of the events, so what is news and
    /// what has been seen follows from the events alone.
    async fn spread(
        &mut self,
        core: &Core,
        said: Vec<Heard>,
        everything: bool,
    ) -> Result<(), CoreError> {
        let mut news: HashMap<ChannelId, (Said, usize)> = HashMap::new();
        let mut last_seen = None;
        for Heard { id, is_new } in said {
            let Some((channel, message)) = core.message(id).await? else {
                continue;
            };
            if self.window.is_some() {
                let message = shown(core, message.clone()).await?;
                self.tell(Update::Message { channel, message });
            }
            if !is_new {
                continue;
            }
            if self.seen == Some(channel) {
                last_seen = Some(id);
            } else if message.author != core.user() && message.text.is_some() {
                let (last, count) = news.entry(channel).or_insert_with(|| (message.clone(), 0));
                *count += 1;
                if last.at < message.at {
                    *last = message;
                }
            }
        }
        match (self.seen, last_seen) {
            // The window shows the whole channel anew.
            (Some(channel), _) if everything => core.mark_read(channel).await?,
            (_, Some(message)) => core.mark_read_up_to(message).await?,
            _ => {}
        }
        for (channel, (last, count)) in news {
            self.notify(core, channel, &last, count).await?;
        }
        self.count_unread(core).await
    }

    async fn count_unread(&mut self, core: &Core) -> Result<(), CoreError> {
        let unread = unread(core).await?;
        if unread != self.unread {
            self.unread = unread;
            self.tell(Update::Unread(self.unread.clone()));
        }
        Ok(())
    }

    async fn notify(
        &self,
        core: &Core,
        channel: ChannelId,
        message: &Said,
        count: usize,
    ) -> Result<(), CoreError> {
        let channels = core.channels().await?;
        let name = channels.into_iter().find(|c| c.id == channel);
        let _ = self.notices.send(Notice {
            channel,
            channel_name: name.map(|c| c.name).unwrap_or_default(),
            author: name_of(core, message.author).await?,
            text: message.text.clone().unwrap_or_default(),
            count,
        });
        Ok(())
    }

    async fn warn(&self, core: &Core, event: &CoreEvent) {
        let name = match event {
            CoreEvent::Incompatible { user, .. }
            | CoreEvent::WrongClock { user, .. }
            | CoreEvent::LogForked { user, .. } => name_of(core, *user).await.unwrap_or_default(),
            _ => String::new(),
        };
        if let Some(text) = trouble(event, &name) {
            self.tell(Update::Trouble(text));
        }
    }
}

/// A message that the core has told about.
struct Heard {
    id: EventId,
    is_new: bool,
}

/// Remembers every message once, even if it was changed right away.
fn remember(said: &mut Vec<Heard>, id: EventId, is_new: bool) {
    match said.iter_mut().find(|heard| heard.id == id) {
        Some(heard) => heard.is_new |= is_new,
        None => said.push(Heard { id, is_new }),
    }
}

async fn unread(core: &Core) -> Result<HashMap<ChannelId, usize>, CoreError> {
    let unread = core.unread().await?.into_iter();
    Ok(unread.map(|(id, unread)| (id, unread.messages)).collect())
}

async fn name_of(core: &Core, user: UserId) -> Result<String, CoreError> {
    let people = core.people().await?;
    let person = people.into_iter().find(|person| person.user == user);
    Ok(person.map_or_else(|| aravan_core::view::short_id(&user), |person| person.name))
}

async fn shown(core: &Core, said: Said) -> Result<Message, CoreError> {
    let reply = match said.reply_to {
        None => None,
        Some(to) => {
            let found = core.message(to).await?.map(|(_, message)| message);
            Some(Reply {
                to,
                author: found.as_ref().map(|message| message.author),
                text: found.and_then(|message| message.text),
            })
        }
    };
    Ok(Message {
        id: said.id,
        author: said.author,
        at: said.at,
        text: said.text,
        edited: said.edited,
        reply,
    })
}

fn copy(config: &Config) -> Config {
    Config {
        data_dir: config.data_dir.clone(),
        keys: config.keys.clone(),
        sound: config.sound.clone(),
        screens: config.screens.clone(),
        net: config.net.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use aravan_core::identity::MemoryKeyStore;
    use aravan_core::net::{NetConfig, Network};
    use aravan_core::screen::Screens;
    use aravan_core::sound::NoSound;
    use aravan_ui::look::{Sheet, Taste};
    use tokio::time::timeout;

    use crate::taste;

    use super::*;

    struct Home {
        dir: tempfile::TempDir,
        keys: Arc<MemoryKeyStore>,
    }

    impl Home {
        fn new() -> Home {
            Home {
                dir: tempfile::tempdir().unwrap(),
                keys: Arc::default(),
            }
        }

        fn config(&self, known: &[&Core]) -> Config {
            Config {
                data_dir: self.dir.path().into(),
                keys: self.keys.clone(),
                sound: Arc::new(NoSound),
                screens: Screens::none(),
                net: NetConfig {
                    network: Network::Local,
                    known: known.iter().map(|core| core.node().addr()).collect(),
                    backoff: [20, 40, 80, 160, 320].map(Duration::from_millis),
                    ..NetConfig::default()
                },
            }
        }
    }

    struct Program {
        engine: Engine,
        notices: UnboundedReceiver<Notice>,
    }

    fn start(home: &Home, known: &[&Core]) -> Program {
        let (send, notices) = mpsc::unbounded_channel();
        let engine = Engine::start(home.config(known), Autostart::none(), send).unwrap();
        Program { engine, notices }
    }

    async fn notice(program: &mut Program) -> Notice {
        let next = timeout(Duration::from_secs(10), program.notices.recv());
        next.await.expect("the notice did not come").unwrap()
    }

    /// Waits for the update that `pick` is looking for, skips the others.
    async fn hear<T>(link: &mut Link, mut pick: impl FnMut(Update) -> Option<T>) -> T {
        let search = async {
            loop {
                let update = link.updates.recv().await.expect("the engine has hung up");
                if let Some(found) = pick(update) {
                    return found;
                }
            }
        };
        let found = timeout(Duration::from_secs(10), search).await;
        found.expect("the update did not come")
    }

    async fn group(link: &mut Link) -> Group {
        hear(link, |update| match update {
            Update::Group(group) => Some(group),
            _ => None,
        })
        .await
    }

    async fn page(link: &mut Link) -> (Vec<Message>, bool) {
        hear(link, |update| match update {
            Update::Page {
                messages, whole, ..
            } => Some((messages, whole)),
            _ => None,
        })
        .await
    }

    async fn message(link: &mut Link) -> Message {
        hear(link, |update| match update {
            Update::Message { message, .. } => Some(message),
            _ => None,
        })
        .await
    }

    async fn unread(link: &mut Link) -> usize {
        hear(link, |update| match update {
            Update::Unread(unread) => Some(unread.into_values().sum()),
            _ => None,
        })
        .await
    }

    fn order(link: &Link, command: Command) {
        assert!(link.commands.send(command).is_ok());
    }

    fn send(link: &Link, channel: ChannelId, text: &str) {
        order(
            link,
            Command::Send {
                draft: 1,
                channel,
                text: text.into(),
                reply_to: None,
            },
        );
    }

    fn create(link: &Link) {
        let (group, name) = ("Наши".into(), "Аня".into());
        order(link, Command::Create { group, name });
    }

    /// Borya has a group and Anya's program has joined it.
    async fn two_friends(anya: &Home) -> (Program, Link, Core, ChannelId) {
        let home = Home::new();
        let borya = Core::create(home.config(&[]), "Наши", "Боря")
            .await
            .unwrap();
        // The folder has to live as long as the test.
        std::mem::forget(home);
        let program = start(anya, &[&borya]);
        let mut link = program.engine.attach();
        let (invite, name) = (borya.invite().await.unwrap(), "Аня".into());
        order(&link, Command::Join { link: invite, name });
        let group = group(&mut link).await;
        assert_eq!(group.name, "Наши");
        (program, link, borya, group.channels[0].id)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn new_window_is_told_there_is_no_group() {
        let home = Home::new();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        let trouble = hear(&mut link, |update| match update {
            Update::Outside { trouble } => Some(trouble),
            _ => None,
        });
        assert_eq!(trouble.await, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn closing_the_window_keeps_the_last_change() {
        let home = Home::new();
        let program = start(&home, &[]);
        let link = program.engine.attach();
        let dense = |glass| Taste {
            glass,
            ..Taste::default()
        };
        order(&link, Command::Taste(dense(72)));
        order(&link, Command::Taste(dense(90)));
        drop(link);
        program.engine.stop();
        assert_eq!(taste::read(home.dir.path()), dense(90));
    }

    /// The program may stay for days, or the light may go out in a minute.
    #[tokio::test(flavor = "multi_thread")]
    async fn taste_is_written_while_the_program_works() {
        let home = Home::new();
        let program = start(&home, &[]);
        let link = program.engine.attach();
        let light = Taste {
            sheet: Sheet::Light,
            ..Taste::default()
        };
        order(&link, Command::Taste(light.clone()));
        let written = async {
            while taste::read(home.dir.path()) != light {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(Duration::from_secs(10), written).await.unwrap();
        program.engine.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn picture_survives_a_restart() {
        let home = Home::new();
        let picture = |update| match update {
            Update::Picture(picture) => Some(picture.to_vec()),
            _ => None,
        };
        for number in [1, 2] {
            let program = start(&home, &[]);
            let mut link = program.engine.attach();
            order(&link, Command::Picture(vec![number; 1000]));
            // The one before it may come first.
            let new = |update| picture(update).filter(|picture| picture[0] == number);
            assert_eq!(hear(&mut link, new).await, [number; 1000]);
            // It is not kept in memory, so another window reads it anew.
            let mut link = program.engine.attach();
            assert_eq!(hear(&mut link, picture).await, [number; 1000]);
            program.engine.stop();
            let program = start(&home, &[]);
            let mut link = program.engine.attach();
            assert_eq!(hear(&mut link, picture).await, [number; 1000]);
            drop(link);
            program.engine.stop();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn created_group_opens_and_is_there_after_a_restart() {
        let home = Home::new();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        create(&link);
        assert_eq!(words(&mut link).await.unwrap().split(' ').count(), 24);
        let created = group(&mut link).await;
        assert_eq!(created.name, "Наши");
        assert_eq!(created.channels[0].name, "общий");
        let me = &created.people[0];
        assert!(me.id == created.me && me.name == "Аня" && me.admin && me.online);
        let channel = created.channels[0].id;
        send(&link, channel, "привет");
        assert_eq!(message(&mut link).await.text.unwrap(), "привет");
        program.engine.stop();

        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        assert!(group(&mut link).await == created);
        order(&link, Command::Load { channel, count: 0 });
        let (messages, whole) = page(&mut link).await;
        assert_eq!(messages[0].text.as_deref(), Some("привет"));
        assert!(whole);
    }

    /// The words if they come before the group.
    async fn words(link: &mut Link) -> Option<String> {
        hear(link, |update| match update {
            Update::Words(words) => Some(Some(words)),
            Update::Group(_) => Some(None),
            _ => None,
        })
        .await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn words_are_shown_at_every_start_until_they_are_written_down() {
        let home = Home::new();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        create(&link);
        let first = words(&mut link).await.unwrap();
        // Closed without an answer.
        let mut link = program.engine.attach();
        assert_eq!(words(&mut link).await.as_ref(), Some(&first));
        order(&link, Command::WordsSeen { written: false });
        let mut link = program.engine.attach();
        assert_eq!(words(&mut link).await, None, "asked to wait");
        program.engine.stop();

        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        assert_eq!(words(&mut link).await, Some(first));
        order(&link, Command::WordsSeen { written: true });
        let mut link = program.engine.attach();
        assert_eq!(words(&mut link).await, None);
        program.engine.stop();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        assert_eq!(words(&mut link).await, None, "still on the computer");
        program.engine.stop();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn friends_message_reaches_the_window_and_the_notices() {
        let home = Home::new();
        let (mut program, mut link, borya, channel) = two_friends(&home).await;
        borya.send(channel, "ты тут?", None).await.unwrap();
        assert_eq!(message(&mut link).await.text.unwrap(), "ты тут?");
        assert_eq!(unread(&mut link).await, 1);
        let news = notice(&mut program).await;
        assert_eq!((&*news.author, &*news.text), ("Боря", "ты тут?"));
        assert_eq!((&*news.channel_name, news.count), ("общий", 1));

        // She looks at the channel now, so nothing is news.
        order(&link, Command::Look(Some(channel)));
        assert_eq!(unread(&mut link).await, 0);
        borya.send(channel, "вижу", None).await.unwrap();
        assert_eq!(message(&mut link).await.text.unwrap(), "вижу");
        order(&link, Command::Look(None));
        borya.send(channel, "ушла?", None).await.unwrap();
        assert_eq!(message(&mut link).await.text.unwrap(), "ушла?");
        assert_eq!(notice(&mut program).await.text, "ушла?");
    }

    /// The history on the disk is always a bit ahead of what the window has
    /// heard about.
    #[tokio::test(flavor = "multi_thread")]
    async fn every_message_of_a_quick_friend_is_told_about() {
        let home = Home::new();
        let (mut program, _link, borya, channel) = two_friends(&home).await;
        for n in 1..=100 {
            borya.send(channel, &n.to_string(), None).await.unwrap();
        }
        let mut told = 0;
        while told < 100 {
            let news = notice(&mut program).await;
            told += news.count;
            assert_eq!(news.text, told.to_string());
        }
        assert_eq!(told, 100);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_comes_after_she_has_looked_away_is_news() {
        let home = Home::new();
        let (mut program, mut link, borya, channel) = two_friends(&home).await;
        for n in 0..30 {
            order(&link, Command::Look(Some(channel)));
            for _ in 0..10 {
                borya.send(channel, "вижу", None).await.unwrap();
            }
            message(&mut link).await;
            order(&link, Command::Look(None));
            let last = format!("ушла? {n}");
            for text in ["эй", "ты тут?", &last] {
                borya.send(channel, text, None).await.unwrap();
            }
            let mut told = 0;
            loop {
                let news = notice(&mut program).await;
                told += news.count;
                if news.text == last {
                    break;
                }
            }
            // The new window hears how many messages are unread now.
            link = program.engine.attach();
            assert_eq!(unread(&mut link).await, told);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn edited_and_own_messages_are_not_news() {
        let home = Home::new();
        let (mut program, mut link, borya, channel) = two_friends(&home).await;
        let id = borya.send(channel, "превет", None).await.unwrap();
        assert_eq!(notice(&mut program).await.text, "превет");
        borya.edit(id, "привет").await.unwrap();
        send(&link, channel, "и тебе");
        while message(&mut link).await.text.as_deref() != Some("и тебе") {}
        borya.send(channel, "конец", None).await.unwrap();
        assert_eq!(notice(&mut program).await.text, "конец");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn closing_the_window_does_not_lose_a_message() {
        let home = Home::new();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        create(&link);
        let channel = group(&mut link).await.channels[0].id;
        for n in 0..20 {
            send(&link, channel, &n.to_string());
        }
        drop(link);
        let mut link = program.engine.attach();
        order(&link, Command::Load { channel, count: 0 });
        assert_eq!(page(&mut link).await.0.len(), 20);
        send(&link, channel, "последнее");
        drop(link);
        program.engine.stop();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        order(&link, Command::Load { channel, count: 0 });
        let last = page(&mut link).await.0.pop().unwrap();
        assert_eq!(last.text.unwrap(), "последнее");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn older_messages_come_by_page() {
        let home = Home::new();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        create(&link);
        let channel = group(&mut link).await.channels[0].id;
        for n in 0..250 {
            send(&link, channel, &n.to_string());
        }
        order(&link, Command::Load { channel, count: 0 });
        let (mut all, mut whole) = page(&mut link).await;
        let mut pages = 1;
        while !whole {
            let before = all[0].order();
            order(&link, Command::Older { channel, before });
            let (mut older, last) = page(&mut link).await;
            older.append(&mut all);
            (all, whole, pages) = (older, last, pages + 1);
        }
        let texts: Vec<_> = all.into_iter().filter_map(|m| m.text).collect();
        assert_eq!(texts, (0..250).map(|n| n.to_string()).collect::<Vec<_>>());
        assert_eq!(pages, 3);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn failures_are_explained() {
        let home = Home::new();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        let (bad, name) = ("aravan://join/???".into(), "Аня".into());
        order(&link, Command::Join { link: bad, name });
        let trouble = hear(&mut link, |update| match update {
            Update::Outside { trouble } => trouble,
            _ => None,
        });
        assert!(trouble.await.contains("Ссылка"));
        // A second try is possible.
        create(&link);
        let channel = group(&mut link).await.channels[0].id;
        send(&link, channel, &"я".repeat(20_000));
        let failed = hear(&mut link, |update| match update {
            Update::Failed { draft, text } => Some((draft, text)),
            _ => None,
        });
        let (draft, text) = failed.await;
        assert_eq!(draft, Some(1));
        assert!(text.contains("длинн"), "{text}");

        // The same folder cannot be used twice.
        let second = start(&home, &[]);
        let mut link = second.engine.attach();
        let why = hear(&mut link, |update| match update {
            Update::Broken(why) => Some(why),
            _ => None,
        });
        assert!(why.await.contains("уже запущен"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn replies_quote_and_avatars_arrive() {
        let home = Home::new();
        let (_program, mut link, borya, channel) = two_friends(&home).await;
        let id = borya.send(channel, "во сколько?", None).await.unwrap();
        borya.send(channel, "ау", Some(id)).await.unwrap();
        let reply = loop {
            if let Some(reply) = message(&mut link).await.reply {
                break reply;
            }
        };
        assert_eq!(reply.text.as_deref(), Some("во сколько?"));
        assert!(reply.author == Some(borya.user()));

        borya.set_avatar(Some(b"picture".to_vec())).await.unwrap();
        loop {
            let group = group(&mut link).await;
            let mut people = group.people.into_iter();
            let borya = people.find(|person| person.name == "Боря").unwrap();
            if let Some(avatar) = borya.avatar {
                assert_eq!(&*avatar.data, b"picture");
                break;
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn channel_from_a_notice_is_shown_in_the_next_window() {
        let home = Home::new();
        let program = start(&home, &[]);
        let mut link = program.engine.attach();
        create(&link);
        let channel = group(&mut link).await.channels[0].id;
        order(&link, Command::AddChannel("игры".into()));
        let shown = |update| match update {
            Update::Show(channel) => Some(channel),
            _ => None,
        };
        assert!(hear(&mut link, shown).await != channel);
        drop(link);
        // Let the engine notice that the window is gone.
        tokio::time::sleep(Duration::from_millis(100)).await;
        program.engine.show(channel);
        let mut link = program.engine.attach();
        assert!(hear(&mut link, shown).await == channel);
    }
}
