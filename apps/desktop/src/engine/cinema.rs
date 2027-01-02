//! Showing the screen and watching that of a friend.

use std::sync::Arc;
use std::time::Duration;

use aravan_core::screen::{Look, Painted, Picture, Plan, ScreenError, Source, Watching};
use aravan_core::{Core, CoreError};
use aravan_protocol::DeviceId;
use aravan_ui::link::{Exhibit, Film, Quality, Update, Viewer};
use aravan_ui::words;
use aravan_words::explain;
use gpui_kit::RenderImage;
use tokio::sync::watch;
use tokio::task::{JoinSet, spawn_blocking};
use tokio::time::{Instant, sleep_until};

use super::porter::Asker;
use super::{Worker, next};

/// Nobody tells us when the quality for a viewer has changed.
const LOOK_AT_VIEWERS: Duration = Duration::from_secs(1);

pub struct Cinema {
    /// What the person chooses from, as the window knows it.
    found: Vec<Source>,
    /// The cameras, in their own list: the window shows them apart from the
    /// screens, and a number means nothing without saying which list it is in.
    cameras: Vec<Source>,
    /// As the window knows them.
    viewers: Vec<Viewer>,
    looked: Instant,
    /// The screens and the cameras are looked for in their own task sets. The
    /// window asks for both at once, and one search must never cut the other
    /// one short.
    search: JoinSet<Result<Found, CoreError>>,
    cameras_search: JoinSet<Result<Found, CoreError>>,
    /// The system asks the person, who may think for minutes.
    question: JoinSet<Result<Show, CoreError>>,
    film: JoinSet<()>,
    volume: watch::Sender<f32>,
    /// So many pictures in a second the monitor shows.
    fps: watch::Sender<Option<u32>>,
}

/// What the person wants to show, and how.
pub struct Show {
    source: Source,
    how: How,
}

#[derive(Clone, Copy)]
pub struct How {
    pub sharp: bool,
    pub lines: u32,
    pub fps: u32,
    pub sound: bool,
}

pub enum News {
    Found(Result<Found, CoreError>),
    Chosen(Result<Show, CoreError>),
    Viewers,
}

/// What a search came back with. Cameras and screens both show pictures and
/// go the same way from here on, so only the list they belong to differs.
pub struct Found {
    pub cameras: bool,
    pub sources: Vec<Source>,
}

impl Default for Cinema {
    fn default() -> Cinema {
        Cinema {
            found: vec![],
            cameras: vec![],
            viewers: vec![],
            looked: Instant::now(),
            search: JoinSet::new(),
            cameras_search: JoinSet::new(),
            question: JoinSet::new(),
            film: JoinSet::new(),
            volume: watch::Sender::new(1.0),
            fps: watch::Sender::new(None),
        }
    }
}

impl Cinema {
    /// There is nowhere to show a film any more, and a new window knows
    /// nothing.
    pub fn change_window(&mut self) {
        self.film.abort_all();
        self.found = vec![];
        self.cameras = vec![];
        self.viewers = vec![];
    }

    /// Comes back when there is something to do, and maybe never.
    pub async fn news(&mut self) -> News {
        let is_watched = !self.viewers.is_empty();
        tokio::select! {
            found = next(&mut self.search) => News::Found(found),
            found = next(&mut self.cameras_search) => News::Found(found),
            chosen = next(&mut self.question) => News::Chosen(chosen),
            () = sleep_until(self.looked + LOOK_AT_VIEWERS), if is_watched => News::Viewers,
        }
    }

    /// Lets the core go.
    pub async fn finish(&mut self) {
        self.film.shutdown().await;
        self.search.shutdown().await;
        self.cameras_search.shutdown().await;
        self.question.shutdown().await;
    }
}

impl Worker {
    pub fn look_for_screens(&mut self, core: Arc<Core>) {
        self.cinema.search.abort_all();
        let search = async move {
            let sources = core.screens().await?;
            Ok(Found {
                cameras: false,
                sources,
            })
        };
        self.cinema.search.spawn(search);
    }

    /// Asks the person for the camera first where the system wants asking. A
    /// refusal is an empty list: there is nothing we can show.
    pub fn look_for_cameras(&mut self, core: Arc<Core>) {
        self.cinema.cameras_search.abort_all();
        let search = async move {
            let sources = match core.ask_for_the_camera().await {
                true => core.cameras().await,
                false => vec![],
            };
            Ok(Found {
                cameras: true,
                sources,
            })
        };
        self.cinema.cameras_search.spawn(search);
    }

    pub fn show_camera(
        &mut self,
        core: Arc<Core>,
        which: usize,
        how: How,
    ) -> Result<(), CoreError> {
        let source = self.cinema.cameras.get(which).cloned();
        let source = source.ok_or(ScreenError::Gone)?;
        self.show(core, Show { source, how });
        Ok(())
    }

