//! What was said today, in a few sentences, and answers to questions about a
//! channel. The model does the retelling, but what it retells is read out of
//! the history here, and the numbers are counted here as well: a model that is
//! left to count on its own makes numbers up.
//!
//! Neither the question nor the answer is written down or sent anywhere. It is
//! a note for the one who asked and nothing more.

use std::collections::HashMap;
use std::fmt::Write as _;

use aravan_protocol::{ChannelId, UserId};
use jiff::Timestamp;
use jiff::civil::Time;
use jiff::tz::TimeZone;

use super::{Core, CoreError};
use crate::mind::{Ask, Mind, MindError};
use crate::view::Message;

/// So much talk the model gets to read. More than this takes minutes to think
/// over, and a model of seven billion loses the thread anyway.
const MOST_CHARS: usize = 12_000;
/// So many messages are read out of the history at most.
const MOST_MESSAGES: usize = 600;
/// About so many words we want back.
const SHORTLY: u32 = 250;

/// The same for every question. The model is not a friend in the group: it
/// knows only what we have just told it.
const RULES: &str = "\
Ты — часть программы для переписки друзей и работаешь на компьютере человека. \
Интернета у тебя нет, поэтому про погоду, новости, цены и всё остальное \
снаружи ты ничего не знаешь, и об этом надо честно сказать.
Опирайся только на то, что написано ниже в «Переписке» и в «Что известно \
точно». Ничего не придумывай и не додумывай. Если ответа там нет, так и \
скажи.
Числа бери готовыми из «Что известно точно», сам ничего не считай.
Имена пиши так, как они стоят в переписке.
Отвечай по-русски, коротко и без вступлений вроде «Вот сводка».";

impl Core {
    /// What was said in this channel today, shortly. It goes to the one who
    /// asked and nowhere else.
    pub async fn day_summary(
        &self,
        mind: &dyn Mind,
        channel: ChannelId,
    ) -> Result<String, CoreError> {
        let chat = self.chat(channel).await?;
        let zone = TimeZone::system();
        let since = day_start(chat.now_ms, &zone);
        let today: Vec<Message> = chat.after(since);
        let ask = Ask {
            rules: RULES.into(),
            talk: chat.talk(&today, &zone, &summary_question(&today)),
            most_words: SHORTLY,
        };
        Ok(mind.answer(ask).await?)
    }

    /// An answer to what the person has asked about this channel.
    pub async fn bot_answer(
        &self,
        mind: &dyn Mind,
        channel: ChannelId,
        question: &str,
    ) -> Result<String, CoreError> {
        let question = crate::view::clean_line(question);
        if question.is_empty() {
            return Err(MindError::NoQuestion.into());
        }
        let chat = self.chat(channel).await?;
        let zone = TimeZone::system();
        let talk = chat.talk(&chat.messages, &zone, &format!("Вопрос: {question}"));
        let ask = Ask {
            rules: RULES.into(),
            talk,
            most_words: SHORTLY,
        };
        Ok(mind.answer(ask).await?)
    }

    /// Everything about a channel that a question may need.
    async fn chat(&self, channel: ChannelId) -> Result<Chat, CoreError> {
        let mut channels = self.channels().await?.into_iter();
        let here = channels.find(|known| known.id == channel);
        let here = here.ok_or(CoreError::Unknown)?;
        let names: HashMap<UserId, String> = self.everyone().await?.into_iter().collect();
        let me = self.user();
        Ok(Chat {
            asked_by: names.get(&me).cloned().unwrap_or_default(),
            channel: here.name,
            messages: self.messages(channel, None, MOST_MESSAGES).await?,
            names,
            now_ms: self.node().now_ms(),
        })
    }
}

/// A channel as the model is told about it.
struct Chat {
    channel: String,
    /// The person at this computer, so that "я" in a question means somebody.
    asked_by: String,
    /// From old to new.
    messages: Vec<Message>,
    names: HashMap<UserId, String>,
    now_ms: u64,
}

impl Chat {
    fn after(&self, since_ms: u64) -> Vec<Message> {
        let messages = self.messages.iter();
        messages
            .filter(|said| said.at.ms >= since_ms)
            .cloned()
            .collect()
    }

    fn name_of(&self, user: UserId) -> &str {
        let name = self.names.get(&user).map(String::as_str);
        name.filter(|name| !name.is_empty()).unwrap_or("Кто-то")
    }

