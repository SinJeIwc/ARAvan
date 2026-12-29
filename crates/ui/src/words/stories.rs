//! The album of the group.

use super::counted;

pub const STORIES: &str = "Истории";
/// Photos that belong to no event.
pub const WITHOUT: &str = "Без события";

pub const COME_AND_SEE: &str = "Первые уже в «Историях».";

/// The title of a notice.
pub fn adds(author: &str, event: &str) -> String {
    format!("{author} добавляет снимки в «{event}»")
}

pub fn too_many(most: usize) -> String {
    format!("За один раз можно добавить {most} снимков. Остальные добавь следом.")
}

// ---------- how they begin ----------

pub const SPECIAL: &str = "Особенное";
pub const SPECIAL_TITLE: &str = "Общий альбом ваших встреч";
pub const SPECIAL_ABOUT: &str = "Каждый складывает сюда свои фотографии и видео, а программа \
     раскладывает их по событиям и датам. «Истории» у группы одни.";
pub const IS_THERE: &str = "Уже есть";

pub const EMPTY: &str = "Здесь будут ваши встречи";
pub const EMPTY_ABOUT: &str = "Сложи сюда фотографии и видео с прогулок, поездок и праздников. \
     Они останутся у каждого из друзей, а по событиям и датам программа разложит их сама.";
pub const NOTHING_YET: &str = "Пока пусто";

pub const EVENT: &str = "Событие";
pub const ADD: &str = "Добавить снимки";

pub const MUTE: &str = "Заглушить «Истории»";
pub const DELETE_ASK: &str = "Удалить «Истории»?";
pub const DELETE_ABOUT: &str =
    "Вместе с ними у всех пропадут события и все снимки. Вернуть их не получится.";

// ---------- the road ----------

pub const VIEW: &str = "Как показать";
pub const ROAD: &str = "Дорога";
pub const ALL: &str = "Все снимки";
pub const WAY: &str = "События по порядку";
pub const EARLIER: &str = "Предыдущее событие";
pub const LATER: &str = "Следующее событие";

// ---------- an event ----------

pub const NEW_EVENT: &str = "Новое событие";
pub const TO_ALL: &str = "Ко всем снимкам";
pub const TO_ROAD: &str = "К дороге";
pub const CHANGE_EVENT: &str = "Изменить событие";
pub const SAVE_EVENT: &str = "Сохранить всё в папку";

pub const NAME: &str = "Как назвать";
pub const NAME_EXAMPLE: &str = "Например, «Дача у Миры»";
pub const DAY: &str = "Когда";
pub const DAY_EXAMPLE: &str = "По датам снимков";
pub const DAY_ABOUT: &str = "Можно оставить пустым: день программа узнает по снимкам.";
pub const DAY_WRONG: &str = "Не понимаю, что это за день. Напиши так: 20.06.2026";
pub const PLACE: &str = "Где это было";
pub const HOUR: &str = "В какое время дня";
pub const DELETE_EVENT_ABOUT: &str =
    "Событие пропадёт у всех, а снимки останутся: они лягут в «Без события».";

/// `absent` are those that have not come to this computer yet.
pub fn saved(folder: &str, saved: usize, absent: usize) -> String {
    let files = counted(saved, ["файл", "файла", "файлов"]);
    let saved = format!("В папке «{folder}» теперь {saved} {files}.");
    if absent == 0 {
        return saved;
    }
    let late = [
        "файл ещё не приехал",
        "файла ещё не приехали",
        "файлов ещё не приехало",
    ];
    let late = counted(absent, late);
    format!("{saved} Там нет всего: {absent} {late} на этот компьютер.")
}

// ---------- photos ----------

pub const NO_PHOTOS: &str = "Снимков пока нет";
/// Those that nobody knows the day of.
pub const NO_DATE: &str = "Без даты";
pub const WHERE_DATES: &str = "Откуда берётся дата";
pub const WHERE_DATES_ABOUT: &str = "Камера записывает её внутрь снимка. Мессенджеры при пересылке эту запись стирают, поэтому \
     лучше добавлять снимки прямо с телефона или камеры. Дату можно поставить и руками: открой \
     снимок и нажми на карандаш.";

/// Whose it is and when it was taken.
pub fn shot(author: &str, when: Option<&str>) -> String {
    format!("{author}, {}", when.unwrap_or("без даты"))
}

/// The same without the author, and where it lies.
pub fn when(when: Option<&str>, story: Option<&str>) -> String {
    let when = when.unwrap_or("без даты");
    match story {
        Some(story) => format!("{when}, «{story}»"),
        None => when.into(),
    }
}

pub const ONLY_YOU: &str = "хранишь только ты";
/// Of those who are online now.
pub fn only(friend: &str) -> String {
    format!("хранит только {friend}")
}
pub const NOBODY: &str = "у тех, кто сейчас в сети, его нет";
pub const KEEP: &str = "Хранить у себя";

/// How long a film is.
pub fn length(seconds: u32) -> String {
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    match minutes / 60 {
        0 => format!("{minutes}:{seconds:02}"),
        hours => format!("{hours}:{:02}:{seconds:02}", minutes % 60),
    }
}

pub const CHANGE_PHOTO: &str = "Поправить дату и событие";
pub const PHOTO: &str = "Дата и событие";
pub const TAKEN: &str = "Когда снято";
pub const TAKEN_EXAMPLE: &str = "20.06.2026 15:30";
pub const TAKEN_ABOUT: &str = "Можно и словами: 20 июня 2026. Если никто не помнит, оставь пустым.";
pub const TAKEN_WRONG: &str = "Не понимаю, что это за день. Напиши так: 20.06.2026 15:30";
pub const BELONGS: &str = "Событие";

pub const DELETE_PHOTO: &str = "Удалить";
pub const DELETE_PHOTO_ABOUT: &str = "Он исчезнет у всех друзей, и вернуть его не получится.";

pub fn delete_photo_ask(plays: bool) -> &'static str {
    match plays {
        true => "Удалить это видео?",
        false => "Удалить этот снимок?",
    }
}

/// How much there is, such as «48 снимков, 2 видео».
pub fn count(photos: usize, films: usize) -> String {
    let shots = counted(photos, ["снимок", "снимка", "снимков"]);
    match (photos, films) {
        (photos, 0) => format!("{photos} {shots}"),
        (0, films) => format!("{films} видео"),
        (photos, films) => format!("{photos} {shots}, {films} видео"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_event_says_what_has_not_come_yet() {
        assert_eq!(saved("Море", 24, 0), "В папке «Море» теперь 24 файла.");
        let words = saved("Море", 1, 5);
        assert!(words.contains("1 файл."), "{words}");
        assert!(words.contains("5 файлов ещё не приехало"), "{words}");
    }

    #[test]
    fn films_are_as_long_as_on_a_player() {
        for (seconds, said) in [(7, "0:07"), (74, "1:14"), (3_725, "1:02:05")] {
            assert_eq!(length(seconds), said);
        }
    }

    #[test]
    fn shots_are_counted_as_people_say_it() {
        for (photos, films, said) in [
            (1, 0, "1 снимок"),
            (22, 9, "22 снимка, 9 видео"),
            (11, 0, "11 снимков"),
            (0, 1, "1 видео"),
        ] {
            assert_eq!(count(photos, films), said);
        }
    }
}
