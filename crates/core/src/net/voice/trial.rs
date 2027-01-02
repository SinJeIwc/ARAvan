//! The person listens to themselves. Friends do not know about it.

use aravan_media::trial::{Stage, Trial};

use super::{Hub, Voices};
use crate::CoreEvent;
use crate::net::blocking;
use crate::room::VoiceSettings;

impl Voices {
    pub fn trial(&self) -> Option<Stage> {
        let state = self.state.lock().unwrap();
        state.trial.as_ref().map(Trial::stage)
    }

    pub fn listen_to_trial(&self) {
        if let Some(trial) = &self.state.lock().unwrap().trial {
            trial.listen();
        }
    }

    /// `None` if the microphone is not open.
    pub fn level(&self) -> Option<f32> {
        let state = self.state.lock().unwrap();
        let of_trial = || state.trial.as_ref().map(Trial::level);
        let room = state.room.as_ref();
        room.map(|room| room.call.level()).or_else(of_trial)
    }
}

impl Hub {
    /// In a room the microphone is busy, and nothing happens. A voice note
    /// holds it too, and that one the person means to send.
    pub async fn begin_trial(&self, settings: VoiceSettings) {
        let _door = self.voices.door.lock().await;
        if self.voices.room().is_some() {
            return;
        }
        if self.voices.state.lock().unwrap().note.is_some() {
            return;
        }
        self.close_trial().await;
        let (sound, events) = (self.voices.sound.clone(), self.events.clone());
        let trouble = move |trouble| {
            let _ = events.send(CoreEvent::SoundTrouble(trouble));
        };
        let (choice, how) = (settings.choice(), settings.sound());
        let trial = blocking(move || Trial::start(&*sound, choice, how, trouble)).await;
        let mut state = self.voices.state.lock().unwrap();
        state.trial = Some(trial);
        state.tried = settings.choice();
    }

    pub async fn end_trial(&self) {
        let _door = self.voices.door.lock().await;
        self.close_trial().await;
    }

    /// Behind the door.
    pub(super) async fn change_trial(&self, settings: &VoiceSettings) {
        let is_same = {
            let state = self.voices.state.lock().unwrap();
            if let Some(trial) = &state.trial {
                trial.change(settings.sound());
            }
            state.tried == settings.choice()
        };
        if !is_same {
            self.close_trial().await;
        }
    }

    /// Behind the door.
    pub(super) async fn close_trial(&self) {
        let trial = self.voices.state.lock().unwrap().trial.take();
        // Waits for the devices.
        blocking(move || drop(trial)).await;
    }
}