    /// Everything the model reads: the talk itself, the counted numbers and the
    /// question at the end.
    fn talk(&self, messages: &[Message], zone: &TimeZone, question: &str) -> String {
        let told: Vec<String> = messages
            .iter()
            .filter_map(|said| self.line(said, zone))
            .collect();
        let (told, cut) = newest(told, MOST_CHARS);
        let mut talk = format!(
            "Канал «{}». Сейчас {}.\n",
            self.channel,
            when(self.now_ms, zone)
        );
        let _ = writeln!(talk, "Спрашивает: {}.\n", self.asked_by);
        talk += "Переписка";
        if cut {
            talk += " (только самый конец, раньше было ещё)";
        }
        talk += ":\n";
        match told.is_empty() {
            true => talk += "здесь ничего не написано\n",
            false => talk += &(told.join("\n") + "\n"),
        }
        talk += "\nЧто известно точно:\n";
        let counts = self.counts(messages);
        let whole: usize = counts.iter().map(|(_, count)| count).sum();
        let _ = writeln!(talk, "— сообщений здесь: {whole}");
        if cut {
            let _ = writeln!(
                talk,
                "— но в «Переписке» выше видно только последние {}",
                told.len()
            );
        }
        for (name, count) in counts {
            let _ = writeln!(talk, "— {name} написал(а) сообщений: {count}");
        }
        if let (Some(first), Some(last)) = (messages.first(), messages.last()) {
            let _ = writeln!(talk, "— первое из них: {}", when(first.at.ms, zone));
            let _ = writeln!(talk, "— последнее: {}", when(last.at.ms, zone));
        }
        talk += "— в истории записана только переписка. Про голосовые комнаты в ней нет ничего, \
                 поэтому кто сколько времени в них просидел, узнать нельзя\n";
        let _ = write!(talk, "\n{question}");
        talk
    }

    /// `[10:05] Боря: привет`. A message without words says what came instead.
    fn line(&self, said: &Message, zone: &TimeZone) -> Option<String> {
        let text = said.text.as_deref()?.trim();
        let name = self.name_of(said.author);
        let at = clock(said.at.ms, zone);
        let files: Vec<&str> = said.files.iter().map(|file| file.name.as_str()).collect();
        let what = match (text.is_empty(), files.is_empty()) {
            (true, true) => return None,
            (true, false) => format!("(файлы: {})", files.join(", ")),
            (false, true) => text.replace('\n', " "),
            (false, false) => format!("{} (файлы: {})", text.replace('\n', " "), files.join(", ")),
        };
        Some(format!("[{at}] {name}: {what}"))
    }

    /// Who has said how much, from the one who said most.
    fn counts(&self, messages: &[Message]) -> Vec<(&str, usize)> {
        let mut counts: Vec<(&str, usize)> = vec![];
        for said in messages.iter().filter(|said| said.text.is_some()) {
            let name = self.name_of(said.author);
            match counts.iter_mut().find(|(known, _)| *known == name) {
                Some((_, count)) => *count += 1,
                None => counts.push((name, 1)),
            }
        }
        counts.sort_by_key(|(name, count)| (std::cmp::Reverse(*count), *name));
        counts
    }
}

/// What to ask about a day, which depends on whether anything happened in it.
fn summary_question(today: &[Message]) -> String {
    match today.is_empty() {
        true => "Сегодня в этом канале ничего не писали. Скажи об этом одним предложением.".into(),
        false => "О чём сегодня говорили? Ответь тремя-шестью предложениями: \
                  сначала главное, потом остальное. Если о чём-то договорились, \
                  скажи о чём."
            .into(),
    }
}

/// Keeps the end of the talk: the newest is the one worth reading.
fn newest(lines: Vec<String>, most_chars: usize) -> (Vec<String>, bool) {
    let whole: usize = lines.iter().map(|line| line.chars().count() + 1).sum();
    if whole <= most_chars {
        return (lines, false);
    }
    let mut kept = vec![];
    let mut room = most_chars;
    for line in lines.iter().rev() {
        let Some(left) = room.checked_sub(line.chars().count() + 1) else {
            break;
        };
        room = left;
        kept.push(line.clone());
    }
    kept.reverse();
    (kept, true)
}

/// The midnight that today began with, by the clock on the wall.
fn day_start(now_ms: u64, zone: &TimeZone) -> u64 {
    let Some(now) = moment(now_ms) else {
        return now_ms;
    };
    let day = now.to_zoned_datetime(zone.clone()).date();
    let start = day
        .to_datetime(Time::midnight())
        .to_zoned_datetime(zone.clone());
    let Ok(start) = start.map(|start| start.timestamp().as_millisecond()) else {
        return now_ms;
    };
    u64::try_from(start).unwrap_or(now_ms)
}

/// `2 января, 14:20`, to say in words when something was.
fn when(at_ms: u64, zone: &TimeZone) -> String {
    let Some(at) = moment(at_ms) else {
        return "неизвестно когда".into();
    };
    let at = at.to_zoned_datetime(zone.clone()).datetime();
    format!(
        "{} {}, {:02}:{:02}",
        at.day(),
        month(at.month()),
        at.hour(),
        at.minute()
    )
}

fn clock(at_ms: u64, zone: &TimeZone) -> String {
    let Some(at) = moment(at_ms) else {
        return "??:??".into();
    };
    let at = at.to_zoned_datetime(zone.clone()).datetime();
    format!("{:02}:{:02}", at.hour(), at.minute())
}

fn moment(at_ms: u64) -> Option<Timestamp> {
    Timestamp::from_millisecond(i64::try_from(at_ms).ok()?).ok()
}

fn month(number: i8) -> &'static str {
    const MONTHS: [&str; 12] = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    let number = usize::try_from(number).unwrap_or(1);
    MONTHS.get(number.saturating_sub(1)).unwrap_or(&"")
}

