//! Finding a message when you remember what it was about, but not a single
//! word of it.
//!
//! A model on this computer turns a text into a few hundred numbers. Texts
//! about the same thing get numbers that point in about the same direction, so
//! a question can be held against every message at once. Counting them anew for
//! each question would take minutes, so they are counted once and kept next to
//! the history, and a queue says whose are still missing.

use std::future::Future;
use std::pin::Pin;

use aravan_protocol::{ChannelId, EventId};
use rusqlite::{OptionalExtension as _, params};

use crate::journal::{Journal, JournalError};
use crate::store::{Store, StoreError, Stored};
use crate::view::Message;

/// An answer from something that is not here and is in no hurry.
pub type Answer<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, thiserror::Error)]
pub enum MeaningError {
    #[error("no model answers on this computer: {0}")]
    Away(String),
    #[error("this computer has no model named `{0}`")]
    NoModel(String),
    #[error("the model answered with something we cannot read")]
    Strange,
}

/// Turns texts into numbers that stand for what they are about.
///
/// Behind it is a model on this very computer, and nothing of the talk leaves
/// it. The core asks through this door and does not care what is on the other
/// side, so the tests answer for themselves and need neither a model nor a
/// network.
pub trait Meaning: Send + Sync {
    /// Numbers of one model have nothing in common with those of another, so
    /// each is kept together with the name of the one that counted them. When
    /// the name changes, everything is counted again.
    fn model(&self) -> String;

    /// One vector for each text, in the same order. How many numbers are in a
    /// vector is up to the model, as long as it is always the same.
    fn measure<'a>(&'a self, texts: Vec<String>)
    -> Answer<'a, Result<Vec<Vec<f32>>, MeaningError>>;
}

/// How far the counting has got. Until `left` is zero, the search by meaning
/// knows only a part of the history.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Progress {
    pub counted: usize,
    pub left: usize,
}

impl Progress {
    pub fn is_done(&self) -> bool {
        self.left == 0
    }
}

/// A text of the history waiting for the model, and the row it belongs to.
pub type Waiting = (i64, String);

/// The same numbers, each as long as the whole vector is one. `None` if there
/// is nothing to make longer or shorter: a vector of zeros, or one with
/// something that is not a number in it.
fn unit(vector: &[f32]) -> Option<Vec<f32>> {
    let length = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    let usable = length.is_finite() && length > 0.;
    usable.then(|| vector.iter().map(|x| x / length).collect())
}

/// Numbers as they lie on the disk: four bytes for the step between them, then
/// one byte for each number. A vector of 768 numbers takes 772 bytes instead of
/// 3072, and which message is found first does not change from it.
fn squeeze(vector: &[f32]) -> Option<Vec<u8>> {
    let vector = unit(vector)?;
    let furthest = vector.iter().fold(0f32, |most, x| most.max(x.abs()));
    let step = furthest / 127.;
    let mut squeezed = step.to_le_bytes().to_vec();
    let numbers = vector.iter().map(|x| (x / step).round().clamp(-127., 127.));
    squeezed.extend(numbers.map(|x| x as i8 as u8));
    Some(squeezed)
}

/// From -1 to 1: how close what was asked is to what lies on the disk. `asked`
/// is already as long as one. `None` if the vector on the disk is of another
/// model and cannot be held against this one.
fn closeness(asked: &[f32], kept: &[u8]) -> Option<f32> {
    let (step, numbers) = kept.split_at_checked(size_of::<f32>())?;
    if numbers.len() != asked.len() {
        return None;
    }
    let step = f32::from_le_bytes(step.try_into().ok()?);
    let numbers = numbers.iter().map(|byte| f32::from(*byte as i8));
    let sum: f32 = asked.iter().zip(numbers).map(|(x, y)| x * y).sum();
    Some(sum * step)
}

impl Store {
    /// Takes away what a model said about a message and its place in the queue.
    /// Called wherever the text itself goes away or becomes another one.
    pub(crate) fn forget_meaning(&self, message: i64) -> Result<(), StoreError> {
        for table in ["meanings", "to_measure"] {
            let forget = format!("DELETE FROM {table} WHERE message = ?1");
            self.db.prepare_cached(&forget)?.execute([message])?;
        }
        Ok(())
    }

