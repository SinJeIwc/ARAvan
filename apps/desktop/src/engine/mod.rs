//! Owns the core and works without a window. A window may come and go: when it
//! comes, it is told everything it has to show.

mod booth;
mod cinema;
mod files;
mod household;
mod links;
mod pages;
mod porter;
mod renewal;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

use aravan_core::unread::names;
use aravan_core::view::{self, Message as Said};
use aravan_core::{Config, Core, CoreError, CoreEvent, Others};
use aravan_protocol::{
    BlobHash, ChannelId, ChannelKind, ChannelLook, DeviceId, EventId, Role, UserId,
};
use aravan_ui::link::{
    Avatar, Channel, Command, Group, Link, Message, Person, Question, Reaction, Reply, Room,
    Unread, Update,
};
use aravan_ui::words;
use aravan_words::{explain, trouble};
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::sync::watch;
use tokio::task::JoinSet;

use self::booth::{Booth, Rumour};
use self::cinema::{Cinema, How, News as Showing};
use self::files::{Cargo, Taken};
pub use self::porter::Errand;
use self::porter::{Asker, Parcel, Porter};
pub use self::renewal::Source;
use self::renewal::{Renewal, Word};
use crate::autostart::Autostart;
use crate::diary::{self, Diary};
use crate::fingers::Fingers;
use crate::taste::Keeper;

/// How many events to handle at once: after a month away there are thousands,
/// and the window needs only the outcome.
const BATCH: usize = 500;
/// Friends have written, and the person does not see it.
#[derive(Clone, PartialEq, Eq)]
pub struct Notice {
    pub channel: ChannelId,
    pub channel_name: String,
    pub author: String,
    pub text: String,
    /// How many messages have come, this one being the last, or the last of
    /// those that call the person.
    pub count: usize,
    /// It calls the person by name or answers them.
    pub called: bool,
}

/// Where the engine tells what has to be done outside of the window.
pub struct Reports {
    pub notices: UnboundedSender<Notice>,
    pub errands: UnboundedSender<Errand>,
    pub air: watch::Sender<Air>,
}