    pub fn show_screen(
        &mut self,
        core: Arc<Core>,
        which: Option<usize>,
        how: How,
    ) -> Result<(), CoreError> {
        let Some(which) = which else {
            let ask = async move {
                let source = core.pick_screen().await?;
                Ok(Show { source, how })
            };
            self.cinema.question.spawn(ask);
            return Ok(());
        };
        let source = self.cinema.found.get(which).cloned();
        let source = source.ok_or(ScreenError::Gone)?;
        self.show(core, Show { source, how });
        Ok(())
    }

    fn show(&mut self, core: Arc<Core>, show: Show) {
        let asker = self.asker();
        self.booth.later(async move {
            let how = show.how;
            let plan = Plan {
                look: match how.sharp {
                    true => Look::Sharp,
                    false => Look::Smooth,
                },
                lines: how.lines,
                fps: how.fps,
            };
            let has_sound = core.show_screen(&show.source, plan, how.sound).await?;
            if how.sound && !has_sound {
                answer(&asker, Update::Trouble(words::screen::NO_SOUND.into()));
            }
            Ok(())
        });
    }

    pub fn stop_screen(&mut self, core: Arc<Core>) {
        self.booth.later(async move {
            core.stop_screen().await;
            Ok(())
        });
    }

    pub async fn hear_from_the_cinema(&mut self, news: News) {
        let Some(core) = self.core() else { return };
        let told = match news {
            News::Found(Ok(found)) => {
                let shown = found.sources.iter().map(exhibit).collect();
                match found.cameras {
                    true => {
                        self.cinema.cameras = found.sources;
                        self.tell(Update::Cameras(shown));
                    }
                    false => {
                        self.cinema.found = found.sources;
                        self.tell(Update::Screens(shown));
                    }
                }
                Ok(())
            }
            News::Chosen(Ok(show)) => {
                self.show(core, show);
                Ok(())
            }
            News::Viewers => self.tell_viewers(&core).await,
            News::Found(Err(e)) | News::Chosen(Err(e)) => Err(e),
        };
        if let Err(e) = told {
            self.tell(Update::Trouble(explain(&e)));
        }
    }

    pub async fn tell_viewers(&mut self, core: &Core) -> Result<(), CoreError> {
        self.cinema.looked = Instant::now();
        if self.window.is_none() {
            return Ok(());
        }
        let viewers = core.viewers().await?.into_iter().map(|viewer| Viewer {
            user: viewer.user,
            picture: viewer.picture.as_ref().map(quality),
        });
        let viewers: Vec<_> = viewers.collect();
        if viewers != self.cinema.viewers {
            self.tell(Update::Viewers(viewers.clone()));
            self.cinema.viewers = viewers;
        }
        Ok(())
    }

    pub fn watch(&mut self, core: Arc<Core>, whom: Option<DeviceId>) {
        self.cinema.film.abort_all();
        let Some(of) = whom else { return };
        self.cinema.volume.send_replace(1.0);
        let volume = self.cinema.volume.subscribe();
        let mut fps = self.cinema.fps.subscribe();
        let (screen, pictures) = watch::channel(None);
        self.tell(Update::Film(Film { of, pictures }));
        let asker = self.asker();
        self.cinema.film.spawn(async move {
            let monitor = *fps.borrow_and_update();
            match core.watch(of, monitor).await {
                Ok(watching) => {
                    // The program may be closed before the film is over.
                    drop(core);
                    play(watching, screen, (volume, fps)).await;
                }
                Err(e) => answer(
                    &asker,
                    Update::Failed {
                        draft: None,
                        text: explain(&e),
                    },
                ),
            }
        });
    }

    pub fn set_film_volume(&self, volume: f32) {
        self.cinema.volume.send_replace(volume);
    }

    pub fn set_monitor(&self, fps: Option<u32>) {
        self.cinema.fps.send_replace(fps);
    }
}

type Projector = watch::Sender<Option<Arc<RenderImage>>>;

async fn play(
    mut watching: Watching,
    screen: Projector,
    (mut volume, mut fps): (watch::Receiver<f32>, watch::Receiver<Option<u32>>),
) {
    loop {
        tokio::select! {
            picture = watching.picture() => {
                let Some(picture) = picture else { return };
                // Takes a few milliseconds, and the messages must not wait.
                let Ok(drawn) = spawn_blocking(move || draw(&picture)).await else { return };
                screen.send_replace(drawn);
            }
            Ok(()) = volume.changed() => watching.set_volume(*volume.borrow_and_update()),
            Ok(()) = fps.changed() => watching.set_fps(*fps.borrow_and_update()),
            // The window is closed or watches something else.
            () = screen.closed() => return,
        }
    }
}

fn draw(picture: &Picture) -> Option<Arc<RenderImage>> {
    Film::picture(picture.width(), picture.height(), picture.to_bgra())
}

fn answer(asker: &Asker, update: Update) {
    if let Some(asker) = asker {
        let _ = asker.send(update);
    }
}

fn exhibit(source: &Source) -> Exhibit {
    Exhibit {
        is_window: source.is_window,
        title: source.title.clone(),
        app: source.app.clone(),
        pixels: (source.width, source.height),
    }
}

fn quality(painted: &Painted) -> Quality {
    Quality {
        width: painted.width,
        height: painted.height,
        fps: painted.fps,
    }
}
