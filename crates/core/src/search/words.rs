//! Finding messages by their words.

use aravan_protocol::{ChannelId, EventId, OrderKey};
use rusqlite::{OptionalExtension as _, params};

use crate::journal::{Journal, JournalError};
use crate::store::{Store, StoreError, Stored, pos};
use crate::view::{END, Message};

impl Store {
    /// Writes down what a message says for those who look for it: its words,
    /// whom it mentions, its files. Returns whether it is about files.
    pub(crate) fn describe(
        &self,
        message: &EventId,
        shown: Option<&Message>,
    ) -> Result<bool, StoreError> {
        let id = &message.0[..];
        let find = "SELECT rowid FROM events WHERE id = ?1";
        let row: i64 = self
            .db
            .prepare_cached(find)?
            .query_row([id], |row| row.get(0))?;
        let forget = "DELETE FROM mentions WHERE message = ?1";
        self.db.prepare_cached(forget)?.execute([row])?;
        let files = shown.map(|message| &message.files[..]);
        let has_files = self.keep_attached(row, files.unwrap_or_default())?;
        let was = "SELECT text FROM words WHERE rowid = ?1";
        let was: Option<String> = self
            .db
            .prepare_cached(was)?
            .query_row([row], |row| row.get(0))
            .optional()?;
        let Some((shown, text)) = shown.and_then(|m| Some((m, m.text.as_ref()?))) else {
            let forget = "DELETE FROM words WHERE rowid = ?1";
            self.db.prepare_cached(forget)?.execute([row])?;
            self.forget_meaning(row)?;
            return Ok(has_files);
        };
        let text = fold(text);
        let keep = "INSERT OR REPLACE INTO words (rowid, text) VALUES (?1, ?2)";
        self.db.prepare_cached(keep)?.execute(params![row, &text])?;
        if was.as_ref() != Some(&text) {
            // Whatever a model said about the text before, it was about another
            // text. This one has to go to the model anew.
            self.forget_meaning(row)?;
            let queue = "INSERT OR IGNORE INTO to_measure (message) VALUES (?1)";
            self.db.prepare_cached(queue)?.execute([row])?;
        }
        for user in &shown.mentions {
            let keep = "INSERT OR IGNORE INTO mentions (user, message) VALUES (?1, ?2)";
            self.db
                .prepare_cached(keep)?
                .execute(params![&user.0[..], row])?;
        }
        Ok(has_files)
    }
}

/// People write both and mean the same.
fn fold(text: &str) -> String {
    text.replace('ё', "е").replace('Ё', "Е")
}

/// In the language of FTS5: all these words, each may go on.
fn question(words: &str) -> Option<String> {
    let words = fold(words);
    let words = words.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|word| !word.is_empty());
    let words: Vec<_> = words.map(|word| format!("\"{word}\"*")).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

impl Journal {
    /// Messages with all these words, the newest first. A word may be only the
    /// beginning of the one in the message. For the page after that, pass the
    /// time and the id of the last one as `before`.
    pub fn search(
        &self,
        words: &str,
        channel: Option<&ChannelId>,
        before: Option<OrderKey>,
        limit: usize,
    ) -> Result<Vec<(ChannelId, Message)>, JournalError> {
        let Some(question) = question(words) else {
            return Ok(vec![]);
        };
        let rest = "WHERE rowid IN (
                        SELECT message.rowid FROM words
                        JOIN events AS message ON message.rowid = words.rowid
                        WHERE words MATCH ?1 AND message.status = ?2 AND message.pos < ?3
                        AND (?4 IS NULL OR message.channel = ?4) AND NOT EXISTS (
                            SELECT 1 FROM events AS change INDEXED BY events_rare
                            WHERE change.kind <> 'message.create' AND change.target IS NULL
                            AND change.kind = 'channel.delete' AND change.status = ?2 AND change.channel = message.channel
                        )
                        ORDER BY message.pos DESC LIMIT ?5
                    ) ORDER BY pos DESC";
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let found = self.store().select(
            rest,
            params![
                question,
                Stored::Accepted as i64,
                before.map_or(END.to_vec(), |key| pos(&key)),
                channel.map(|channel| channel.0.0),
                limit
            ],
        )?;
        let mut messages = vec![];
        for (event, _) in found {
            messages.extend(event.content.channel.zip(self.shown(&event)?));
        }
        Ok(messages)
    }
}

#[cfg(test)]
mod tests {
    use aravan_protocol::{Body, ChannelId, ChannelKind, EventId};

