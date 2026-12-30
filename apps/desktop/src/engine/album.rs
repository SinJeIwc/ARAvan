//! The album on its way to the window, and photos on their way to the album.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use aravan_core::files::{Attached, Choice};
use aravan_core::{Core, CoreError, Keeping, Shot, Source, album};
use aravan_protocol::{BlobHash, ChannelId, EventId, StoryCard, Taken, UserId};
use aravan_ui::link::{self, Adding, AlbumSpace, Chosen, PhotoChange, Update, Where};
use aravan_ui::words;
use aravan_words::explain;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until, timeout};

use super::news::name_of;
use super::{Notice, Subject, Worker, files, next};

/// While a hundred photos are coming, the window hears about them so often.
const BREATH: Duration = Duration::from_millis(333);
/// A friend who sorts their photos for an hour calls everybody once in a while.
const CALLS: Duration = Duration::from_secs(10 * 60);
/// So many photos are looked at together. More would leave nothing for a game.
const LOOKERS: usize = 4;
/// All previews of a batch are in the memory until the person has decided.
const MOST: usize = 500;
/// How long the end of the program waits for a batch.
const PATIENCE: Duration = Duration::from_secs(60);

pub struct Gallery {
    pub channel: Option<ChannelId>,
    /// Photos that this computer has heard about.
    known: HashSet<EventId>,
    told: Instant,
    /// When to tell about the album again.
    due: Option<Instant>,
    /// When these friends have called the last time.
    called: HashMap<UserId, Instant>,
    /// What the person is about to add.
    shots: BTreeMap<u64, Shot>,
    count: u64,
    looks: JoinSet<(u64, String, Result<Shot, CoreError>)>,
    lookers: Arc<Semaphore>,
    batches: JoinSet<()>,
    /// One batch after another.
    turn: Arc<Mutex<()>>,
    adding: Adding,
    steps: UnboundedSender<Step>,
    inbox: UnboundedReceiver<Step>,
}

/// What has become of one photo of a batch.
pub enum Step {
    Added,
    Failed(String),
}

pub enum Word {
    /// It is time to tell about the album.
    Album,
    Looked(u64, String, Box<Result<Shot, CoreError>>),
    Step(Step),
}

struct Batch {
    stories: Vec<StoryCard>,
    shots: Vec<(Shot, Chosen)>,
    wash: bool,
}

impl Default for Gallery {
    fn default() -> Gallery {
        let (steps, inbox) = mpsc::unbounded_channel();
        Gallery {
            channel: None,
            known: HashSet::new(),
            told: Instant::now(),
            due: None,
            called: HashMap::new(),
            shots: BTreeMap::new(),
            count: 0,
            looks: JoinSet::new(),
            lookers: Arc::new(Semaphore::new(LOOKERS)),
            batches: JoinSet::new(),
            turn: Arc::default(),
            adding: Adding::default(),
            steps,
            inbox,
        }
    }
}

impl Gallery {
    /// Something in the album has changed.
    pub fn hear(&mut self) {
        let due = self.told + BREATH;
        self.due.get_or_insert(due.max(Instant::now()));
    }

    pub async fn word(&mut self) -> Word {
        let due = async {
            match self.due {
                Some(due) => sleep_until(due).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            Some(step) = self.inbox.recv() => Word::Step(step),
            (id, name, shot) = next(&mut self.looks) => Word::Looked(id, name, Box::new(shot)),
            () = due => Word::Album,
        }
    }

    /// Returns those that nobody here has seen yet.
    fn hear_of<'a>(&mut self, photos: &'a [album::Photo]) -> Vec<&'a album::Photo> {
        let mut new = vec![];
        for photo in photos {
            let copies = photo.copies.iter().map(|(id, _)| *id);
            let all = std::iter::once(photo.id).chain(copies);
            let known = all.filter(|id| !self.known.insert(*id));
            if known.count() == 0 {
                new.push(photo);
            }
        }
        new
    }

    /// The person does not look at them any more.
    pub fn forget_shots(&mut self) {
        self.looks = JoinSet::new();
        self.shots.clear();
    }

    fn look(&mut self, core: &Arc<Core>, source: Source, name: String) {
        self.count += 1;
        let (id, core, lookers) = (self.count, core.clone(), self.lookers.clone());
        self.looks.spawn(async move {
            let _turn = lookers.acquire_owned().await;
            let shot = core.examine(source).await;
            (id, name, shot)
        });
    }

    /// Without the group there is nothing to put them into.
    pub async fn finish(&mut self) {
        self.forget_shots();
        let mut batches = std::mem::take(&mut self.batches);
        let all = async { while batches.join_next().await.is_some() {} };
        if timeout(PATIENCE, all).await.is_err() {
            batches.shutdown().await;
        }
        *self = Gallery::default();
    }
}

