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

pub const TIGHT: &str = "На диске меньше 5 ГБ, поэтому снимки приезжают только маленькими \
     копиями. Освободи место, и остальное догрузится само.";
pub const GATHER: &str = "Перенести";

/// Two friends have made the album without seeing each other.
pub fn strays(shots: usize) -> String {
    let (your, words) = match shots % 10 == 1 && shots % 100 != 11 {
        true => ("Твой", "лежит"),
        false => ("Твои", "лежат"),
    };
    let shots = count(shots, 0);
    format!("«Истории» создали двое сразу. {your} {shots} {words} отдельно от общих.")
}

// ---------- where the album lives ----------

pub const KEEP_MORE: &str = "Чем они отличаются";
pub const KEEP_ABOUT: &str = "Обычно снимки целиком лежат у каждого: сломается один компьютер, и \
     ничего не пропадёт. Маленькая копия весит раз в тридцать меньше, а снимок целиком приедет, \
     когда ты его откроешь. С этого компьютера он уйдёт, только если его хранят ещё хотя бы двое. \
     В место под файлы «Истории» не входят.";

pub fn keep(originals: bool) -> &'static str {
    match originals {
        true => "Снимки целиком",
        false => "Маленькие копии",
    }
}

pub fn taken_here(bytes: u64, coming: usize) -> String {
    let size = super::files::size(bytes);
    match coming {
        0 => format!("Сейчас занято {size}."),
        _ => format!("Сейчас занято {size}, ещё в пути {}.", count(coming, 0)),
    }
}

/// What it is about in the settings, where it is also about the chat.
pub const WASH_ALWAYS_ABOUT: &str = "Телефон записывает в снимок точные координаты. Программа их \
     вырежет, когда ты отправляешь снимок в чат или в «Истории», чтобы вместе с фотографией не \
     разошёлся чей-нибудь адрес. Сама картинка не меняется.";

/// In the menu of a picture in the chat.
pub const FROM_CHAT: &str = "Добавить в «Истории»";

// ---------- adding photos ----------

pub const ADD_ABOUT: &str = "Хоть один, хоть сразу сотню. По событиям программа разложит их сама.";
pub const SORTED: &str =
    "Программа разложила их по датам. Снимки можно перетащить в другое событие, а событие сменить.";
pub const CHOOSE_FILES: &str = "Выбрать фотографии и видео";
pub const DROP_HERE: &str = "Перетащи сюда фотографии и видео";
pub const OR_CHOOSE: &str = "или нажми, чтобы выбрать";
pub const DROP_TO_ADD: &str = "Отпусти, и снимки пойдут в «Истории»";
pub const MORE_FILES: &str = "Ещё снимки";
pub const WHOLE_FOLDER: &str = "Целая папка";
pub const SHOW_ALL: &str = "Показать все";
pub const SEND_TO: &str = "Куда";
pub const SET_DATE: &str = "Поставить дату";
pub const LEAVE_OUT: &str = "Не добавлять";
pub const UNDATED: &str = "без даты";

pub const WHY_NO_DATE: &str = "Снимок без даты";
pub const WHY_NO_DATE_ABOUT: &str = "Дату камера записывает внутрь снимка, но мессенджеры при \
     пересылке её стирают. Поэтому лучше добавлять снимки прямо с телефона или камеры. А ещё дату \
     можно поставить самому: нажми на снимок.";

pub const WASH: &str = "Убрать место съёмки";
pub const WASH_ABOUT: &str = "Телефон записывает в снимок точные координаты. Программа их \
     вырежет, чтобы вместе с фотографией не разошёлся чей-нибудь адрес. Сама картинка не меняется.";

pub const SHIFT: &str = "Сдвинуть время";
pub const SHIFT_ABOUT: &str = "Если часы на камере спешили или отставали, поправь время сразу у \
     всей пачки. Иначе снимки друзей встанут вперемешку неправильно.";
pub const EARLIER_BY: [&str; 3] = ["На день раньше", "На час раньше", "На минуту раньше"];
pub const LATER_BY: [&str; 3] = ["На день позже", "На час позже", "На минуту позже"];

/// `part` is days, hours or minutes.
pub fn shifted(part: usize, by: i64) -> String {
    let sign = match by {
        0 => "",
        1.. => "+",
        _ => "−",
    };
    format!("{sign}{} {}", by.abs(), ["дн.", "ч", "мин"][part])
}

/// `usual` is the name it gets if the person writes nothing.
pub fn name_it(usual: &str) -> String {
    format!("Как назвать? Иначе будет «{usual}»")
}

pub fn first_is_now(when: &str) -> String {
    format!("Первый снимок теперь: {when}")
}

pub fn all_go_into(event: &str) -> String {
    format!("Всё ляжет в «{event}» рядом с чужими снимками, по времени съёмки.")
}

pub fn add(photos: usize, films: usize) -> String {
    format!("Добавить {}", count(photos, films))
}

pub fn chosen(shots: usize) -> String {
    format!("Выбрано: {shots}")
}

pub fn still_looking(left: usize) -> String {
    let files = counted(left, ["файл", "файла", "файлов"]);
    format!("Смотрю ещё {left} {files}")
}

pub fn and_more_files(files: usize) -> String {
    let such = counted(files, ["такой файл", "таких файла", "таких файлов"]);
    format!("И ещё {files} {such}.")
}

pub fn on_the_way(done: usize, all: usize) -> String {
    format!("Добавляю: {done} из {all}")
}

pub fn not_added(failed: usize, why: &[String]) -> String {
    let shots = counted(failed, ["снимок", "снимка", "снимков"]);
    format!("Не получилось добавить {failed} {shots}. {}", why.join(" "))
}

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
pub const CHANGE_COVER: &str = "Сменить обложку";
pub const MAKE_COVER: &str = "Сделать обложкой";
pub const COVER: &str = "Обложка";
pub const COVER_FROM_FILE: &str = "С компьютера";
pub const COVER_NO_PHOTOS: &str = "В этом событии пока нет снимков. Можно взять любую картинку.";
pub const USUAL_COVER: &str = "Вернуть обычную";
pub const SET_COVER: &str = "Поставить";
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

/// `absent` are not on this computer. If it keeps only small copies, they do
/// not come by themselves.
pub fn saved(folder: &str, saved: usize, absent: usize) -> String {
    let files = counted(saved, ["файл", "файла", "файлов"]);
    let saved = format!("В папке «{folder}» теперь {saved} {files}.");
    if absent == 0 {
        return saved;
    }
    let files = counted(absent, ["файла", "файлов", "файлов"]);
    format!(
        "{saved} Там не всё: на этом компьютере пока не хватает {absent} {files}. \
         Открой их в альбоме, и они загрузятся."
    )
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
pub const DELETE_PHOTO_ABOUT: &str = "Исчезнет у всех друзей, и вернуть уже не получится.";
/// The same photo of somebody else, which we may not touch.
pub const DELETE_COPY_ABOUT: &str = "То же самое сюда добавил ещё кто-то из друзей, поэтому в альбоме оно останется. Исчезнет только твоя копия.";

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
        assert!(words.contains("не хватает 5 файлов."), "{words}");
        assert!(saved("Море", 1, 21).contains("не хватает 21 файла."));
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
