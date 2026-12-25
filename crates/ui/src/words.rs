//! Everything the window says.

use jiff::ZonedDateTime;
use jiff::civil::Date;

pub const APP: &str = "ARAvan";

pub mod welcome {
    pub const HELLO: &str = "Собирай своих";
    pub const ABOUT: &str = "Сервера у ARAvan нет: компьютеры друзей связываются напрямую, \
         и переписка хранится только у вас.";
    pub const CREATE: &str = "Создать группу";
    pub const JOIN: &str = "У меня есть ссылка";
    pub const RECOVER: &str = "Вернуться по 24 словам";
    pub const BACK: &str = "Назад";

    pub const CREATE_ABOUT: &str = "Дальше ты сможешь позвать друзей ссылкой.";
    pub const JOIN_ABOUT: &str = "Ссылку присылает тот, кто создал группу. Пока ты входишь, \
         кто-нибудь из друзей должен быть в сети.";
    pub const RECOVER_ABOUT: &str = "Попроси друга из группы прислать ссылку для твоего \
         устройства и введи свои 24 слова.";

    pub const GROUP: &str = "Название группы";
    pub const GROUP_EXAMPLE: &str = "Наши";
    pub const NAME: &str = "Как тебя зовут";
    pub const NAME_EXAMPLE: &str = "Имя увидят друзья";
    pub const LINK: &str = "Ссылка";
    pub const PHRASE: &str = "24 слова по порядку";
    pub const PHRASE_EXAMPLE: &str = "Через пробел";
    pub const AUTOSTART_ABOUT: &str = "Тогда сообщения приходят и без открытого окна";

    pub const DO_CREATE: &str = "Создать";
    pub const DO_JOIN: &str = "Войти";
    pub const DO_RECOVER: &str = "Вернуться";
    pub const SEARCHING: &str = "Ищу, кто сейчас в сети…";

    pub const WORDS: &str = "Запиши эти слова";
    pub const WORDS_ABOUT: &str = "Они вернут тебя в группу, если компьютер сломается. Лучше на \
         бумагу: кто знает слова, тот может писать от твоего имени.";
    pub const WRITTEN: &str = "Всё записано";
}

pub mod group {
    pub const FRIENDS: &str = "Друзья";
    pub const NEW_CHANNEL: &str = "Новый канал";
    pub const CHANNEL_NAME: &str = "Название канала";
    pub const CREATE: &str = "Создать";
    pub const CANCEL: &str = "Отмена";
    pub const INVITE: &str = "Позвать друга";

    pub const ONLINE: &str = "в сети";
    pub const OFFLINE: &str = "не в сети";
    pub const SUSPENDED: &str = "приостановлен";
    pub const UNKNOWN: &str = "Кто-то";

    pub const EMPTY: &str = "Здесь пока тихо";
    pub const EMPTY_ABOUT: &str =
        "Напиши первым, друзья увидят сообщение, как только появятся в сети.";
    pub const TO_THE_END: &str = "К новым сообщениям";
    pub const DELETED: &str = "Сообщение удалено";
    pub const EDITED: &str = "изменено";
    pub const LOST_REPLY: &str = "Ответ на сообщение, которого здесь нет";

    pub const REPLY: &str = "Ответить";
    pub const MORE: &str = "Ещё";
    pub const COPY: &str = "Скопировать";
    pub const EDIT: &str = "Исправить";
    pub const DELETE: &str = "Удалить";
    pub const DELETE_ASK: &str = "Удалить сообщение?";
    pub const DELETE_ABOUT: &str = "Оно исчезнет у всех друзей, и вернуть его не получится.";

    pub const MESSAGE: &str = "Сообщение";
    pub const SEND: &str = "Отправить";
    pub const EDITING: &str = "Исправляешь сообщение";
    pub const STOP_EDITING: &str = "Не исправлять";
    pub const STOP_REPLYING: &str = "Не отвечать";

    pub const ME: &str = "Ты";
    pub const CHOOSE_PICTURE: &str = "Поставить аву…";
    pub const REMOVE_PICTURE: &str = "Убрать аву";
    pub const NOT_A_PICTURE: &str = "Это не похоже на картинку. Подойдут PNG, JPEG, WebP и GIF.";
    pub const NOT_READ: &str = "Не получается открыть этот файл.";
    pub const THEME: &str = "Тема…";
    pub const DEVICE: &str = "Войти на другом компьютере";
    pub const PHRASE: &str = "Мои 24 слова";