    /// The name of the model whose numbers lie here.
    pub(crate) fn meaning_model(&self) -> Result<Option<String>, StoreError> {
        let sql = "SELECT CAST(value AS TEXT) FROM meta WHERE key = 'meaning_model'";
        let mut query = self.db.prepare_cached(sql)?;
        // Not `ok()`: a database that is merely unwell must not look like a
        // change of model, or every vector would be thrown away.
        Ok(query.query_row([], |row| row.get(0)).optional()?)
    }

    /// Throws away every vector and puts the whole history in the queue: the
    /// numbers of the model that counted them cannot be held against the ones
    /// of this model.
    pub(crate) fn count_anew(&self, model: &str) -> Result<(), StoreError> {
        self.db.execute("DELETE FROM meanings", [])?;
        let all = "INSERT OR IGNORE INTO to_measure (message) SELECT rowid FROM words";
        self.db.execute(all, [])?;
        let remember = "INSERT INTO meta (key, value) VALUES ('meaning_model', ?1)
                        ON CONFLICT (key) DO UPDATE SET value = ?1";
        self.db.execute(remember, [model.as_bytes()])?;
        Ok(())
    }

    /// Texts that are waiting for the model, the newest first: whoever looks
    /// for something is more likely to mean a talk of this week.
    pub(crate) fn waiting(&self, limit: usize) -> Result<Vec<Waiting>, StoreError> {
        let sql = "SELECT to_measure.message, words.text FROM to_measure
                   JOIN words ON words.rowid = to_measure.message
                   ORDER BY to_measure.message DESC LIMIT ?1";
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut query = self.db.prepare_cached(sql)?;
        let rows = query.query_map([limit], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Writes down what the model said and takes these messages out of the
    /// queue. A message whose text has changed in the meantime is already back
    /// in the queue, so it goes round once more.
    pub(crate) fn keep_meanings(&mut self, counted: &[(i64, Vec<f32>)]) -> Result<(), StoreError> {
        let tx = self.db.transaction()?;
        for (message, vector) in counted {
            let forget = "DELETE FROM to_measure WHERE message = ?1";
            tx.prepare_cached(forget)?.execute([message])?;
            let Some(squeezed) = squeeze(vector) else {
                continue;
            };
            let keep = "INSERT OR REPLACE INTO meanings (message, vector)
                        SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM words WHERE rowid = ?1)";
            tx.prepare_cached(keep)?
                .execute(params![message, squeezed])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Messages that the queue has given up on for now, so that the core does
    /// not ask the model about the same text over and over.
    pub(crate) fn put_off(&self, messages: &[i64]) -> Result<(), StoreError> {
        let forget = "DELETE FROM to_measure WHERE message = ?1";
        for message in messages {
            self.db.prepare_cached(forget)?.execute([message])?;
        }
        Ok(())
    }

    pub(crate) fn progress(&self) -> Result<Progress, StoreError> {
        let count = |sql: &str| -> Result<usize, StoreError> {
            let how_many: i64 = self
                .db
                .prepare_cached(sql)?
                .query_row([], |row| row.get(0))?;
            Ok(how_many.try_into().unwrap_or(usize::MAX))
        };
        // Only those that still have a text: a message whose text is gone is
        // nobody's business any more, whatever the queue remembers about it.
        let left = "SELECT count(*) FROM to_measure
                    JOIN words ON words.rowid = to_measure.message";
        Ok(Progress {
            counted: count("SELECT count(*) FROM meanings")?,
            left: count(left)?,
        })
    }

    /// Every message we may show, with what the model said about it.
    fn meanings(&self, channel: Option<&ChannelId>) -> Result<Vec<(EventId, Vec<u8>)>, StoreError> {
        let sql = "SELECT message.id, meanings.vector FROM meanings
                   JOIN events AS message ON message.rowid = meanings.message
                   WHERE message.status = ?1 AND (?2 IS NULL OR message.channel = ?2)
                   AND NOT EXISTS (
                       SELECT 1 FROM events AS change INDEXED BY events_rare
                       WHERE change.kind <> 'message.create' AND change.target IS NULL
                       AND change.kind = 'channel.delete' AND change.status = ?1
                       AND change.channel = message.channel
                   )";
        let mut query = self.db.prepare_cached(sql)?;
        let accepted = Stored::Accepted as i64;
        let channel = channel.map(|channel| channel.0.0);
        let rows = query.query_map(params![accepted, channel], |row| {
            Ok((EventId(row.get(0)?), row.get(1)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

impl Journal {
    /// Texts whose meaning nobody has counted yet. If this model is not the one
    /// whose numbers lie here, everything is counted again from the beginning.
    pub fn waiting_for(&mut self, model: &str, limit: usize) -> Result<Vec<Waiting>, JournalError> {
        if self.store().meaning_model()?.as_deref() != Some(model) {
            self.store().count_anew(model)?;
        }
        Ok(self.store().waiting(limit)?)
    }

    /// See [`Store::keep_meanings`].
    pub fn keep_meanings(&mut self, counted: &[(i64, Vec<f32>)]) -> Result<(), JournalError> {
        Ok(self.store_mut().keep_meanings(counted)?)
    }

    /// See [`Store::put_off`].
    pub fn put_off(&mut self, messages: &[i64]) -> Result<(), JournalError> {
        Ok(self.store().put_off(messages)?)
    }

    pub fn meaning_progress(&self) -> Result<Progress, JournalError> {
        Ok(self.store().progress()?)
    }

    /// Messages that are about the same as `asked`, the closest first. There is
    /// no page after this one: what is further down the list is not about it at
    /// all, and one page of the best is the whole point.
    ///
    /// Messages whose meaning is not counted yet are not here. Until the queue
    /// is empty, [`Journal::meaning_progress`] says how much of the history the
    /// answer is about.
    pub fn search_by_meaning(
        &self,
        asked: &[f32],
        channel: Option<&ChannelId>,
        limit: usize,
    ) -> Result<Vec<(ChannelId, Message)>, JournalError> {
        let Some(asked) = unit(asked) else {
            return Ok(vec![]);
        };
        let mut found: Vec<_> = self
            .store()
            .meanings(channel)?
            .into_iter()
            .filter_map(|(id, kept)| Some((closeness(&asked, &kept)?, id)))
            .collect();
        // The closest first, and by the id when two are equally close, so that
        // the same question never gives a different order.
        found.sort_unstable_by(|one, other| {
            let closeness = other.0.total_cmp(&one.0);
            closeness.then_with(|| one.1.0.cmp(&other.1.0))
        });
        found.truncate(limit);
        let mut messages = vec![];
        for (_, id) in found {
            messages.extend(self.message(&id)?);
        }
        Ok(messages)
    }
}

#[cfg(test)]
mod tests {
    use aravan_protocol::Body;

    use super::*;
    use crate::testchat::{CHANNEL, Chat};

    /// A model that knows only the words it was told about: a text is as close
    /// to a word as the share of the text that is this word.
    struct Toy {
        words: Vec<&'static str>,
        name: &'static str,
    }

    impl Meaning for Toy {
        fn model(&self) -> String {
            self.name.into()
        }

        fn measure<'a>(
            &'a self,
            texts: Vec<String>,
        ) -> Answer<'a, Result<Vec<Vec<f32>>, MeaningError>> {
            Box::pin(async move { Ok(texts.iter().map(|text| self.of(text)).collect()) })
        }
    }

    impl Toy {
        fn new(words: &[&'static str]) -> Toy {
            Toy {
                words: words.to_vec(),
                name: "toy",
            }
        }

        fn of(&self, text: &str) -> Vec<f32> {
            let text = text.to_lowercase();
            let all = text.split_whitespace().count().max(1) as f32;
            let share = |word: &&str| text.matches(word).count() as f32 / all;
            self.words.iter().map(share).collect()
        }
    }

    /// Counts everything that waits, as the core does in the background.
    fn measure_all(chat: &mut Chat, model: &Toy) {
        let waiting = chat.journal.waiting_for(&model.model(), 1000).unwrap();
        let counted: Vec<_> = waiting
            .into_iter()
            .map(|(row, text)| (row, model.of(&text)))
            .collect();
        chat.journal.keep_meanings(&counted).unwrap();
    }

    fn closest(chat: &Chat, model: &Toy, about: &str, limit: usize) -> Vec<String> {
        let asked = model.of(about);
        let found = chat
            .journal
            .search_by_meaning(&asked, None, limit)
            .unwrap()
            .into_iter();
        found.map(|(_, message)| message.text.unwrap()).collect()
    }

    #[test]
    fn what_is_about_the_same_comes_first() {
        let mut chat = Chat::new();
        chat.say(true, "взял билеты на самолёт");
        chat.say(false, "я починил кран на кухне");
        chat.say(true, "в отпуске было жарко");
        let model = Toy::new(&["билет", "самолёт", "отпуск", "кран", "кухн"]);
        measure_all(&mut chat, &model);
        let found = closest(&chat, &model, "поездка: отпуск, билеты, самолёт", 3);
        assert_eq!(found[0], "взял билеты на самолёт");
        assert_eq!(found[2], "я починил кран на кухне");
        let found = closest(&chat, &model, "ремонт на кухне", 1);
        assert_eq!(found, ["я починил кран на кухне"]);
    }

    /// The words are not in the message at all, so the search by words finds
    /// nothing and this one still does.
    #[test]
    fn a_message_is_found_without_its_words() {
        let mut chat = Chat::new();
        chat.say(true, "я починил кран на кухне");
        let model = Toy::new(&["кран", "кухн", "ремонт"]);
        measure_all(&mut chat, &model);
        assert!(
            chat.journal
                .search("ремонт", None, None, 10)
                .unwrap()
                .is_empty()
        );
        let found = closest(&chat, &model, "ремонт", 5);
        assert_eq!(found, ["я починил кран на кухне"]);
    }

    #[test]
    fn without_a_model_nothing_is_counted_and_nothing_breaks() {
        let mut chat = Chat::new();
        chat.say(true, "взял билеты на самолёт");
        let nothing: Vec<f32> = vec![];
        assert!(
            chat.journal
                .search_by_meaning(&nothing, None, 10)
                .unwrap()
                .is_empty()
        );
        let zeros = vec![0.; 4];
        assert!(
            chat.journal
                .search_by_meaning(&zeros, None, 10)
                .unwrap()
                .is_empty()
        );
        // Nobody has counted anything, so the words are all there is.
        let found = chat.journal.search("билеты", None, None, 10).unwrap();
        assert_eq!(found.len(), 1);
        let left = chat.journal.meaning_progress().unwrap();
        assert_eq!(
            left,
            Progress {
                counted: 0,
                left: 1
            }
        );
    }

    #[test]
    fn the_queue_empties_as_the_model_answers() {
        let mut chat = Chat::new();
        let model = Toy::new(&["кот", "пёс"]);
        for i in 0..5 {
            chat.say(true, &format!("кот номер {i}"));
        }
        let progress = |chat: &Chat| chat.journal.meaning_progress().unwrap();
        assert_eq!(
            progress(&chat),
            Progress {
                counted: 0,
                left: 5
            }
        );
        let waiting = chat.journal.waiting_for(&model.model(), 2).unwrap();
        assert_eq!(waiting.len(), 2);
        let counted: Vec<_> = waiting
            .iter()
            .map(|(row, text)| (*row, model.of(text)))
            .collect();
        chat.journal.keep_meanings(&counted).unwrap();
        assert_eq!(
            progress(&chat),
            Progress {
                counted: 2,
                left: 3
            }
        );
        // The newest first: these are the ones a search can find already.
        assert_eq!(closest(&chat, &model, "кот", 10).len(), 2);
        measure_all(&mut chat, &model);
        assert_eq!(
            progress(&chat),
            Progress {
                counted: 5,
                left: 0
            }
        );
        assert_eq!(closest(&chat, &model, "кот", 10).len(), 5);
    }

    #[test]
    fn another_model_means_counting_it_all_again() {
        let mut chat = Chat::new();
        chat.say(true, "кот спит");
        let first = Toy::new(&["кот"]);
        measure_all(&mut chat, &first);
        assert!(chat.journal.meaning_progress().unwrap().is_done());
        let other = Toy {
            words: vec!["кот", "пёс"],
            name: "another",
        };
        let waiting = chat.journal.waiting_for(&other.model(), 10).unwrap();
        assert_eq!(waiting.len(), 1);
        let left = chat.journal.meaning_progress().unwrap();
        assert_eq!(
            left,
            Progress {
                counted: 0,
                left: 1
            }
        );
    }

    /// What is not shown in the chat is not found by its meaning either.
    #[test]
    fn a_deleted_message_is_forgotten_by_the_model_too() {
        let mut chat = Chat::new();
        let target = chat.say(true, "встреча в пятницу");
        chat.say(false, "кот спит");
        let model = Toy::new(&["встреч", "пятниц", "кот"]);
        measure_all(&mut chat, &model);
        assert_eq!(closest(&chat, &model, "встреча", 1), ["встреча в пятницу"]);
        chat.emit(true, Some(CHANNEL), Body::MessageDelete { target });
        assert_eq!(closest(&chat, &model, "встреча", 10), ["кот спит"]);
        assert_eq!(chat.journal.meaning_progress().unwrap().counted, 1);
    }

    /// An edited message is about something else now, so it goes back in the
    /// queue and the old numbers are gone.
    #[test]
    fn an_edited_message_is_counted_again() {
        let mut chat = Chat::new();
        let target = chat.say(true, "встреча в пятницу");
        let model = Toy::new(&["встреч", "пятниц", "кот"]);
        measure_all(&mut chat, &model);
        let text = "кот спит".to_string();
        chat.emit(true, Some(CHANNEL), Body::MessageEdit { target, text });
        let left = chat.journal.meaning_progress().unwrap();
        assert_eq!(
            left,
            Progress {
                counted: 0,
                left: 1
            }
        );
        measure_all(&mut chat, &model);
        assert_eq!(closest(&chat, &model, "кот", 1), ["кот спит"]);
        assert!(closest(&chat, &model, "встреча", 1) == ["кот спит"]);
    }

    /// A vector beside every message is what this search costs, and the cost
    /// has to stay in the order of a kilobyte. Then a history of a hundred
    /// thousand messages takes about a hundred megabytes, not a gigabyte.
    #[test]
    fn a_vector_costs_about_a_kilobyte_of_disk() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("history.db");
        let store = Store::open(&path).unwrap();
        // As many numbers as `bge-m3` gives.
        let vector: Vec<f32> = (0..1024).map(|n| (n as f32).sin()).collect();
        let squeezed = squeeze(&vector).unwrap();
        assert_eq!(squeezed.len(), 1028, "four bytes for the step and one each");
        let how_many = 1000;
        let weigh = || std::fs::metadata(&path).unwrap().len();
        store.forget().unwrap();
        let before = weigh();
        for message in 0..how_many {
            let keep = "INSERT INTO meanings (message, vector) VALUES (?1, ?2)";
            let mut query = store.db.prepare_cached(keep).unwrap();
            query.execute(params![message, &squeezed]).unwrap();
        }
        store.forget().unwrap();
        let each = (weigh() - before) / u64::try_from(how_many).unwrap();
        assert!((1028..1600).contains(&each), "{each} bytes a message");
    }

    #[test]
    fn numbers_survive_being_squeezed() {
        let vector = vec![0.5, -0.25, 0.1, 0.0];
        let kept = squeeze(&vector).unwrap();
        assert_eq!(kept.len(), size_of::<f32>() + vector.len());
        let asked = unit(&vector).unwrap();
        let itself = closeness(&asked, &kept).unwrap();
        assert!((itself - 1.).abs() < 0.01, "{itself}");
        let away = unit(&[-0.5, 0.25, -0.1, 0.0]).unwrap();
        let away = closeness(&away, &kept).unwrap();
        assert!((away + 1.).abs() < 0.01, "{away}");
        let aside = closeness(&unit(&[0.0, 0.0, 0.0, 1.0]).unwrap(), &kept).unwrap();
        assert!(aside.abs() < 0.01, "{aside}");
        // Nothing to compare: a vector of another model, or of no length.
        assert_eq!(closeness(&asked, &kept[..5]), None);
        assert_eq!(closeness(&[1., 0.], &kept), None);
        assert_eq!(squeeze(&[0., 0.]), None);
        assert_eq!(squeeze(&[f32::NAN, 1.]), None);
        assert_eq!(squeeze(&[]), None);
    }
}
