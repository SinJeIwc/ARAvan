//! Showing a screen in a voice room, and watching one.

use aravan_media::screen::{Plan, ScreenError, Source};
use aravan_protocol::DeviceId;

use super::{Core, CoreError};
use crate::journal::Journal;
use crate::net::{Watching, blocking, random_take};
use crate::screen::Viewer;

impl Core {
    /// The screens and windows that can be shown. Empty where only the system
    /// may ask, see [`Core::pick_screen`].
    pub async fn screens(&self) -> Result<Vec<Source>, CoreError> {
        let screens = self.node.hub().shows.screens.clone();
        Ok(blocking(move || screens.list()).await?)
    }

    /// The cameras of this computer, the system's own first. A camera is a
    /// source like a screen, so showing one goes the same way: see
    /// [`Core::show_screen`].
    pub async fn cameras(&self) -> Vec<Source> {
        let screens = self.node.hub().shows.screens.clone();
        blocking(move || screens.cameras()).await
    }

    /// Asks the person for the camera where the system wants asking, and
    /// waits. Says whether we may look.
    pub async fn ask_for_the_camera(&self) -> bool {
        let screens = self.node.hub().shows.screens.clone();
        blocking(move || screens.ask_for_the_camera()).await
    }

    /// Lets the system ask the person what to show.
    pub async fn pick_screen(&self) -> Result<Source, CoreError> {
        let screens = self.node.hub().shows.screens.clone();
        Ok(blocking(move || screens.pick()).await?)
    }

    /// Everyone in our room can watch it from now on. Costs next to nothing
    /// until someone does. Says whether they hear the computer too, which not
    /// every system allows.
    pub async fn show_screen(
        &self,
        source: &Source,
        plan: Plan,
        with_sound: bool,
    ) -> Result<bool, CoreError> {
        let hub = self.node.hub();
        let shown = hub.show_screen(source.clone(), plan, with_sound, random_take()?);
        shown.await?.ok_or(CoreError::NotInRoom)
    }

    pub async fn stop_screen(&self) {
        self.node.hub().stop_screen().await;
    }

    /// Who watches our screen, and what they get.
    pub async fn viewers(&self) -> Result<Vec<Viewer>, CoreError> {
        let viewers = self.node.hub().shows.viewers();
        let find = move |journal: &mut Journal| {
            let known = |(device, picture)| {
                let user = journal.owner(&device)?;
                Some(Viewer {
                    user,
                    device,
                    picture,
                })
            };
            let mut viewers: Vec<_> = viewers.into_iter().filter_map(known).collect();
            viewers.sort_by_key(|viewer| (viewer.user, viewer.device));
            Ok(viewers)
        };
        self.read(find).await
    }

    /// Watches the screen of someone in our room, see
    /// [`crate::room::Seated::screen`]. Our monitor shows `fps` pictures in a
    /// second, if anybody knows.
    pub async fn watch(&self, device: DeviceId, fps: Option<u32>) -> Result<Watching, CoreError> {
        let hub = self.node.hub();
        let screens = hub.shows.screens.clone();
        // The first time it takes a moment.
        let codecs = blocking(move || screens.codecs()).await;
        if codecs.is_empty() {
            return Err(ScreenError::Missing.into());
        }
        let screen = hub.seat(&device).and_then(|seat| seat.screen);
        let take = screen.ok_or(CoreError::Unknown)?.take;
        if hub.shows_us(&device, take) != Some(true) {
            return Err(CoreError::NotInRoom);
        }
        Ok(hub.watch(device, take, codecs, fps))
    }
}