impl Worker {
    /// What is here when the program starts is not news.
    pub(super) async fn learn_the_album(&mut self, core: &Core) {
        if let Ok(Some(album)) = core.album().await {
            self.gallery.hear_of(&album.photos);
            self.gallery.channel = Some(album.channel);
        }
    }

    pub(super) async fn hear_about_the_album(&mut self, word: Word) {
        let Some(core) = self.core() else { return };
        match word {
            Word::Album => self.tell_album(&core).await,
            Word::Step(step) => self.count_step(step),
            Word::Looked(id, name, shot) => {
                let left = self.gallery.looks.len();
                let shots = vec![looked(id, name, &shot)];
                if let Ok(shot) = *shot {
                    self.gallery.shots.insert(id, shot);
                }
                self.tell(Update::Shots { shots, left });
            }
        }
    }

    pub(super) async fn tell_album(&mut self, core: &Core) {
        self.gallery.due = None;
        self.gallery.told = Instant::now();
        if let Err(e) = self.try_tell_album(core).await {
            self.tell(Update::Trouble(explain(&e)));
        }
    }

    async fn try_tell_album(&mut self, core: &Core) -> Result<(), CoreError> {
        let album = core.album().await?;
        self.gallery.channel = album.as_ref().map(|album| album.channel);
        let Some(album) = album else {
            self.tell(Update::Album(None));
            return Ok(());
        };
        let new = self.gallery.hear_of(&album.photos);
        let is_seen = self.read_at_once(core).await? == Some(album.channel);
        if !is_seen && !album.muted {
            self.call_about(core, &album, &new).await?;
        }
        if self.window.is_some() {
            let files = album.photos.iter().flat_map(|photo| {
                let preview = photo.file.preview.into_iter();
                preview.chain([photo.file.hash])
            });
            self.tell_places(core, files.collect());
            let is_tight = core.album_size().is_tight;
            self.tell(Update::Album(Some(Arc::new(shown(album, is_tight)))));
        }
        Ok(())
    }

    /// One notice for a batch, however large it is.
    async fn call_about(
        &mut self,
        core: &Core,
        album: &album::Album,
        new: &[&album::Photo],
    ) -> Result<(), CoreError> {
        if !self.attention.may_call(core) {
            return Ok(());
        }
        let now = Instant::now();
        let called = &mut self.gallery.called;
        called.retain(|_, at| now.duration_since(*at) < CALLS);
        for photo in new.iter().filter(|photo| photo.author != core.user()) {
            if self.gallery.called.contains_key(&photo.author) {
                continue;
            }
            self.gallery.called.insert(photo.author, now);
            let mut stories = album.stories.iter();
            let story = stories.find(|story| Some(story.id) == photo.story);
            let _ = self.notices.send(Notice {
                channel: album.channel,
                channel_name: story.map_or_else(
                    || words::stories::STORIES.into(),
                    |story| story.card.name.clone(),
                ),
                author: name_of(core, photo.author).await?,
                text: String::new(),
                count: 1,
                called: false,
                about: Subject::Photos,
            });
        }
        Ok(())
    }

    fn count_step(&mut self, step: Step) {
        let adding = &mut self.gallery.adding;
        match step {
            Step::Added => adding.done += 1,
            Step::Failed(why) => {
                adding.failed += 1;
                if !adding.troubles.contains(&why) {
                    adding.troubles.push(why);
                }
            }
        }
        let adding = adding.clone();
        let is_over = adding.is_over();
        if is_over {
            self.gallery.adding = Adding::default();
            if self.window.is_none() {
                self.owed.extend(adding.troubles.iter().cloned());
            }
        }
        self.tell(Update::Adding(adding));
    }

    /// For a window that has just come.
    pub(super) fn tell_what_is_being_added(&self) {
        if self.gallery.adding.all > 0 {
            self.tell(Update::Adding(self.gallery.adding.clone()));
        }
    }