/// What goes to the friends right now, with a window or without one.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Air {
    pub in_a_room: bool,
    pub shows: bool,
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
        fingers: Arc<dyn Fingers>,
        downloads: PathBuf,
        diary: Diary,
        versions: Option<Source>,
        reports: Reports,
    ) -> std::io::Result<Engine> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let (requests, inbox) = mpsc::unbounded_channel();
        // Its clock belongs to the runtime.
        let renewal = {
            let _inside = runtime.enter();
            Renewal::new(versions)
        };
        let worker = Worker {
            renewal,
            taste: Keeper::new(&config.data_dir),
            booth: Booth::new(&config.data_dir, fingers),
            cinema: Cinema::default(),
            porter: Porter::new(&config.data_dir, downloads, diary, reports.errands),
            checks: JoinSet::new(),
            owed: match diary::has_crashed(&config.data_dir) {
                true => vec![words::household::HAS_CRASHED.into()],
                false => vec![],
            },
            config,
            autostart,
            notices: reports.notices,
            air: reports.air,
            window: None,
            state: State::Outside(None),
            events: None,
            entering: JoinSet::new(),
            has_group: false,
            refused_by: HashSet::new(),
            seen: None,
            show: None,
            words_wait: false,
            unread: HashMap::new(),
            typing: vec![],
            avatars: HashMap::new(),
            people: vec![],
            cargo: Cargo::default(),
            taken: vec![],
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

/// Skips those that were called off. May be dropped halfway and called again.
async fn next<T: 'static>(tasks: &mut JoinSet<T>) -> T {
    loop {
        match tasks.join_next().await {
            Some(Ok(done)) => return done,
            Some(Err(_)) => {}
            None => return std::future::pending().await,
        }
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
    air: watch::Sender<Air>,
    porter: Porter,
    /// Of the network.
    checks: JoinSet<()>,
    /// Troubles that happened without a window.
    owed: Vec<String>,
    window: Option<Window>,
    state: State,
    events: Option<broadcast::Receiver<CoreEvent>>,
    entering: JoinSet<Result<Core, CoreError>>,
    /// The person has gone to the first screen, and their group is still here.
    has_group: bool,
    /// Friends who do not talk to this computer.
    refused_by: HashSet<DeviceId>,
    /// The channel that is before the eyes of the person.
    seen: Option<ChannelId>,
    /// The channel to open as soon as there is a window.
    show: Option<ChannelId>,
    /// The person has asked to be shown the 24 words another time.
    words_wait: bool,
    unread: HashMap<ChannelId, Unread>,
    /// Who is writing, as the window knows it.
    typing: Vec<(ChannelId, UserId)>,
    avatars: HashMap<BlobHash, Arc<[u8]>>,
    /// Everybody in the group, to find their names in texts.
    people: Vec<view::Person>,
    cargo: Cargo,
    taken: Vec<Taken>,
    booth: Booth,
    cinema: Cinema,
    renewal: Renewal,
}

enum Next {
    Request(Option<Request>),
    Command(Option<Command>),
    Event(Result<CoreEvent, RecvError>),
    Entered(Box<Result<Core, CoreError>>),
    /// See [`Porter::done`].
    Carried(Option<String>),
    /// It is time to write down how the person likes the window.
    Taste,
    Rumour(Rumour),
    Showing(Showing),
    Version(Word),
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
                Some(trouble) = self.porter.done() => Next::Carried(trouble),
                rumour = self.booth.rumour() => Next::Rumour(rumour),
                news = self.cinema.news() => Next::Showing(news),
                word = self.renewal.word() => Next::Version(word),
                event = events => Next::Event(event),
            };
            match next {
                Next::Request(Some(Request::Attach(window))) => {
                    self.finish_commands().await;
                    self.seen = None;
                    self.cargo = Cargo::default();
                    self.typing = vec![];
                    self.booth.change_window(self.core().as_deref());
                    self.cinema.change_window();
                    self.window = Some(window);
                    self.tell(Update::Version(env!("CARGO_PKG_VERSION").into()));
                    self.tell_news();
                    self.tell(Update::Sets(self.taste.sets()));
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
                    self.booth.change_window(self.core().as_deref());
                    self.cinema.change_window();
                }
                Next::Event(event) => self.react(event).await,
                Next::Rumour(rumour) => self.hear_rumour(rumour).await,
                Next::Showing(news) => self.hear_from_the_cinema(news).await,
                Next::Version(word) => self.hear_about_versions(word),
                Next::Taste => self.keep_the_taste(),
                Next::Carried(trouble) => {
                    self.owed.extend(trouble);
                    self.tell_what_is_owed();
                }
                Next::Entered(result) => {
                    match *result {
                        Ok(core) => self.enter(core).await,
                        Err(e) => {
                            self.state = State::Outside(Some(explain(&e)));
                            self.look_for_a_group().await;
                        }
                    }
                    self.tell_everything().await;
                }
            }
        }
        self.finish_commands().await;
        self.keep_the_taste();
        self.entering.shutdown().await;
        self.renewal.finish().await;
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
        // The history is ours, so there is no other program that needs it.
        self.porter.clean();
        self.has_group = false;
        self.refused_by.clear();
        self.booth.hush(&core);
        self.state = State::Inside(Arc::new(core));
    }

    async fn leave(&mut self) {
        self.events = None;
        self.taken.clear();
        self.porter.finish().await;
        self.checks.shutdown().await;
        self.booth.finish().await;
        self.cinema.finish().await;
        self.air.send_replace(Air::default());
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
            State::Inside(core) => {
                let core = core.clone();
                self.tell_words();
                self.tell_group().await;
                self.tell(Update::Unread(self.unread.clone()));
                self.tell_autostart();
                self.tell_what_to_show();
                self.tell_what_is_owed();
                self.tell_who_types(&core).await;
                if let Err(e) = self.tell_about_rooms(&core).await {
                    self.tell(Update::Trouble(explain(&e)));
                }
            }
            State::Outside(trouble) => self.tell(Update::Outside {
                trouble: trouble.clone(),
                has_group: self.has_group,
            }),
            State::Entering => self.tell(Update::Busy),
            State::Broken(why) => self.tell(Update::Broken(why.clone())),
        }
    }

    async fn tell_about_rooms(&mut self, core: &Core) -> Result<(), CoreError> {
        self.tell_sound(core).await?;
        self.tell_volumes(core).await?;
        self.tell_viewers(core).await?;
        self.tell_voice(core).await
    }

    fn tell_what_is_owed(&mut self) {
        if self.window.is_some() {
            for text in std::mem::take(&mut self.owed) {
                self.tell(Update::Failed { draft: None, text });
            }
        }
    }

    async fn tell_who_types(&mut self, core: &Core) {
        // It is not worth a complaint.
        let typing = core.who_types().await.unwrap_or_default();
        if typing != self.typing {
            self.tell(Update::Typing(typing.clone()));
            self.typing = typing;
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
        self.people = core.people().await?;
        let juniors = core.juniors().await?;
        for person in self.people.clone() {
            let avatar = match person.avatar {
                Some(hash) => self.avatar(core, hash).await?,
                None => None,
            };
            people.push(Person {
                id: person.user,
                name: person.name,
                admin: person.role == Role::Admin,
                is_under_us: juniors.contains(&person.user),
                suspended: person.suspended,
                online: person.user == core.user() || online.contains(&person.user),
                avatar,
                look: person.look,
            });
        }
        let (mut channels, mut rooms) = (vec![], vec![]);
        for channel in core.channels().await? {
            let (id, name) = (channel.id, channel.name);
            match channel.kind {
                ChannelKind::Text => channels.push(Channel {
                    id,
                    name,
                    muted: channel.muted,
                }),
                ChannelKind::Voice => rooms.push(Room { id, name }),
            }
        }
        Ok(Group {
            name: core.group_name().await?,
            me: core.user(),
            channels,
            rooms,
            people,
            gone: household::gone(core).await?,
            standing: self.standing(core).await?,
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
            Command::Sets(sets) => {
                if self.taste.write_sets(&sets).is_err() {
                    self.tell(Update::Trouble(words::look::NOT_KEPT.into()));
                }
                return;
            }
            Command::Picture(picture) => {
                if self.taste.hang(&picture).is_err() {
                    self.tell(Update::Trouble(words::look::PICTURE_NOT_KEPT.into()));
                }
                return self.tell(Update::Picture(picture.into()));
            }
            Command::FetchNews => return self.fetch_the_version(),
            Command::Restart => return self.put_on_the_version(),
            Command::ReleasePage => return self.show_the_release(),
            _ => {}
        }
        let draft = match &command {
            // Those with files are answered when the files have been copied.
            Command::Send { draft, files, .. } if files.is_empty() => Some(*draft),
            Command::Edit { draft, .. } => Some(*draft),
            _ => None,
        };
        let is_profile = matches!(
            command,
            Command::SetName(_) | Command::Wear(_) | Command::Avatar(_)
        );
        match self.carry_out(command).await {
            Ok(()) => {
                if let Some(draft) = draft {
                    self.tell(Update::Sent { draft });
                }
            }
            Err(e) if is_profile => self.tell(Update::ProfileFailed(explain(&e))),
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
            Command::Autostart(_)
            | Command::Taste(_)
            | Command::Sets(_)
            | Command::Picture(_)
            | Command::FetchNews
            | Command::Restart
            | Command::ReleasePage => {}
            Command::Look(channel) => {
                self.seen = channel;
                if let Some(channel) = channel {
                    core.mark_read(channel).await?;
                    self.count_unread(&core).await?;
                }
            }
            Command::Load { channel, count } => self.last_page(&core, channel, count).await?,
            Command::Older { channel, before } => self.older_page(&core, channel, before).await?,
            Command::Newer { channel, after } => self.newer_page(&core, channel, after).await?,
            Command::Around { channel, message } => {
                self.page_around(&core, channel, message).await?;
            }
            Command::Search {
                words,
                channel,
                before,
            } => self.search(&core, words, channel, before).await?,
            Command::Typing(channel) => core.typing(channel),
            Command::Mute { channel, muted } => {
                core.mute(channel, muted).await?;
                self.tell_group().await;
            }
            Command::Send {
                draft,
                channel,
                text,
                reply_to,
                files,
            } => {
                if files.is_empty() {
                    core.send(channel, &text, reply_to).await?;
                    return Ok(());
                }
                let parcel = Parcel {
                    draft,
                    channel,
                    text,
                    reply_to,
                    files,
                };
                self.porter.send(core, parcel, self.asker());
            }
            Command::Edit { id, text, .. } => core.edit(id, &text).await?,
            Command::Delete(id) => core.delete(id).await?,
            Command::React {
                message,
                emoji,
                put,
            } => core.react(message, &emoji, put).await?,
            Command::Fetch(file) => self.fetch(&core, file).await?,
            Command::Take(file) => self.take(&core, file).await?,
            Command::Stop(file) => self.stop_file(&core, file).await?,
            Command::LookInside(path) => self.porter.look_inside(path, self.asker()),
            Command::See(picture) => self.see(&core, picture).await?,
            Command::Save {
                file,
                name,
                folder,
                then,
            } => {
                let file = files::named(file, name);
                self.porter.save(core, file, folder, then, self.asker());
            }
            Command::Check(file) => self.porter.check(core, file, self.asker()),
            Command::Block(file) => core.block_file(file).await?,
            Command::AddChannel(name) => {
                let usual = ChannelLook::default();
                let channel = core.add_channel(&name, ChannelKind::Text, usual).await?;
                self.tell_group().await;
                self.tell(Update::Show(channel));
            }
            Command::AddRoom(name) => {
                let usual = ChannelLook::default();
                core.add_channel(&name, ChannelKind::Voice, usual).await?;
                self.tell_group().await;
            }
            Command::RenameChannel { channel, name } => {
                let mut known = core.channels().await?.into_iter();
                let known = known.find(|known| known.id == channel);
                let look = known.map(|known| known.look).unwrap_or_default();
                core.change_channel(channel, &name, look).await?;
            }
            Command::DeleteChannel(channel) => core.delete_channel(channel).await?,
            Command::SetName(name) => core.set_name(&name).await?,
            Command::Enter(room) => self.enter_the_room(core, room),
            Command::Leave => self.leave_the_room(core),
            Command::Hush { muted, deaf } => self.hush(&core, muted, deaf).await?,
            Command::Sound(sound) => self.change_sound(core, sound),
            Command::AskDevices => self.look_for_devices(core),
            Command::AskPaths => self.tell_paths(&core).await?,
            Command::CheckNetwork => self.check_network(core),
            Command::AskSpace => self.tell_space(&core).await?,
            Command::GiveSpace(bytes) => {
                core.set_file_limit(bytes).await?;
                self.tell_space(&core).await?;
            }
            Command::LoadByItself(what) => self.load_by_itself(&core, what).await?,
            Command::SaveDiary => {
                let data = self.config.data_dir.clone();
                self.porter.save_diary(core, data, self.asker());
            }
            Command::ChooseKey(wants) => self.choose_the_key(&core, wants).await?,
            Command::Talk(is_held) => self.hold_the_button(&core, is_held),
            Command::Volume { friend, volume } => core.set_volume(friend, volume).await?,
            Command::Screens => self.look_for_screens(core),
            Command::ShowScreen {
                which,
                sharp,
                lines,
                fps,
                sound,
            } => {
                let how = How {
                    sharp,
                    lines,
                    fps,
                    sound,
                };
                self.show_screen(core, which, how)?;
            }
            Command::StopScreen => self.stop_screen(core),
            Command::Watch(whom) => self.watch(core, whom),
            Command::WatchVolume(volume) => self.set_film_volume(volume),
            Command::Avatar(picture) => core.set_avatar(picture).await?,
            Command::Wear(look) => core.set_look(look).await?,
            Command::SetAdmin { user, admin } => {
                let role = if admin { Role::Admin } else { Role::Member };
                core.set_role(user, role).await?;
            }
            Command::Suspend { user, suspended } => core.suspend(user, suspended).await?,
            Command::Remove(user) => core.remove(user).await?,
            Command::AskInvites => self.tell_invites(&core).await?,
            Command::CancelInvite(invite) => {
                core.cancel_invite(invite).await?;
                self.tell_invites(&core).await?;
            }
            Command::AskDecisions(by) => self.tell_decisions(&core, by).await?,
            Command::Disown { by, decision } => {
                household::disown(&core, by, decision, None).await?;
            }
            Command::Swear { deed, words } => self.swear(&core, deed, &words).await,
            Command::StartOver => {
                drop(core);
                self.start_over().await;
            }
            // Nobody has left.
            Command::GoBack => {}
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

    fn asker(&self) -> Asker {
        self.window.as_ref().map(|window| window.updates.clone())
    }

    /// Looking for friends takes a while, so it goes on by itself.
    fn get_in(&mut self, command: Command) {
        if !matches!(self.state, State::Outside(_)) {
            return;
        }
        let config = copy(&self.config);
        // The person has decided to go on without the group that is here.
        let instead = self.has_group;
        match command {
            Command::Create { group, name } => {
                self.entering.spawn(async move {
                    match instead {
                        true => Core::create_instead(config, &group, &name).await,
                        false => Core::create(config, &group, &name).await,
                    }
                });
            }
            Command::Join { link, name } => {
                self.entering.spawn(async move {
                    match instead {
                        true => Core::join_instead(config, &link, &name).await,
                        false => Core::join(config, &link, &name).await,
                    }
                });
            }
            Command::GoBack => {
                let open = async move { Core::open(config).await?.ok_or(CoreError::Unknown) };
                self.entering.spawn(open);
            }
            Command::Recover { phrase, link } => {
                let others = Others::Gone;
                let recover = async move { Core::recover(config, &phrase, &link, others).await };
                self.entering.spawn(recover);
            }
            _ => return,
        }
        self.state = State::Entering;
        self.tell(Update::Busy);
    }

    // ---------- news ----------

    async fn react(&mut self, first: Result<CoreEvent, RecvError>) {
        let Some(core) = self.core() else {
            return;
        };
        let mut next = Some(first);
        let mut said = vec![];
        let (mut people, mut presence, mut everything) = (false, false, false);
        let mut viewers = false;
        let (mut files, mut all_files) = (HashSet::new(), false);
        for _ in 0..BATCH {
            let Some(event) = next else { break };
            match event {
                Ok(CoreEvent::Message(id)) => remember(&mut said, id, true),
                Ok(CoreEvent::MessageChanged(id)) => remember(&mut said, id, false),
                Ok(CoreEvent::GroupChanged) => everything = true,
                Ok(CoreEvent::PeerConnected(friend)) => {
                    self.refused_by.remove(&friend);
                    people = true;
                }
                Ok(CoreEvent::PeerDisconnected(_)) => people = true,
                Ok(CoreEvent::NotWelcome(friend)) => {
                    self.refused_by.insert(friend);
                    people = true;
                }
                Ok(CoreEvent::Presence) => presence = true,
                Ok(CoreEvent::Viewers) => viewers = true,
                Ok(CoreEvent::File(file)) => {
                    files.insert(file);
                }
                Ok(CoreEvent::Files) => all_files = true,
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
        if (!files.is_empty() || all_files || everything)
            && let Err(e) = self.put_away(&core).await
        {
            self.tell(Update::Trouble(explain(&e)));
        }
        let seats = presence || people || everything;
        if seats && let Err(e) = self.tell_voice(&core).await {
            self.tell(Update::Trouble(explain(&e)));
        }
        if self.window.is_none() {
            return;
        }
        // Whoever has just written is not writing any more.
        if seats {
            self.tell_who_types(&core).await;
        }
        if (viewers || everything)
            && let Err(e) = self.tell_viewers(&core).await
        {
            self.tell(Update::Trouble(explain(&e)));
        }
        // After the messages, or the window would not know what they are.
        let mut told = self.files_moved(&core, files).await;
        if all_files || everything {
            told = told.and(self.look_at_files(&core).await);
        }
        if let Err(e) = told {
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
        let mut news: HashMap<ChannelId, News> = HashMap::new();
        let mut last_seen = None;
        let channels = match said.is_empty() {
            true => vec![],
            false => core.channels().await?,
        };
        for Heard { id, is_new } in said {
            let Some((channel, message)) = core.message(id).await? else {
                continue;
            };
            if self.window.is_some() {
                self.tell_files_of(core, std::slice::from_ref(&message));
                let message = shown(core, &self.people, message.clone()).await?;
                self.tell(Update::Message {
                    channel,
                    message,
                    new: is_new,
                });
            }
            if !is_new {
                continue;
            }
            if self.seen == Some(channel) {
                last_seen = Some(id);
                continue;
            }
            // The core has the same rule for its own notices.
            let called = message.mentions.contains(&core.user());
            let is_muted = channels.iter().any(|c| c.id == channel && c.muted);
            if message.author == core.user() || message.text.is_none() || is_muted && !called {
                continue;
            }
            let new = News {
                last: message,
                count: 1,
                called,
            };
            match news.remove(&channel) {
                None => news.insert(channel, new),
                Some(known) => news.insert(channel, known.and(new)),
            };
        }
        match (self.seen, last_seen) {
            // The window shows the whole channel anew.
            (Some(channel), _) if everything => core.mark_read(channel).await?,
            (_, Some(message)) => core.mark_read_up_to(message).await?,
            _ => {}
        }
        for (id, news) in news {
            let name = channels.iter().find(|channel| channel.id == id);
            let _ = self.notices.send(Notice {
                channel: id,
                channel_name: name.map(|channel| channel.name.clone()).unwrap_or_default(),
                author: name_of(core, news.last.author).await?,
                text: files::in_words(&news.last),
                count: news.count,
                called: news.called,
            });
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

/// What to tell a person about one channel.
struct News {
    last: Said,
    count: usize,
    called: bool,
}

impl News {
    /// A call is worth more than whatever was said after it.
    fn and(self, other: News) -> News {
        let count = self.count + other.count;
        let called = self.called || other.called;
        let value = |news: &News| (news.called, news.last.at);
        let last = match value(&self) < value(&other) {
            true => other.last,
            false => self.last,
        };
        News {
            last,
            count,
            called,
        }
    }
}

/// Remembers every message once, even if it was changed right away.
fn remember(said: &mut Vec<Heard>, id: EventId, is_new: bool) {
    match said.iter_mut().find(|heard| heard.id == id) {
        Some(heard) => heard.is_new |= is_new,
        None => said.push(Heard { id, is_new }),
    }
}

async fn unread(core: &Core) -> Result<HashMap<ChannelId, Unread>, CoreError> {
    let unread = core.unread().await?.into_iter();
    let told = unread.map(|(id, unread)| {
        let unread = Unread {
            messages: unread.messages,
            mentions: unread.mentions,
        };
        (id, unread)
    });
    Ok(told.collect())
}

async fn name_of(core: &Core, user: UserId) -> Result<String, CoreError> {
    let people = core.people().await?;
    let person = people.into_iter().find(|person| person.user == user);
    Ok(person.map_or_else(|| aravan_core::view::short_id(&user), |person| person.name))
}

async fn shown(core: &Core, people: &[view::Person], said: Said) -> Result<Message, CoreError> {
    let reply = match said.reply_to {
        None => None,
        Some(to) => {
            let found = core.message(to).await?.map(|(_, message)| message);
            Some(Reply {
                to,
                author: found.as_ref().map(|message| message.author),
                text: found.and_then(|message| {
                    let is_there = message.text.is_some();
                    is_there.then(|| files::in_words(&message))
                }),
            })
        }
    };
    let called = said.text.as_deref().map(|text| names(text, people));
    let mut called: Vec<_> = called.into_iter().flatten().map(|(at, _)| at).collect();
    // Two friends may have one name.
    called.dedup();
    let reactions = said.reactions.into_iter().map(|reaction| Reaction {
        emoji: reaction.emoji,
        by: reaction.by,
    });
    Ok(Message {
        id: said.id,
        author: said.author,
        at: said.at,
        text: said.text,
        edited: said.edited,
        reply,
        files: said.files.into_iter().map(files::told).collect(),
        reactions: reactions.collect(),
        names: called,
        to_me: said.mentions.contains(&core.user()),
    })
}

fn copy(config: &Config) -> Config {
    Config {
        data_dir: config.data_dir.clone(),
        keys: config.keys.clone(),
        sound: config.sound.clone(),
        screens: config.screens.clone(),
        computer: config.computer.clone(),
        net: config.net.clone(),
    }
}

#[cfg(test)]
mod tests;
