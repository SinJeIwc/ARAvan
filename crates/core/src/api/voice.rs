//! Voice rooms, and who is writing right now.

use std::collections::HashMap;
use std::time::Duration;

use aravan_media::sound::Devices;
use aravan_media::trial::Stage;
use aravan_protocol::{ChannelId, DeviceId, Reject, UserId};

use super::{Core, CoreError};
use crate::journal::{Journal, JournalError};
use crate::net::blocking;
use crate::room::{Seated, VoiceSettings};

impl Core {
    /// Opens the microphone and the speakers. If we are in another room, we
    /// leave it.
    pub async fn join_room(&self, channel: ChannelId) -> Result<(), CoreError> {
        let me = self.node.device();
        let read = move |journal: &mut Journal| {
            if journal.suspended_devices().contains(&me) {
                return Err(JournalError::Rejected(Reject::Suspended));
            }
            let is_there = journal.has_room(&channel)?;
            Ok((is_there, journal.voice_settings()?, journal.volumes()?))
        };
        let (is_there, settings, volumes) = self.read(read).await?;
        if !is_there {
            return Err(CoreError::Unknown);
        }
        let hub = self.node.hub();
        Ok(hub.enter_room(channel, settings, volumes).await?)
    }

    /// Opens the microphone for a voice note. Says whether it began: it does
    /// not while we sit in a room, because the call holds the microphone
    /// there, and whoever sits in a room can simply speak.
    pub async fn start_a_note(&self) -> Result<bool, CoreError> {
        let read = |journal: &mut Journal| journal.voice_settings();
        let settings = self.read(read).await?;
        Ok(self.node.hub().start_a_note(settings).await)
    }

    /// How long the note has been going, for the window to show.
    pub fn note_so_far(&self) -> Option<Duration> {
        self.node.hub().note_so_far()
    }

    /// Closes the microphone and hands back the file, ready to go as an
    /// attachment. `None` when nothing was said into it.
    pub async fn finish_a_note(&self) -> Option<Vec<u8>> {
        self.node.hub().finish_a_note().await
    }

    /// Closes the microphone on a note that is already as long as a note may
    /// be, and keeps what was said until the person sends or drops it. Says
    /// how long it is; `None` when there was nothing to keep.
    pub async fn hold_a_note(&self) -> Option<Duration> {
        self.node.hub().hold_a_note().await
    }

    /// How long a note that is already said is.
    pub fn note_said(&self) -> Option<Duration> {
        self.node.hub().note_said()
    }

    /// Throws the note away without sending it.
    pub fn drop_a_note(&self) {
        self.node.hub().drop_a_note();
    }

    pub async fn leave_room(&self) {
        self.node.hub().leave_room().await;
    }

    /// Everyone in every room, as far as we are connected with them.
    pub async fn rooms(&self) -> Result<Vec<Seated>, CoreError> {
        let mut seats = self.node.hub().seats();
        seats.sort_by_key(|(device, seat)| (seat.channel, *device));
        let find = move |journal: &mut Journal| {
            let mut seated = vec![];
            for (device, seat) in seats {
                let Some(user) = journal.owner(&device) else {
                    continue;
                };
                if journal.has_room(&seat.channel)? {
                    seated.push(Seated {
                        channel: seat.channel,
                        user,
                        device,
                        muted: seat.muted,
                        deaf: seat.deaf,
                        screen: seat.screen,
                    });
                }
            }
            Ok(seated)
        };
        self.read(find).await
    }

    /// Nobody hears us. Works outside of a room too, for the next one.
    pub fn set_muted(&self, muted: bool) {
        self.node.hub().set_muted(muted);
    }

    /// We do not hear anyone, and nobody hears us.
    pub fn set_deaf(&self, deaf: bool) {
        self.node.hub().set_deaf(deaf);
    }

    /// The person holds the key to talk, or has let it go. Changes nothing if
    /// they did not choose [`VoiceSettings::hold_to_talk`].
    pub fn hold_to_talk(&self, held: bool) {
        self.node.hub().voices.hold_to_talk(held);
    }

    /// How loud everyone in our room is right now, from 0 to 1. Cheap enough
    /// to ask for every picture on the screen.
    pub fn loudness(&self) -> Vec<(DeviceId, f32)> {
        self.node.hub().voices.loudness(self.node.device())
    }

    /// How strong our own voice is, from 0 to 1, also when it is below
    /// [`VoiceSettings::threshold`]. `None` if the microphone is not open.
    pub fn level(&self) -> Option<f32> {
        self.node.hub().voices.level()
    }

    /// Listens for a few seconds, to play it back the way friends would hear
    /// it. It stays open until [`Core::end_trial`] or until we go to a room.
    /// In a room nothing happens, the microphone is busy.
    pub async fn begin_trial(&self) -> Result<(), CoreError> {
        let settings = self.voice_settings().await?;
        self.node.hub().begin_trial(settings).await;
        Ok(())
    }

    /// The person has said enough.
    pub fn listen_to_trial(&self) {
        self.node.hub().voices.listen_to_trial();
    }

    pub fn trial(&self) -> Option<Stage> {
        self.node.hub().voices.trial()
    }

    pub async fn end_trial(&self) {
        self.node.hub().end_trial().await;
    }

    pub async fn voice_settings(&self) -> Result<VoiceSettings, CoreError> {
        self.read(|journal| journal.voice_settings()).await
    }

    /// In the middle of a call too.
    pub async fn set_voice_settings(&self, settings: VoiceSettings) -> Result<(), CoreError> {
        let settings = settings.allowed();
        let keep = settings.clone();
        self.read(move |journal| journal.set_voice_settings(&keep))
            .await?;
        Ok(self.node.hub().change_voice(settings).await?)
    }

    pub async fn sound_devices(&self) -> Devices {
        let sound = self.node.hub().voices.sound.clone();
        blocking(move || sound.devices()).await
    }

    /// Friends who are played louder or quieter than they speak.
    pub async fn volumes(&self) -> Result<HashMap<UserId, f32>, CoreError> {
        self.read(|journal| journal.volumes()).await
    }

    /// 1 is as loud as they speak, 0 is silence. Only for us.
    pub async fn set_volume(&self, user: UserId, volume: f32) -> Result<(), CoreError> {
        let volume = self
            .read(move |journal| journal.set_volume(&user, volume))
            .await?;
        self.node.hub().change_volume(user, volume).await;
        Ok(())
    }

    /// The person has pressed a key. Friends see it for a few seconds, or
    /// until the message is sent.
    pub fn typing(&self, channel: ChannelId) {
        self.node.hub().typing(channel);
    }

    /// Everyone but ourselves.
    pub async fn who_types(&self) -> Result<Vec<(ChannelId, UserId)>, CoreError> {
        let (me, typing) = (self.user(), self.node.hub().who_types());
        let find = move |journal: &mut Journal| {
            let owned = |(device, channel)| Some((channel, journal.owner(&device)?));
            let mut typing: Vec<_> = typing.into_iter().filter_map(owned).collect();
            // They may sit at another computer, and friends at two at once.
            typing.retain(|(_, user)| *user != me);
            typing.sort();
            typing.dedup();
            Ok(typing)
        };
        self.read(find).await
    }
}
