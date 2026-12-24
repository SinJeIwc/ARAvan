//! News for the person who is not looking at the window.

use gpui_kit::SharedString;

use aravan_ui::words;

use crate::engine::Notice;

/// Longer texts are cut by the system anyway, and not always between letters.
const MAX_LETTERS: usize = 200;

/// After a night without the internet hundreds of messages come at once. They
/// gather here for a moment, and each channel gets one notice.
#[derive(Default)]
pub struct Gather(Vec<Notice>);

impl Gather {
    pub fn add(&mut self, mut notice: Notice) {
        let known = self.0.iter_mut().find(|n| n.channel == notice.channel);
        match known {
            Some(known) => {
                notice.count += known.count;
                *known = notice;
            }
            None => self.0.push(notice),
        }
    }

    pub fn take(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.0)
    }
}

/// The title and the text of a notice.
pub fn say(notice: &Notice) -> (SharedString, SharedString) {
    let title = words::news(&notice.author, &notice.channel_name, notice.count);
    let mut text: String = notice.text.chars().take(MAX_LETTERS).collect();
    if text.len() < notice.text.len() {
        text.push('…');
    }
    if notice.count > 1 {
        text = format!("{}: {text}", notice.author);
    }
    (title.into(), text.into())
}

#[cfg(test)]
mod tests {
    use aravan_protocol::{ChannelId, EventId};

    use super::*;

    fn notice(channel: u8, text: &str, count: usize) -> Notice {
        Notice {
            channel: ChannelId(EventId([channel; 32])),
            channel_name: "общий".into(),
            author: "Боря".into(),
            text: text.into(),
            count,
        }
    }

    #[test]
    fn a_flood_becomes_one_notice() {
        let mut gather = Gather::default();
        for n in 0..200 {
            gather.add(notice(1, &n.to_string(), 1));
        }
        gather.add(notice(2, "а тут одно", 1));
        let told: Vec<_> = gather.take().iter().map(say).collect();
        assert_eq!(told.len(), 2);
        assert_eq!(told[0].0, "«общий»: 200 новых сообщений");
        assert_eq!(told[0].1, "Боря: 199");
        assert_eq!(told[1].0, "Боря в «общий»");
        assert_eq!(told[1].1, "а тут одно");
        assert!(gather.take().is_empty());
    }

    #[test]
    fn long_text_is_cut_between_letters() {
        let (_, text) = say(&notice(1, &"ы".repeat(5000), 1));
        assert_eq!(text.chars().count(), MAX_LETTERS + 1);
        assert!(text.ends_with('…'));
    }
}
