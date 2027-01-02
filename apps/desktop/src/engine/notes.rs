//! Voice notes: the microphone outside of a call, and what is done with what
//! it heard.

use std::sync::Arc;

use aravan_core::Core;
use aravan_protocol::{ChannelId, EventId};
use aravan_ui::link::{Enclosure, Update};

use super::Worker;
use super::porter::Parcel;

impl Worker {
    /// Opens the microphone. The window hears whether it really began: it does
    /// not while the person sits in a room, where the call holds the
    /// microphone already.
    pub async fn start_a_note(&mut self, core: &Core) {
        let going = core.start_a_note().await.unwrap_or(false);
        self.tell(Update::Note(going));
    }

    /// Ends the note and sends it. A note that nobody spoke into is not a
    /// message, so nothing is sent for it.
    pub async fn send_a_note(
        &mut self,
        core: &Arc<Core>,
        draft: u64,
        channel: ChannelId,
        reply_to: Option<EventId>,
    ) {
        // The length has to be read before the note is closed, because the
        // name says it.
        let long = core.note_so_far().unwrap_or_default();
        let ogg = core.finish_a_note().await;
        self.tell(Update::Note(false));
        let Some(ogg) = ogg else {
            return;
        };
        let parcel = Parcel {
            draft,
            channel,
            text: String::new(),
            reply_to,
            files: vec![Enclosure::Sound {
                name: name(long.as_secs()),
                ogg: ogg.into(),
            }],
        };
        self.porter.send(core.clone(), parcel, self.asker());
    }

    pub fn drop_a_note(&mut self, core: &Core) {
        core.drop_a_note();
        self.tell(Update::Note(false));
    }
}

/// What the note is called in the chat. The length is in the name because a
/// row of files called the same thing tells a person nothing.
fn name(seconds: u64) -> String {
    match seconds / 60 {
        0 => format!("голосовое {seconds}с.ogg"),
        minutes => format!("голосовое {minutes}м {}с.ogg", seconds % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::name;

    #[test]
    fn a_note_is_called_by_its_length() {
        assert_eq!(name(0), "голосовое 0с.ogg");
        assert_eq!(name(7), "голосовое 7с.ogg");
        assert_eq!(name(60), "голосовое 1м 0с.ogg");
        assert_eq!(name(125), "голосовое 2м 5с.ogg");
    }

    /// The window counts the time it shows and the media crate stops the
    /// recording. If those two ever disagree, one of them is lying to the
    /// person.
    #[test]
    fn the_window_and_the_sound_agree_on_how_long_a_note_may_be() {
        assert_eq!(aravan_ui::link::LONGEST_NOTE, aravan_media::note::LONGEST);
    }
}