    use crate::testchat::{CHANNEL, Chat, message};

    fn found(chat: &Chat, words: &str) -> Vec<String> {
        let found = chat.journal.search(words, None, None, 100).unwrap();
        let texts = found.into_iter().map(|(_, message)| message.text);
        texts.map(|text| text.unwrap()).collect()
    }

    #[test]
    fn messages_are_found_by_the_beginnings_of_words() {
        let mut chat = Chat::new();
        chat.say(true, "Завтра покормлю собаку, если приеду");
        chat.say(false, "у меня две собаки");
        chat.say(true, "Ёлка уже стоит? ежи");
        for (words, expected) in [
            (
                "собак",
                vec!["у меня две собаки", "Завтра покормлю собаку, если приеду"],
            ),
            ("СОБАКУ", vec!["Завтра покормлю собаку, если приеду"]),
            ("приеду завтра", vec!["Завтра покормлю собаку, если приеду"]),
            ("елка", vec!["Ёлка уже стоит? ежи"]),
            ("ёжи", vec!["Ёлка уже стоит? ежи"]),
            ("собаки завтра", vec![]),
            ("обак", vec![]),
        ] {
            assert_eq!(found(&chat, words), expected, "{words}");
        }
    }

    /// The person types whatever they want, and FTS5 has a language of its own.
    #[test]
    fn signs_in_a_question_mean_nothing() {
        let mut chat = Chat::new();
        chat.say(true, "file.txt AND \"кавычки\" *");
        for words in [
            "\"кав",
            "file.txt",
            "-кавычки",
            "кавычки*",
            "text:txt кавычки^2 NEAR(",
        ] {
            let expected = usize::from(!words.contains("NEAR"));
            assert_eq!(found(&chat, words).len(), expected, "{words}");
        }
        for nothing in ["", "  ", "\"", "*", "()", "🔥", "\0"] {
            assert!(found(&chat, nothing).is_empty(), "{nothing}");
        }
    }

    #[test]
    fn only_what_is_shown_is_found() {
        let mut chat = Chat::new();
        let target = chat.say(false, "встреча в пятницу");
        let text = "встреча в субботу".into();
        chat.emit(false, Some(CHANNEL), Body::MessageEdit { target, text });
        assert!(found(&chat, "пятницу").is_empty());
        assert_eq!(found(&chat, "встреча"), ["встреча в субботу"]);
        chat.emit(true, Some(CHANNEL), Body::MessageDelete { target });
        assert!(found(&chat, "встреча").is_empty());

        // After that nobody listens to Borya.
        let (user, seen) = (chat.borya.user.id(), chat.borya.seen());
        let suspend = Body::MemberSuspend {
            user,
            suspended: true,
            seen,
        };
        chat.emit(true, None, suspend);
        chat.say(false, "меня слышно");
        assert!(found(&chat, "слышно").is_empty());
    }

    #[test]
    fn search_in_one_channel_and_page_by_page() {
        let mut chat = Chat::new();
        let create = |name: &str| Body::ChannelCreate {
            name: name.into(),
            kind: ChannelKind::Text,
        };
        let games = ChannelId(chat.emit(true, None, create("игры")));
        let old = ChannelId(chat.emit(true, None, create("старый")));
        for i in 0..6 {
            let channel = [CHANNEL, games][i % 2];
            chat.emit(true, Some(channel), message(&format!("номер {i}")));
        }
        chat.emit(true, Some(old), message("номер 6"));
        chat.emit(true, Some(old), Body::ChannelDelete);
        let mut before = None;
        let mut pages: Vec<Vec<_>> = vec![];
        loop {
            let page = chat.journal.search("номер", None, before, 4).unwrap();
            let Some((_, last)) = page.last() else { break };
            before = Some((last.at, last.id));
            pages.push(
                page.into_iter()
                    .map(|(channel, m)| (channel, m.text.unwrap()))
                    .collect(),
            );
        }
        let expected = |i: usize| ([CHANNEL, games][i % 2], format!("номер {i}"));
        let expected: [Vec<_>; 2] = [
            [5, 4, 3, 2].map(expected).into(),
            [1, 0].map(expected).into(),
        ];
        assert_eq!(pages, expected);
        let here = chat
            .journal
            .search("номер", Some(&games), None, 100)
            .unwrap();
        assert_eq!(here.len(), 3);
        assert!(here.iter().all(|(channel, _)| *channel == games));
        assert_eq!(chat.journal.message(&EventId([1; 32])).unwrap(), None);
    }
}
