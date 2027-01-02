//! Owns the core and works without a window. A window may come and go: when it
//! comes, it is told everything it has to show.

mod album;
mod attention;
mod booth;
mod cinema;
mod files;
mod group;
mod household;
mod links;
mod news;
mod notes;
mod obey;
mod pages;
mod porter;
mod renewal;
mod speech;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

use aravan_core::speech::{Deaf, Stop};
use aravan_core::view;
use aravan_core::{Config, Core, CoreError, CoreEvent};
use aravan_protocol::{BlobHash, ChannelId, DeviceId, UserId};
use aravan_ui::link::{Command, Link, Unread, Update};
use aravan_ui::words;
use aravan_words::explain;
use tokio::sync::broadcast::{self, error::RecvError};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::sync::watch;
use tokio::task::JoinSet;

use self::album::{Gallery, Word as OfAlbum};
use self::attention::Attention;
use self::booth::{Booth, Rumour};
use self::cinema::{Cinema, News as Showing};
use self::files::{Cargo, Taken};
use self::news::unread;
pub use self::porter::Errand;
use self::porter::Porter;
pub use self::renewal::Source;
use self::renewal::{Renewal, Word};
use crate::autostart::Autostart;
use crate::diary::{self, Diary};
use crate::fingers::Fingers;
use crate::firewall::Firewall;
use crate::taste::Keeper;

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
    pub about: Subject,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Subject {
    Words,
    /// Somebody adds photos to the album. The name of the channel is that of
    /// the event then.
    Photos,
}

/// What the engine needs from the system it runs on.
pub struct Computer {
    pub autostart: Autostart,
    pub fingers: Arc<dyn Fingers>,
    pub firewall: Arc<dyn Firewall>,
    pub downloads: PathBuf,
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
    InFront(bool),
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
        computer: Computer,
        diary: Diary,
        versions: Option<Source>,
        reports: Reports,
    ) -> std::io::Result<Engine> {
        let Computer {
            autostart,
            fingers,
            firewall,
            downloads,
        } = computer;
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
            attention: Attention::new(fingers.clone()),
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
            firewall,
            notices: reports.notices,
            air: reports.air,
            warned: HashSet::new(),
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
            listening: HashMap::new(),
            heard: JoinSet::new(),
            // Its clock belongs to the runtime as well.
            gallery: {
                let _inside = runtime.enter();
                Gallery::default()
            },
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

    /// Whether the window is the one the person works in.
    pub fn set_in_front(&self, is_in_front: bool) {
        let _ = self.requests.send(Request::InFront(is_in_front));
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
    firewall: Arc<dyn Firewall>,
    notices: UnboundedSender<Notice>,
    air: watch::Sender<Air>,
    porter: Porter,
    /// Of the network.
    checks: JoinSet<()>,
    /// Troubles that happened without a window.
    owed: Vec<String>,
    /// What this window has heard about friends. Their computers go on calling,
    /// and nobody wants to read the same thing at every call.
    warned: HashSet<String>,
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
    /// The voice notes that are being read out right now, and the way to say
    /// that they are not needed any more.
    listening: HashMap<BlobHash, Stop>,
    heard: JoinSet<(BlobHash, Result<String, Deaf>)>,
    gallery: Gallery,
    attention: Attention,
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
    /// A voice note has been read out, or it could not be.
    Heard(BlobHash, Result<String, Deaf>),
    /// It is time to write down how the person likes the window.
    Taste,
    /// It is time to look whether the person is here.
    Attention,
    Rumour(Rumour),
    Showing(Showing),
    Album(OfAlbum),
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
                () = self.attention.due() => Next::Attention,
                Some(result) = self.entering.join_next() => match result {
                    Ok(result) => Next::Entered(Box::new(result)),
                    Err(_) => continue,
                },
                Some(trouble) = self.porter.done() => Next::Carried(trouble),
                Some(Ok((file, said))) = self.heard.join_next() => Next::Heard(file, said),
                rumour = self.booth.rumour() => Next::Rumour(rumour),
                news = self.cinema.news() => Next::Showing(news),
                word = self.renewal.word() => Next::Version(word),
                word = self.gallery.word() => Next::Album(word),
                event = events => Next::Event(event),
            };
            match next {
                Next::Request(Some(Request::Attach(window))) => {
                    self.finish_commands().await;
                    self.seen = None;
                    self.cargo = Cargo::default();
                    self.typing = vec![];
                    self.gallery.forget_shots();
                    self.warned.clear();
                    self.booth.change_window(self.core());
                    self.cinema.change_window();
                    self.window = Some(window);
                    self.tell(Update::Version(env!("CARGO_PKG_VERSION").into()));
                    self.tell_news();
                    self.tell(Update::Sets(self.taste.sets()));
                    self.tell_what_is_being_heard();
                    if let Some(picture) = self.taste.picture() {
                        self.tell(Update::Picture(picture.into()));
                    }
                    self.tell_everything().await;
                }
                Next::Request(Some(Request::Show(channel))) => {
                    self.show = Some(channel);
                    self.tell_what_to_show();
                }
                Next::Request(Some(Request::InFront(is))) => self.set_in_front(is).await,
                Next::Request(Some(Request::Stop) | None) => break,
                Next::Command(Some(command)) => self.obey(command).await,
                // The window is closed.
                Next::Command(None) => {
                    // A note lives in the field the person was speaking into,
                    // and that field has just gone. Nobody can send it now,
                    // and leaving it would hold the microphone open with the
                    // program out of sight.
                    if let Some(core) = self.core() {
                        self.drop_a_note(&core);
                    }
                    self.window = None;
                    self.seen = None;
                    self.gallery.forget_shots();
                    self.set_in_front(false).await;
                    self.booth.change_window(self.core());
                    self.cinema.change_window();
                }
                Next::Attention => self.look_for_the_person().await,
                Next::Event(event) => self.react(event).await,
                Next::Rumour(rumour) => self.hear_rumour(rumour).await,
                Next::Showing(news) => self.hear_from_the_cinema(news).await,
                Next::Version(word) => self.hear_about_versions(word),
                Next::Album(word) => self.hear_about_the_album(word).await,
                Next::Taste => self.keep_the_taste(),
                Next::Heard(file, said) => self.hear_the_end(file, said),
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
        self.learn_the_album(&core).await;
        self.state = State::Inside(Arc::new(core));
        self.look_for_the_person().await;
    }

    async fn leave(&mut self) {
        self.events = None;
        self.stop_listening().await;
        self.taken.clear();
        self.porter.finish().await;
        self.gallery.finish().await;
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

    fn tell(&self, update: Update) {
        if let Some(window) = &self.window {
            // It may have been closed a moment ago.
            let _ = window.updates.send(update);
        }
    }
}

fn copy(config: &Config) -> Config {
    Config {
        data_dir: config.data_dir.clone(),
        keys: config.keys.clone(),
        sound: config.sound.clone(),
        speech: config.speech.clone(),
        screens: config.screens.clone(),
        computer: config.computer.clone(),
        net: config.net.clone(),
    }
}

#[cfg(test)]
mod tests;