    pub(super) fn examine(&mut self, core: &Arc<Core>, paths: Vec<PathBuf>) {
        let mut paths = unfold(paths);
        let place = MOST.saturating_sub(self.gallery.looks.len() + self.gallery.shots.len());
        if paths.len() > place {
            paths.truncate(place);
            self.tell(Update::Trouble(words::stories::too_many(MOST)));
        }
        for path in paths {
            let name = path.file_name().unwrap_or_default();
            let name = name.to_string_lossy().into_owned();
            self.gallery.look(core, Source::Disk(path), name);
        }
        let left = self.gallery.looks.len();
        self.tell(Update::Shots {
            shots: vec![],
            left,
        });
    }

    pub(super) fn examine_file(&mut self, core: &Arc<Core>, file: BlobHash, name: String) {
        self.gallery.look(core, Source::Here(file), name);
    }

    pub(super) fn add_shots(
        &mut self,
        core: Arc<Core>,
        stories: Vec<StoryCard>,
        chosen: Vec<Chosen>,
        wash: bool,
    ) {
        let gallery = &mut self.gallery;
        let shots = chosen.into_iter();
        let shots = shots.filter_map(|it| Some((gallery.shots.remove(&it.shot)?, it)));
        let batch = Batch {
            stories,
            shots: shots.collect(),
            wash,
        };
        gallery.forget_shots();
        if batch.shots.is_empty() {
            return;
        }
        gallery.adding.all += batch.shots.len();
        let (steps, turn) = (gallery.steps.clone(), gallery.turn.clone());
        gallery.batches.spawn(async move {
            let _turn = turn.lock().await;
            add(&core, batch, &steps).await;
        });
        self.tell_what_is_being_added();
    }

    pub(super) async fn add_story(
        &mut self,
        core: &Core,
        card: StoryCard,
    ) -> Result<(), CoreError> {
        let story = core.add_story(card).await?;
        self.tell_album(core).await;
        self.tell(Update::ShowStory(story));
        Ok(())
    }

    pub(super) async fn save_story(
        &mut self,
        core: Arc<Core>,
        story: Option<EventId>,
        folder: PathBuf,
    ) -> Result<(), CoreError> {
        let album = core.album().await?.ok_or(CoreError::NoStories)?;
        let name = album.stories.iter().find(|known| Some(known.id) == story);
        let name = name.map_or(words::stories::WITHOUT, |story| &story.card.name);
        let folder = folder.join(aravan_core::files::clean_name(name));
        let photos = album.photos.into_iter();
        let photos = photos.filter(|photo| photo.story == story);
        let files: Vec<Attached> = photos.map(|photo| photo.file).collect();
        let asker = self.asker();
        self.porter.save_all(core, files, folder, asker);
        Ok(())
    }

    /// Friends may take a while to answer.
    pub(super) fn ask_keepers(&mut self, core: Arc<Core>, file: BlobHash) {
        let asker = self.asker();
        self.checks.spawn(async move {
            let by = core.keepers(file).await.into_iter().collect();
            if let Some(asker) = asker {
                let _ = asker.send(Update::Keepers { file, by });
            }
        });
    }

    pub(super) async fn keep_originals(
        &mut self,
        core: &Core,
        originals: bool,
    ) -> Result<(), CoreError> {
        let keeping = match originals {
            true => Keeping::Originals,
            false => Keeping::Small,
        };
        core.set_keeping(keeping).await?;
        self.tell_space(core).await
    }
}

pub(super) async fn space(core: &Core) -> Result<AlbumSpace, CoreError> {
    let size = core.album_size();
    Ok(AlbumSpace {
        taken: size.taken,
        coming: size.coming,
        is_tight: size.is_tight,
        originals: core.keeping().await? == Keeping::Originals,
    })
}

pub(super) async fn change_photos(core: &Core, changes: Vec<PhotoChange>) -> Result<(), CoreError> {
    let changes = changes.into_iter();
    let changes = changes.map(|change| (change.photo, change.story, change.taken));
    core.change_photos(changes.collect()).await
}

pub(super) async fn delete_photos(core: &Core, photos: Vec<EventId>) -> Result<(), CoreError> {
    let mut deleted = Ok(());
    for photo in photos {
        match core.delete_photo(photo).await {
            // Somebody else was faster, and this is what we wanted.
            Ok(()) | Err(CoreError::Unknown) => {}
            Err(e) => deleted = Err(e),
        }
    }
    deleted
}