    pub const INVITE_ABOUT: &str = "Отправь эту ссылку другу лично. По ней войдёт один человек, \
         и живёт она семь дней.";
    pub const DEVICE_ABOUT: &str = "Открой ARAvan на том компьютере, выбери «Вернуться по 24 \
         словам» и вставь туда эту ссылку.";
    pub const PHRASE_ABOUT: &str = "Не показывай их никому: кто знает слова, тот может писать от \
         твоего имени.";
    pub const COPIED: &str = "Скопировано";
}

pub mod theme {
    pub const TITLE: &str = "Тема";
    pub const GLOW: &str = "Сияние";
    pub const DAY: &str = "День";
    pub const MIDNIGHT: &str = "Полночь";
    pub const HEARTH: &str = "Камин";
    pub const SYSTEM: &str = "Как в системе";
    pub const SYSTEM_ABOUT: &str = "Светлая или тёмная, как настроен компьютер";
}

pub mod look {
    pub const NOT_KEPT: &str = "ÐÐµ Ð¿Ð¾Ð»ÑÑÐ¸Ð»Ð¾ÑÑ Ð·Ð°Ð¿Ð¾Ð¼Ð½Ð¸ÑÑ Ð²Ð¸Ð´ Ð¾ÐºÐ½Ð°.";
}

pub const AUTOSTART: &str = "Запускать вместе с компьютером";
pub const AUTOSTART_FAILED: &str = "Не получилось изменить запуск вместе с компьютером.";

pub mod tray {
    pub const OPEN: &str = "Открыть";
    pub const QUIT: &str = "Выйти";
}

pub fn write_to(channel: &str) -> String {
    format!("Написать в «{channel}»")
}

pub fn replying_to(name: &str) -> String {
    format!("Отвечаешь: {name}")
}

pub fn online(count: usize) -> String {
    match count {
        0 | 1 => "сейчас в сети только ты".into(),
        n => format!("сейчас в сети {n} {}", people(n)),
    }
}

/// The title of a notice.
pub fn news(author: &str, channel: &str, count: usize) -> String {
    match count {
        0 | 1 => format!("{author} в «{channel}»"),
        n => format!("«{channel}»: {n} {}", new_messages(n)),
    }
}

fn new_messages(n: usize) -> &'static str {
    let teen = (11..=14).contains(&(n % 100));
    match n % 10 {
        1 if !teen => "новое сообщение",
        2..=4 if !teen => "новых сообщения",
        _ => "новых сообщений",
    }
}

fn people(n: usize) -> &'static str {
    let last_two = n % 100;
    match n % 10 {
        2..=4 if !(12..=14).contains(&last_two) => "человека",
        _ => "человек",
    }
}

pub fn time(at: &ZonedDateTime) -> String {
    at.strftime("%H:%M").to_string()
}

pub fn day(day: Date, today: Date) -> String {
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
    if day == today {
        return "Сегодня".into();
    }
    if today.yesterday().is_ok_and(|yesterday| day == yesterday) {
        return "Вчера".into();
    }
    let month = MONTHS[day.month() as usize - 1];
    match day.year() == today.year() {
        true => format!("{} {month}", day.day()),
        false => format!("{} {month} {}", day.day(), day.year()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_people_are_counted_in_russian() {
        let date = |y, m, d| Date::new(y, m, d).unwrap();
        let today = date(2027, 1, 1);
        assert_eq!(day(today, today), "Сегодня");
        assert_eq!(day(date(2026, 12, 31), today), "Вчера");
        assert_eq!(day(date(2026, 12, 30), today), "30 декабря 2026");
        assert_eq!(day(date(2027, 3, 8), today), "8 марта");
        assert_eq!(online(1), "сейчас в сети только ты");
        assert_eq!(online(3), "сейчас в сети 3 человека");
        assert_eq!(online(5), "сейчас в сети 5 человек");
        assert_eq!(online(13), "сейчас в сети 13 человек");
        assert_eq!(online(22), "сейчас в сети 22 человека");
        assert_eq!(news("Боря", "общий", 21), "«общий»: 21 новое сообщение");
        assert_eq!(news("Боря", "общий", 112), "«общий»: 112 новых сообщений");
        assert_eq!(news("Боря", "общий", 3), "«общий»: 3 новых сообщения");
    }
}
