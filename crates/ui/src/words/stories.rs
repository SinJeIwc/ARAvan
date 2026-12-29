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
