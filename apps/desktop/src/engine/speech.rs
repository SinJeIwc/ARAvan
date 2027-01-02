//! Reading a voice note out: which ones are being read right now, and what
//! came of it.
//!
//! This takes minutes, so it happens away from everything else and the person
//! can call it off. The answer is written down beside the recording by the
//! core, so the same note is never read twice.

use std::sync::Arc;

use aravan_core::Core;
use aravan_core::speech::{Deaf, Stop};
use aravan_protocol::BlobHash;
use aravan_ui::link::{Heard, Update};

use super::Worker;

impl Worker {
    /// Begins to read a note out, unless it is already being read.
    pub(super) fn hear_out(&mut self, core: &Arc<Core>, file: BlobHash) {
        if self.listening.contains_key(&file) {
            return;
        }
        let stop = Stop::new();
        self.listening.insert(file, stop.clone());
        self.tell(Update::Heard {
            file,
            said: Heard::Going,
        });
        let core = core.clone();
        self.heard.spawn(async move {
            let said = core.hear_out(file, stop).await;
            (file, said)
        });
    }

    /// The person does not want to wait any more. The program that is doing
    /// it is stopped, which it notices within a tenth of a second.
    pub(super) fn stop_hearing(&mut self, file: BlobHash) {
        if let Some(stop) = self.listening.remove(&file) {
            stop.ask();
        }
        self.tell(Update::Heard {
            file,
            said: Heard::No,
        });
    }

    pub(super) fn hear_the_end(&mut self, file: BlobHash, said: Result<String, Deaf>) {
        // Somebody who called it off has been told already.
        if self.listening.remove(&file).is_none() {
            return;
        }
        let said = match said {
            Ok(said) => Heard::Said(said),
            Err(Deaf::Nothing) => Heard::Never,
            Err(Deaf::Stopped) => Heard::No,
            // Whatever went wrong, for the person it is the same thing: the
            // note has no text, and trying again is all they can do.
            Err(e) => {
                tracing::warn!("a voice note was not read out: {e}");
                Heard::Failed
            }
        };
        self.tell(Update::Heard { file, said });
    }

    /// A window that has opened in the middle of it must not think that
    /// nothing is happening: this takes minutes.
    pub(super) fn tell_what_is_being_heard(&self) {
        for file in self.listening.keys() {
            self.tell(Update::Heard {
                file: *file,
                said: Heard::Going,
            });
        }
    }

    /// What a note says, for a window that has just been told about this
    /// message for the first time.
    pub(super) fn tell_what_was_heard(&self, core: &Core, file: BlobHash) {
        let said = match self.listening.contains_key(&file) {
            true => Heard::Going,
            false => match core.heard(file) {
                Some(said) => Heard::Said(said),
                None => return,
            },
        };
        self.tell(Update::Heard { file, said });
    }

    /// Nothing is left running when the core goes: a program outside would
    /// otherwise hold the whole thing open until it finished.
    pub(super) async fn stop_listening(&mut self) {
        for (_, stop) in self.listening.drain() {
            stop.ask();
        }
        self.heard.shutdown().await;
    }
}
