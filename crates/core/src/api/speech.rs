//! What a voice note says in words.
//!
//! The recognition is local and nobody shares it: every computer has the
//! recording and makes its own text of it, so there is no event for this and
//! nothing about it ever goes to the friends. The text is kept beside the
//! recording, because it is of no use without it and because nobody wants to
//! wait for the same minutes twice.

use std::io::Read;

use aravan_media::note::Note;
use aravan_media::speech::{Deaf, Stop};
use aravan_protocol::BlobHash;

use super::Core;
use crate::net::blocking;

impl Core {
    /// What this note says, if it has been listened to on this computer
    /// already. Costs nothing to ask.
    pub fn heard(&self, file: BlobHash) -> Option<String> {
        self.node.files().shelf.heard(&file)
    }

    /// Listens to the note and writes down what it says. This takes minutes
    /// for a long one, so whoever calls it does not wait for it in front of a
    /// person, and gives a [`Stop`] to somebody who may change their mind.
    ///
    /// Asked a second time it only reads what is written down.
    pub async fn hear_out(&self, file: BlobHash, stop: Stop) -> Result<String, Deaf> {
        let shelf = self.node.files().shelf.clone();
        let speech = self.speech.clone();
        blocking(move || {
            if let Some(said) = shelf.heard(&file) {
                return Ok(said);
            }
            // Before the note is even read: somebody who cannot have the text
            // at all should hear that at once.
            if !speech.is_here() {
                return Err(Deaf::Nothing);
            }
            let mut ogg = Vec::new();
            let read = shelf
                .read(&file)
                .and_then(|mut note| note.read_to_end(&mut ogg));
            read.map_err(|e| Deaf::Broke(e.kind().to_string()))?;
            let note = Note::read(&ogg).map_err(|e| Deaf::Broke(e.to_string()))?;
            let said = speech.hear(note.sound(), &stop)?;
            if let Err(e) = shelf.keep_heard(&file, &said) {
                // The text is here all the same; it will only have to be
                // listened to again another day.
                tracing::warn!("cannot write down what a voice note says: {e}");
            }
            Ok(said)
        })
        .await
    }
}
