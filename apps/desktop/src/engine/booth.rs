//! Voice rooms: what the window has to know about them.

use aravan_core::{Core, CoreError};
use aravan_ui::link::{Seat, Shows, Update, Voice};

use super::Worker;

#[derive(Default)]
pub struct Booth {
    muted: bool,
    deaf: bool,
    /// What the window knows already.
    told: Option<Voice>,
}

impl Booth {
    /// A new window knows nothing.
    pub fn forget(&mut self) {
        self.told = None;
    }
}

impl Worker {
    pub async fn tell_voice(&mut self, core: &Core) -> Result<(), CoreError> {
        let voice = Voice {
            device: core.node().device(),
            muted: self.booth.muted,
            deaf: self.booth.deaf,
            seats: seats(core).await?,
        };
        if self.booth.told.as_ref() != Some(&voice) {
            self.tell(Update::Voice(voice.clone()));
            self.booth.told = Some(voice);
        }
        Ok(())
    }

    pub async fn hush(&mut self, core: &Core, muted: bool, deaf: bool) -> Result<(), CoreError> {
        (self.booth.muted, self.booth.deaf) = (muted, deaf);
        core.set_muted(muted);
        core.set_deaf(deaf);
        self.tell_voice(core).await
    }
}

async fn seats(core: &Core) -> Result<Vec<Seat>, CoreError> {
    let seated = core.rooms().await?.into_iter();
    let seats = seated.map(|seated| Seat {
        room: seated.channel,
        user: seated.user,
        device: seated.device,
        muted: seated.muted,
        deaf: seated.deaf,
        shows: seated.screen.map(|screen| Shows {
            sound: screen.sound,
        }),
    });
    Ok(seats.collect())
}
