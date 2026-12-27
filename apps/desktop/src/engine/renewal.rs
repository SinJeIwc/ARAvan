//! New versions of the program: finds them, fetches one if the person wants it,
//! and puts it on. Nothing happens without being asked for.

use std::path::{Path, PathBuf};
use std::time::Duration;

use aravan_ui::link::{News, Step, Update};
use aravan_ui::words;
use aravan_updates::{Found, Home, Part, Shelf, Shop, Trouble, home, page, target};
use semver::Version;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep_until};

use super::{Errand, Worker};

/// The start of the program is busy enough without it.
const FIRST_LOOK: Duration = Duration::from_secs(30);
const NEXT_LOOK: Duration = Duration::from_secs(6 * 60 * 60);

/// Where new versions come from and what they take the place of.
#[derive(Clone)]
pub struct Source {
    pub shop: Shop,
    /// Where a version waits for the next start.
    pub shelf: PathBuf,
    /// `None` if somebody else looks after the program.
    pub place: Option<PathBuf>,
    pub target: &'static str,
    pub running: Version,
    /// How soon to ask about news.
    pub first_look: Duration,
}

impl Source {
    /// `None` where new versions are nobody's business.
    pub fn here(data: &Path) -> Option<Source> {
        Some(Source {
            shop: Shop::github()?,
            shelf: data.join("update"),
            place: match Home::find() {
                Home::Alone(place) if home::can_change(&place) => Some(place),
                _ => None,
            },
            target: target()?,
            running: env!("CARGO_PKG_VERSION").parse().ok()?,
            first_look: FIRST_LOOK,
        })
    }

    /// The place of the program, where the version that has been waiting is
    /// now. `None` if none has.
    pub fn put_on(&self) -> std::io::Result<Option<&Path>> {
        let Some(place) = self.place.as_deref() else {
            return Ok(None);
        };
        let shelf = Shelf::new(self.shelf.clone());
        let Some(ready) = shelf.take(self.shop.keys(), self.target, &self.running) else {
            return Ok(None);
        };
        let version = &ready.release.version;
        tracing::info!("putting on version {version}");
        let done = ready.put_on(place);
        // Once is enough: if the new version does not start, the person brings
        // the old one back, and it must stay.
        let _ = shelf.clear();
        done.inspect_err(|e| tracing::warn!("version {version} could not be put on: {e}"))?;
        Ok(Some(place))
    }
}

pub struct Renewal {
    source: Option<Source>,
    news: Option<(Found, Step)>,
    next_look: Instant,
    works: JoinSet<()>,
    says: UnboundedSender<Word>,
    said: UnboundedReceiver<Word>,
}

/// What has become of the work.
pub enum Word {
    Found(Found),
    Coming(u8),
    /// Or what to tell the person.
    Fetched(Result<(), &'static str>),
    /// The new version has taken the place of this one.
    PutOn(PathBuf),
    NotPutOn,
}

impl Renewal {
    pub fn new(source: Option<Source>) -> Renewal {
        let (says, said) = mpsc::unbounded_channel();
        let soon = source
            .as_ref()
            .map_or(NEXT_LOOK, |source| source.first_look);
        Renewal {
            source,
            news: None,
            next_look: Instant::now() + soon,
            works: JoinSet::new(),
            says,
            said,
        }
    }

    /// May be dropped halfway and called again.
    pub async fn word(&mut self) -> Word {
        loop {
            tokio::select! {
                Some(word) = self.said.recv() => return word,
                () = sleep_until(self.next_look), if self.source.is_some() => {
                    self.next_look = Instant::now() + NEXT_LOOK;
                    self.look();
                }
            }
        }
    }

    fn look(&mut self) {
        while self.works.try_join_next().is_some() {}
        let Some(source) = self.source.clone() else {
            return;
        };
        let says = self.says.clone();
        self.works.spawn(async move {
            // The program from before the last update has surely ended by now.
            if let Some(place) = &source.place {
                home::tidy(place);
            }
            match source.shop.look(&source.running).await {
                Ok(Some(found)) if found.release.part(source.target).is_some() => {
                    let _ = says.send(Word::Found(found));
                }
                Ok(_) => {}
                // There may simply be no internet. The person has asked for
                // nothing, so there is nothing to tell them.
                Err(e) => tracing::info!("no news about new versions: {e}"),
            }
        });
    }

    fn step(&self) -> Option<Step> {
        self.news.as_ref().map(|(_, step)| *step)
    }