#[cfg(test)]
mod tests {
    use aravan_protocol::{EventId, Hlc};
    use jiff::tz::offset;

    use super::*;

    fn zone() -> TimeZone {
        TimeZone::fixed(offset(3))
    }

    /// Noon of 2 January 2027 in that zone.
    const NOON: u64 = 1_798_880_400_000;

    fn said(author: u8, name: &str, at_ms: u64, text: Option<&str>) -> (UserId, String, Message) {
        let message = Message {
            id: EventId([author; 32]),
            author: UserId([author; 32]),
            at: Hlc { ms: at_ms, c: 0 },
            text: text.map(Into::into),
            edited: false,
            reply_to: None,
            files: vec![],
            reactions: vec![],
            mentions: vec![],
        };
        (message.author, name.into(), message)
    }

    fn chat(said: Vec<(UserId, String, Message)>) -> Chat {
        let names = said.iter().map(|(user, name, _)| (*user, name.clone()));
        let names: HashMap<UserId, String> = names.collect();
        let asked_by = "Аня".into();
        Chat {
            channel: "общий".into(),
            asked_by,
            messages: said.into_iter().map(|(_, _, message)| message).collect(),
            names,
            now_ms: NOON,
        }
    }

    #[test]
    fn the_model_is_told_the_talk_and_the_counted_numbers() {
        let chat = chat(vec![
            said(1, "Боря", NOON - 7_200_000, Some("кто идёт в кино?")),
            said(2, "Вася", NOON - 3_600_000, Some("я за,\nберу билеты")),
            said(1, "Боря", NOON - 60_000, None),
            said(1, "Боря", NOON - 30_000, Some("взял три")),
        ]);
        let talk = chat.talk(&chat.messages, &zone(), "Вопрос: кто берёт билеты?");
        assert!(talk.contains("[10:00] Боря: кто идёт в кино?"), "{talk}");
        // A message of many lines stays one line here.
        assert!(talk.contains("[11:00] Вася: я за, беру билеты"), "{talk}");
        // A deleted message is not there any more, and is not counted.
        assert!(talk.contains("— сообщений здесь: 3"), "{talk}");
        assert!(talk.contains("— Боря написал(а) сообщений: 2"), "{talk}");
        assert!(talk.contains("— Вася написал(а) сообщений: 1"), "{talk}");
        assert!(talk.contains("Канал «общий»"), "{talk}");
        assert!(talk.contains("Спрашивает: Аня."), "{talk}");
        assert!(talk.contains("первое из них: 2 января, 10:00"), "{talk}");
        assert!(talk.ends_with("Вопрос: кто берёт билеты?"), "{talk}");
    }

    /// Nobody can count it out of the history, so the model must not try.
    #[test]
    fn the_model_is_warned_about_what_the_history_does_not_keep() {
        let talk = chat(vec![]).talk(&[], &zone(), "Вопрос: сколько я сидел в войсе?");
        assert!(talk.contains("Про голосовые комнаты"), "{talk}");
        assert!(talk.contains("здесь ничего не написано"), "{talk}");
        assert!(
            RULES.contains("Интернета у тебя нет"),
            "and about the weather"
        );
    }

    #[test]
    fn a_long_talk_is_cut_from_the_old_end() {
        let long = Some("раз-два-три-четыре-пять, вышел зайчик погулять");
        let many = (0..400).map(|i| said(1, "Боря", NOON - 400_000 + i * 1_000, long));
        let chat = chat(many.collect());
        let talk = chat.talk(&chat.messages, &zone(), "Вопрос: о чём речь?");
        assert!(talk.chars().count() < MOST_CHARS + 1_000, "{}", talk.len());
        assert!(talk.contains("только самый конец"), "{talk}");
        // The newest stays, and the counters still know of them all.
        assert!(talk.contains("[11:59] Боря: раз-два"), "{talk}");
        assert!(talk.contains("— сообщений здесь: 400"), "{talk}");
        assert!(talk.contains("— Боря написал(а) сообщений: 400"), "{talk}");
    }

    #[test]
    fn today_begins_at_midnight_on_the_wall() {
        let start = day_start(NOON, &zone());
        assert_eq!(when(start, &zone()), "2 января, 00:00");
        assert_eq!(clock(NOON, &zone()), "12:00");
        // A clock that says something impossible does not stop us.
        assert_eq!(day_start(u64::MAX, &zone()), u64::MAX);
        assert_eq!(clock(u64::MAX, &zone()), "??:??");
        assert_eq!(when(u64::MAX, &zone()), "неизвестно когда");
    }

    #[test]
    fn only_today_goes_into_the_summary() {
        let chat = chat(vec![
            said(1, "Боря", NOON - 2 * 86_400_000, Some("позавчера")),
            said(1, "Боря", NOON - 3_600_000, Some("сегодня")),
        ]);
        let today = chat.after(day_start(chat.now_ms, &zone()));
        assert_eq!(today.len(), 1);
        assert_eq!(today[0].text.as_deref(), Some("сегодня"));
        assert!(summary_question(&today).contains("О чём сегодня говорили?"));
        assert!(summary_question(&[]).contains("ничего не писали"));
    }
}