pub(super) async fn keep(core: &Core, file: BlobHash) -> Result<(), CoreError> {
    core.choose_file(file, Choice::Keep).await
}

async fn add(core: &Core, batch: Batch, steps: &UnboundedSender<Step>) {
    let mut made = vec![];
    for card in batch.stories {
        let story = core.add_story(card).await;
        made.push(story.map_err(|e| explain(&e)));
    }
    for (shot, chosen) in batch.shots {
        let story = match chosen.to {
            Where::Nowhere => Ok(None),
            Where::Story(story) => Ok(Some(story)),
            Where::New(n) => made.get(n).cloned().transpose(),
        };
        let added = match story {
            Ok(story) => {
                let added = core.add_photo(&shot, story, chosen.taken, batch.wash);
                added.await.map_err(|e| explain(&e))
            }
            Err(why) => Err(why),
        };
        let _ = steps.send(match added {
            Ok(_) => Step::Added,
            Err(why) => Step::Failed(why),
        });
    }
}

/// Whoever drops a folder means what is in it.
fn unfold(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut files = vec![];
    for path in paths {
        let Ok(folder) = std::fs::read_dir(&path) else {
            files.push(path);
            continue;
        };
        let inside = folder.flatten().map(|entry| entry.path());
        let mut inside: Vec<_> = inside.filter(|path| path.is_file()).collect();
        inside.sort();
        files.extend(inside);
    }
    files
}

fn looked(id: u64, name: String, shot: &Result<Shot, CoreError>) -> link::Shot {
    match shot {
        Ok(shot) => link::Shot {
            id,
            name: shot.name.clone(),
            trouble: None,
            taken: shot.facts.taken,
            seconds: shot.facts.seconds,
            plays: shot.facts.has_film,
            preview: shot.preview.clone(),
            pixels: shot.pixels,
        },
        Err(e) => link::Shot {
            id,
            name,
            trouble: Some(explain(e)),
            taken: Taken::Unknown,
            seconds: None,
            plays: false,
            preview: None,
            pixels: None,
        },
    }
}

fn shown(album: album::Album, is_tight: bool) -> link::Album {
    let stories = album.stories.into_iter().map(|story| link::Story {
        id: story.id,
        author: story.author,
        card: story.card,
        cover: story.cover,
        made_ms: story.made_ms,
    });
    let photos = album.photos.into_iter().map(|photo| link::Photo {
        id: photo.id,
        author: photo.author,
        added_ms: photo.at.ms,
        story: photo.story,
        file: files::told(photo.file),
        taken: photo.taken,
        seconds: photo.seconds,
        copies: photo.copies,
    });
    link::Album {
        channel: album.channel,
        muted: album.muted,
        author: album.author,
        stories: stories.collect(),
        photos: photos.collect(),
        strays: album.strays,
        is_tight,
    }
}

#[cfg(test)]
mod tests {
    use aravan_protocol::Hlc;

    use super::*;

    fn photo(id: u8, copies: &[u8]) -> album::Photo {
        let author = UserId([1; 32]);
        let copies = copies.iter().map(|id| (EventId([*id; 32]), author));
        album::Photo {
            id: EventId([id; 32]),
            author,
            at: Hlc::default(),
            story: None,
            file: Attached {
                hash: BlobHash([9; 32]),
                name: "море.jpg".into(),
                size: 1_000,
                mime: "image/jpeg".into(),
                preview: None,
                pixels: None,
                danger: None,
                pretends: false,
                blocked: false,
            },
            taken: Taken::Unknown,
            seconds: None,
            copies: copies.collect(),
        }
    }

    /// Friends may add the same photo, and only one of them is shown.
    #[tokio::test]
    async fn copy_of_a_known_photo_is_no_news() {
        let mut gallery = Gallery::default();
        let mut news = |photo| gallery.hear_of(&[photo]).len();
        assert_eq!(news(photo(1, &[2])), 1);
        assert_eq!(news(photo(2, &[])), 0, "the first one was deleted");
        assert_eq!(news(photo(3, &[2])), 0, "one was added earlier");
        assert_eq!(news(photo(3, &[])), 0);
        assert_eq!(news(photo(4, &[])), 1);
    }
}