    fn fetch(&mut self) {
        let (Some(source), Some((found, step @ Step::Offered))) = (&self.source, &mut self.news)
        else {
            return;
        };
        *step = Step::Coming(0);
        let (source, found, says) = (source.clone(), found.clone(), self.says.clone());
        self.works.spawn(async move {
            let done = fetch(&source, &found, &says).await;
            let done = done.map_err(|e| {
                tracing::warn!("the new version did not come: {e}");
                e.explain()
            });
            let _ = says.send(Word::Fetched(done));
        });
    }

    /// Returns false if there is nothing to put on, or it is being done.
    fn put_on(&mut self) -> bool {
        let (Some(source), Some(Step::Ready)) = (self.source.clone(), self.step()) else {
            return false;
        };
        self.set(Step::Changing);
        let says = self.says.clone();
        self.works.spawn_blocking(move || {
            let word = match source.put_on() {
                Ok(Some(place)) => Word::PutOn(place.into()),
                _ => Word::NotPutOn,
            };
            let _ = says.send(word);
        });
        true
    }

    fn set(&mut self, new: Step) {
        if let Some((_, step)) = &mut self.news {
            *step = new;
        }
    }

    pub async fn finish(&mut self) {
        self.works.shutdown().await;
    }
}

async fn fetch(source: &Source, found: &Found, says: &UnboundedSender<Word>) -> Result<(), Lost> {
    let part = found.release.part(source.target).ok_or(Lost::Part)?;
    let mut told = 0;
    let heard = |bytes: u64| {
        let percent = percent(bytes, part);
        if std::mem::replace(&mut told, percent) != percent {
            let _ = says.send(Word::Coming(percent));
        }
    };
    let bytes = source.shop.fetch(found, part, heard).await?;
    let (shelf, sealed, part) = (
        Shelf::new(source.shelf.clone()),
        found.sealed.clone(),
        part.clone(),
    );
    let kept = tokio::task::spawn_blocking(move || shelf.keep(&sealed, &part, &bytes));
    Ok(kept.await.map_err(std::io::Error::other)??)
}

fn percent(bytes: u64, part: &Part) -> u8 {
    let percent = bytes.saturating_mul(100) / part.size.max(1);
    // The last one is for the disk.
    percent.min(99) as u8
}

#[derive(Debug, thiserror::Error)]
enum Lost {
    #[error("there is no program for this computer in it")]
    Part,
    #[error(transparent)]
    Shop(#[from] Trouble),
    #[error("the disk: {0}")]
    Disk(#[from] std::io::Error),
}

impl Lost {
    fn explain(&self) -> &'static str {
        match self {
            Lost::Shop(Trouble::Network(_) | Trouble::Silence) => words::news::NOT_FETCHED,
            Lost::Shop(_) | Lost::Part => words::news::NOT_THAT,
            Lost::Disk(_) => words::news::NOT_KEPT,
        }
    }
}

impl Worker {
    pub(super) fn tell_news(&self) {
        let Some((found, step)) = &self.renewal.news else {
            return;
        };
        self.tell(Update::News(News {
            version: found.release.version.to_string(),
            about: found.release.news.clone(),
            step: *step,
        }));
    }

    pub(super) fn hear_about_versions(&mut self, word: Word) {
        let renewal = &mut self.renewal;
        match word {
            Word::Found(found) => {
                let is_known =
                    |(known, _): &(Found, Step)| known.release.version == found.release.version;
                // While one is on its way, the next one can wait.
                if renewal.news.as_ref().is_some_and(is_known)
                    || matches!(renewal.step(), Some(Step::Coming(_) | Step::Changing))
                {
                    return;
                }
                let can_change = renewal.source.as_ref().is_some_and(|s| s.place.is_some());
                let step = match can_change {
                    true => Step::Offered,
                    false => Step::ByHand,
                };
                renewal.news = Some((found, step));
            }
            Word::Coming(percent) => renewal.set(Step::Coming(percent)),
            Word::Fetched(Ok(())) => renewal.set(Step::Ready),
            Word::Fetched(Err(why)) => {
                renewal.set(Step::Offered);
                self.tell(Update::Trouble(why.into()));
            }
            Word::PutOn(place) => return self.porter.run(Errand::Restart(place)),
            Word::NotPutOn => {
                renewal.set(Step::ByHand);
                self.tell(Update::Trouble(words::news::NOT_PUT_ON.into()));
            }
        }
        self.tell_news();
    }

    pub(super) fn fetch_the_version(&mut self) {
        self.renewal.fetch();
        self.tell_news();
    }

    pub(super) fn put_on_the_version(&mut self) {
        if self.renewal.put_on() {
            self.tell_news();
        }
    }

    pub(super) fn show_the_release(&self) {
        if let Some((found, _)) = &self.renewal.news {
            self.porter
                .run(Errand::Browse(page(&found.release.version)));
        }
    }
}
