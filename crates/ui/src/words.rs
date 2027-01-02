//! Everything the window says.

use jiff::ZonedDateTime;
use jiff::civil::Date;

use crate::link::Quality;

pub const APP: &str = "ARAvan";

pub mod welcome {
    use crate::link::Others;

    pub const HELLO: &str = "Собирай своих";
    pub const ABOUT: &str = "Сервера у ARAvan нет: компьютеры друзей связываются напрямую, \
         и переписка хранится только у вас.";
    pub const CREATE: &str = "Создать группу";
    pub const JOIN: &str = "У меня есть ссылка";
    pub const RECOVER: &str = "Я уже в группе";
    pub const BACK: &str = "Назад";

    pub const CREATE_ABOUT: &str = "Дальше ты сможешь позвать друзей ссылкой.";
    pub const JOIN_ABOUT: &str = "Ссылку присылает тот, кто создал группу. Пока ты входишь, \
         кто-нибудь из друзей должен быть в сети.";
    pub const RECOVER_ABOUT: &str = "Введи свои 24 слова и вставь ссылку для нового \
         компьютера.";
    pub const WHERE_LINK: &str = "Где взять ссылку";
    pub const WHERE_LINK_ABOUT: &str = "На старом компьютере, в настройках, на вкладке «Мои \
         компьютеры». Если его под рукой нет, такую же ссылку у себя скопирует любой друг.";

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
    pub const OTHERS: &str = "Что стало со старым компьютером?";

    /// The answer, and what follows from it.
    pub fn others(others: Others) -> [&'static str; 2] {
        match others {
            Others::Kept => [
                "Он у меня",
                "Останется в группе, и сидеть можно будет с обоих.",
            ],
            Others::Gone => [
                "Его украли или он сломан",
                "Отключится от группы сразу, как только войдёшь здесь.",
            ],
        }
    }

    pub const SEARCHING: &str = "Ищу, кто сейчас в сети…";
    pub const GO_BACK: &str = "Назад к группе";
    pub const GIVES_UP: &str = "Вернуться в прежнюю группу после этого можно будет только по 24 \
         словам или по новой ссылке.";
}

/// About the 24 words.
pub mod paper {
    pub const TITLE: &str = "Запиши эти слова";
    pub const ABOUT: &str = "Они вернут тебя в группу, если компьютер сломается. Лучше на \
         бумагу: кто знает слова, тот может писать от твоего имени.";
    pub const WRITTEN: &str = "Всё записано";
    pub const LATER: &str = "Напомни в другой раз";

    pub const SURE: &str = "Точно записано?";
    pub const SURE_ABOUT: &str = "Сейчас слова сотрутся с этого компьютера, чтобы их никто не \
         украл. Посмотреть их ещё раз не получится, даже тебе.";
    pub const ERASE: &str = "Стереть слова";
    pub const AGAIN: &str = "Показать ещё раз";
}

pub mod group {
    pub const MUTE: &str = "Заглушить канал";
    pub const UNMUTE: &str = "Включить уведомления";
    pub const IS_MUTED: &str = "Канал заглушён";
    pub const CALLS: &str = "Тебя упомянули";

    pub const FRIENDS: &str = "Друзья";
    pub const NEW_CHANNEL: &str = "Новый канал";
    pub const CHANNEL_NAME: &str = "Название канала";
    pub const CREATE: &str = "Создать";
    pub const SAVE: &str = "Сохранить";
    pub const CANCEL: &str = "Отмена";
    pub const CLOSE: &str = "Закрыть";
    pub const CHANGE: &str = "Изменить";
    pub const SURE: &str = "Точно удалить?";
    pub const KIND: &str = "Что это будет";
    pub const TALK: &str = "Переписка";
    pub const VOICE: &str = "Голос";
    pub const CHANNEL_EXAMPLE: &str = "Например, «Кино»";
    pub const ROOM_EXAMPLE: &str = "Например, «Костёр»";
    pub const DELETE_CHANNEL_ABOUT: &str =
        "Вместе с ним у всех пропадёт и переписка. Вернуть её не получится.";
    pub const DELETE_ROOM_ABOUT: &str = "Те, кто сейчас в ней говорит, сразу из неё выйдут.";
    pub const NO_CHANNELS: &str = "Каналов не осталось";

    /// `makes` if the person may create one.
    pub fn no_channels(makes: bool) -> &'static str {
        match makes {
            true => "Создай новый в списке слева, и можно писать дальше.",
            false => "Новый может создать тот, кому это разрешили.",
        }
    }

    pub fn delete_place(name: &str, is_room: bool) -> String {
        let what = if is_room {
            "комнату"
        } else {
            "канал"
        };
        format!("Удалить {what} «{name}»?")
    }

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

    pub const FOLLOW_ASK: &str = "Точно открыть эту ссылку?";
    pub const FOLLOW_ANYWAY: &str = "Всё равно открыть";

    /// Where a link leads is decided by the end of the address, so that is what
    /// stays of a long one.
    pub fn disguised(site: &str) -> String {
        const MOST: usize = 60;
        let signs = site.chars().count();
        let end: String = site.chars().skip(signs.saturating_sub(MOST)).collect();
        let dots = if signs > MOST { "…" } else { "" };
        format!(
            "В адресе «{dots}{end}» перемешаны буквы из разных алфавитов. Так подделывают адреса \
             знакомых сайтов: русская «о» выглядит точно так же, как латинская."
        )
    }

    pub const MESSAGE: &str = "Сообщение";
    pub const SEND: &str = "Отправить";
    pub const RECORD: &str = "Записать голосовое";
    pub const DROP_NOTE: &str = "Удалить запись";
    pub const NOT_IN_A_ROOM: &str =
        "Пока ты в комнате, записать нельзя: микрофон занят разговором. Там можно просто сказать.";

    /// While a voice note is being spoken, with the time on it.
    pub fn recording(clock: String) -> String {
        format!("Запись · {clock}")
    }
    /// A note that has grown as long as a note may be. The microphone is
    /// already closed, so the words say what is left to do rather than that
    /// something is still going on.
    pub fn said(clock: String) -> String {
        format!("Записано · {clock} · отправь или отмени")
    }
    pub const EDITING: &str = "Исправляешь сообщение";
    pub const STOP_EDITING: &str = "Не исправлять";
    pub const STOP_REPLYING: &str = "Не отвечать";

    pub const ME: &str = "Ты";
    pub const NOT_A_PICTURE: &str = "Это не похоже на картинку. Подойдут PNG, JPEG, WebP и GIF.";
    pub const TOO_LARGE: &str = "Эта картинка слишком большая. Уменьши её и попробуй ещё раз.";
    pub const NOT_READ: &str = "Не получается открыть этот файл.";

    pub const INVITE_ABOUT: &str = "Отправь эту ссылку другу лично. По ней войдёт один человек, \
         и живёт она семь дней.";

    pub const COPIED: &str = "Скопировано";
}

pub mod room {
    pub const TAKEN_OVER: &str = "Теперь ты в комнате с другого своего компьютера.";
    pub const ROOMS: &str = "Комнаты";
    pub const NEW: &str = "Новая комната";
    pub const NAME: &str = "Название комнаты";
    pub const IN_VOICE: &str = "в голосе";

    pub const MUTE: &str = "Выключить микрофон";
    pub const UNMUTE: &str = "Включить микрофон";
    pub const DEAFEN: &str = "Выключить звук";
    pub const UNDEAFEN: &str = "Включить звук";
    pub const IS_MUTED: &str = "микрофон выключен";
    pub const IS_DEAF: &str = "ничего не слышит";

    pub const NOBODY: &str = "Здесь пока никого. Зайди, и друзья это увидят.";
    pub const ENTER: &str = "Зайти";
    pub const ENTERING: &str = "Захожу…";
    pub const MOVE: &str = "Перейти сюда";
    pub const LEAVE: &str = "Выйти";
    pub const CLOSE: &str = "Закрыть комнату";

    pub const BROKEN: &str = "Что-то сломалось в самой программе. Попробуй ещё раз.";

    pub const HOLD: &str = "Держи и говори";
    pub const HEARD: &str = "Тебя слышно";

    pub const VOLUME: &str = "Громкость";

    pub fn volume(volume: f32) -> String {
        format!("{VOLUME}: {}", percent(volume))
    }

    pub fn percent(share: f32) -> String {
        format!("{} %", (share * 100.).round() as u32)
    }
}

pub mod sound {
    pub const MICROPHONE: &str = "Микрофон";
    pub const SPEAKERS: &str = "Колонки";
    pub const USUAL: &str = "Как в системе";
    pub const NO_MICROPHONE: &str = "не подключён";
    pub const NO_SPEAKERS: &str = "не подключены";
    pub const LEVEL: &str = "Громкость голоса";
    pub const LEVEL_BELOW: &str = "Громкость голоса, тише порога";

    pub const TRY: &str = "Проверить микрофон";
    pub const TRY_ABOUT: &str = "Скажи что-нибудь и услышишь себя так, как тебя слышат друзья. \
                                 Запись никуда не уходит.";
    pub const TRY_WAKING: &str = "Включаю микрофон…";
    pub const TRY_ENOUGH: &str = "Если уже всё сказано, нажми ещё раз.";
    pub const TRY_LISTEN: &str = "Так тебя слышат друзья";
    pub const TRY_STOP: &str = "Нажми, если хватит.";
    pub const TRY_UNHEARD: &str = "Тебя не слышно. Посмотри, тот ли микрофон выбран и не слишком \
                                   ли высоко стоит порог.";
    pub const TRY_LATER: &str = "Полоска показывает, как тебя слышно в комнате. Послушать себя \
                                 можно, когда выйдешь из неё.";

    pub fn try_speak(seconds: u8) -> String {
        format!("Говори, ещё {seconds} с")
    }

    pub const VOLUME: &str = "Громкость микрофона";
    pub const THRESHOLD: &str = "Порог";
    pub const NO_THRESHOLD: &str = "выключен";
    pub const THRESHOLD_MORE: &str = "Как его поставить";
    pub const THRESHOLD_ABOUT: &str = "Всё, что тише порога, друзья не слышат. Помолчи, посмотри, \
                                       докуда полоска доходит от клавиатуры, и поставь порог чуть \
                                       выше. На «Чистый звук» он не действует.";

    pub fn percent(percent: u32) -> String {
        format!("{percent} %")
    }

    pub const VOICE: &str = "Обработка голоса";
    pub const ECHO: &str = "Убирать эхо";
    pub const NOISE: &str = "Убирать шум";
    pub const GAIN: &str = "Тихий голос делать громче";
    pub const MUSIC: &str = "Чистый звук";
    pub const MUSIC_MORE: &str = "Зачем он нужен";
    pub const MUSIC_ABOUT: &str = "Чистый звук нужен, чтобы сыграть друзьям на гитаре. Голос идёт \
                                   как есть, без всего, что выше, так что надень наушники.";

    pub const WHEN: &str = "Когда тебя слышно";
    pub const ALWAYS: &str = "Всегда";
    pub const HOLD: &str = "Пока держу кнопку";
    pub const CHOOSE_KEY: &str = "Выбрать кнопку";
    pub const PRESS_KEY: &str = "Нажми её сейчас";
    pub const PRESS_ABOUT: &str = "Подойдёт любая клавиша и боковые кнопки мыши. Esc оставит всё \
                                   как было.";
    pub const KEY_ABOUT: &str = "Работает и тогда, когда впереди игра. В комнате есть такая же \
                                 кнопка для мыши.";
    pub const NO_KEY: &str = "Эта система не говорит программам о клавишах, которые нажимают в \
                              других окнах. Зато в комнате есть большая кнопка для мыши.";

    pub fn key(name: &str) -> String {
        format!("Кнопка: {name}")
    }

    pub const KEY_NOT_KEPT: &str = "Не получается запомнить кнопку разговора. До выхода из \
                                    программы она будет работать.";
}

pub mod screen {
    use super::Quality;

    pub const SHOW: &str = "Показать экран";
    pub const STOP: &str = "Больше не показывать экран";
    pub const LOOKING: &str = "Смотрю, что можно показать…";
    pub const SYSTEM_ASKS: &str = "Что показать, спросит сама система, когда нажмёшь на кнопку.";
    pub const SHOW_IT: &str = "Показать друзьям";

    pub const MANNER: &str = "Что важнее";
    pub const SMOOTH: &str = "Плавно";
    pub const SHARP: &str = "Чётко";
    pub const SMOOTH_ABOUT: &str = "Для игр и видео. Если интернет не справляется, картинка станет \
                                    мельче, но не будет дёргаться.";
    pub const SHARP_ABOUT: &str = "Для текста и кода. Если интернет не справляется, кадров станет \
                                   меньше, но буквы останутся чёткими.";
    pub const SIZE: &str = "Размер картинки";
    pub const FPS: &str = "Кадры в секунду";
    pub const FPS_TITLE: &str = "Кадры в секунду, когда показываешь экран";
    pub const FPS_MORE: &str = "Когда нужны 120 кадров";
    pub const FPS_ABOUT: &str = "120 кадров заметны в быстрых играх, если монитор друга \
                                 показывает столько же. Интернета на каждого зрителя уходит \
                                 почти вдвое больше: до 31 Мбит/с, когда картинка 1440p. Если \
                                 интернет или видеокарта не успевают, показ сам вернётся к 60. \
                                 Показ, который уже идёт, останется как был.";
    pub const SOUND: &str = "Со звуком компьютера";

    pub const NOT_WATCHED: &str = "Экран пока никто не смотрит";
    pub const NOBODY: &str = "Никто не смотрит";

    pub fn lines(lines: u32) -> String {
        match lines {
            2160 => "4K".into(),
            lines => format!("{lines}p"),
        }
    }

    pub fn fps(fps: u32) -> String {
        format!("{fps} кадров")
    }

    pub fn watched(by: usize) -> String {
        format!("Тебя смотрят: {by}")
    }

    pub fn viewer(name: &str, picture: Option<Quality>) -> String {
        match picture {
            Some(Quality { width, height, fps }) => {
                format!("{name}: {width} × {height}, {fps} кадров в секунду")
            }
            None => format!("{name}: сейчас увидит"),
        }
    }

    pub const WATCH: &str = "Смотреть";
    pub const WATCHED: &str = "Смотришь";
    pub const IS_SHOWN: &str = "показывает экран";
    pub const COME_IN: &str = "Показывает экран. Зайди в комнату, чтобы посмотреть.";
    pub const COMING: &str = "Сейчас появится экран…";
    pub const VOLUME: &str = "Громкость экрана";
    pub const SMALLER: &str = "Уменьшить";
    pub const LARGER: &str = "Развернуть экран";
    pub const WHOLE: &str = "Во весь монитор";
    pub const BACK: &str = "Обратно в окно";
    pub const LEAVE: &str = "Не смотреть";

    pub fn shows(name: &str) -> String {
        format!("{name} {IS_SHOWN}")
    }

    pub const NO_SOUND: &str = "Экран видно, а звук компьютера эта система не отдаёт.";
}

pub mod search {
    pub const TITLE: &str = "Поиск";
    pub const FIND: &str = match cfg!(target_os = "macos") {
        true => "Найти сообщение (⌘F)",
        false => "Найти сообщение (Ctrl+F)",
    };
    pub const EXAMPLE: &str = "Слово из сообщения";
    pub const WHERE: &str = "Где искать";
    pub const HERE: &str = "Здесь";
    pub const EVERYWHERE: &str = "Везде";
    pub const MORE: &str = "Показать ещё";
    pub const CLOSE: &str = "Закрыть";

    pub const EMPTY: &str = "Что найти?";
    pub const EMPTY_ABOUT: &str = "Хватит и начала слова: «собак» найдёт и собаку, и собаки.";
    pub const NOTHING: &str = "Ничего не нашлось";
    pub const NOTHING_HERE: &str = "Попробуй другое слово или поищи везде.";
    pub const NOTHING_ANYWHERE: &str = "Попробуй другое слово, а лучше только его начало.";
}

pub mod files {
    use crate::link::File;

    pub const FETCH: &str = "Загрузить";
    pub const STOP: &str = "Отменить загрузку";
    pub const KEEP: &str = "Сохранить на компьютер";
    pub const PLAY: &str = "Открыть в плеере";
    pub const BACK: &str = "Назад";
    pub const NEXT: &str = "Дальше";
    pub const OPEN: &str = "Открыть";
    pub const SHOW: &str = "Показать в папке";
    pub const SAVE: &str = "Сохранить в…";
    pub const CHECK: &str = "Проверить на VirusTotal";
    pub const MORE: &str = "Что сделать с файлом";
    pub const CLOSE: &str = "Закрыть";

    pub const ATTACH: &str = "Файл";
    pub const DETACH: &str = "Не прикреплять";
    pub const DROP: &str = "Отпускай, файлы прикрепятся к сообщению";
    pub const PREPARING: &str = "Готовлю файлы";
    pub const TOO_MANY: &str = "В одном сообщении поместится не больше десяти файлов.";
    pub const FINISH_FIRST: &str = "Сначала закончи исправлять сообщение.";

    pub const OPEN_ASK: &str = "Точно открыть?";
    pub const OPEN_ANYWAY: &str = "Всё равно открыть";

    pub const BLOCK: &str = "Запретить файл";
    pub const BLOCK_ASK: &str = "Запретить этот файл?";
    pub const BLOCK_ABOUT: &str =
        "Он сотрётся у всех в группе, и прислать его снова никто не сможет.";
    pub const DO_BLOCK: &str = "Запретить";
    pub const BLOCKED: &str = "этот файл запрещён в группе";
    pub const WAITS: &str = "ждёт, когда друг будет в сети";

    /// `danger` is what the file is, in a few words.
    pub fn careful(danger: &str) -> String {
        format!("Осторожно, {danger}. Открывай, только если точно знаешь, от кого это и зачем.")
    }

    /// The same about a file with an ordinary name.
    pub fn disguised(danger: &str) -> String {
        format!("на самом деле {danger}")
    }

    pub const DISGUISE: &str = "Это не то, чем названо";
    pub const DISGUISE_HERE: &str = "Файл назван как обычный, а внутри другое. Открыть его отсюда \
                                     нельзя. Спроси друга, посылал ли он это: так обычно \
                                     выглядит вирус, который рассылает себя сам.";
    pub const DISGUISE_OWN: &str = "Файл назван как обычный, а внутри другое. Если это назвал не \
                                    ты, похоже на вирус, и компьютер стоит проверить. У друзей \
                                    такой файл не откроется.";

    pub const HEAR: &str = "Расшифровать";
    pub const HEARING: &str = "Расшифровываю…";
    pub const STOP_HEARING: &str = "Не надо";
    pub const HEAR_AGAIN: &str = "Ещё раз";
    pub const HEARD_NOTHING: &str = "Не получилось разобрать, что здесь сказано.";
    pub const NO_SPEECH: &str = "Расшифровывать нечем. Нужна программа whisper: она ставится \
                                 отдельно и работает на твоём компьютере, в интернет ничего не \
                                 уходит. Как её поставить, написано в docs/guides/speech.md.";

    /// So that nobody takes the text for something a friend has written.
    pub const HEARD_BY_COMPUTER: &str = "Расшифровка";

    /// Whoever has sent it is not online.
    pub fn comes_with(friend: &str) -> String {
        format!("загрузится, когда {friend} будет в сети")
    }

    pub fn saved(folder: &str) -> String {
        format!("Файл теперь в папке «{folder}».")
    }

    const UNITS: [&str; 5] = ["байт", "КБ", "МБ", "ГБ", "ТБ"];

    /// Which unit is best for so many bytes, and how many are in it.
    fn unit(bytes: u64) -> (&'static str, f64) {
        let (mut unit, mut one) = (0, 1.);
        // What is rounded to 1024 is one of the next ones.
        while bytes as f64 / one >= 1023.5 && unit + 1 < UNITS.len() {
            (unit, one) = (unit + 1, one * 1024.);
        }
        (UNITS[unit], one)
    }

    fn amount(bytes: u64, one: f64) -> String {
        let amount = bytes as f64 / one;
        let short = format!("{amount:.1}");
        match short.strip_suffix(".0") {
            Some(whole) => whole.into(),
            None if amount >= 10. => format!("{amount:.0}"),
            None => short.replace('.', ","),
        }
    }

    pub fn size(bytes: u64) -> String {
        let (unit, one) = unit(bytes);
        format!("{} {unit}", amount(bytes, one))
    }

    /// In the units of the whole file.
    pub fn come(come: u64, all: u64) -> String {
        let (unit, one) = unit(all);
        format!(
            "{} из {} {unit}",
            amount(come.min(all), one),
            amount(all, one)
        )
    }

    pub fn named(name: &str) -> String {
        format!("Файл «{name}»")
    }

    /// Colons are not allowed in the names of files.
    pub fn snapshot(at: &jiff::ZonedDateTime) -> String {
        at.strftime("Снимок %Y-%m-%d %H.%M.%S.png").to_string()
    }

    pub fn picture(name: &str, plays: bool) -> String {
        match plays {
            true => format!("Видео «{name}»"),
            false => format!("Картинка «{name}»"),
        }
    }

    pub fn place(at: usize, all: usize) -> String {
        format!("{} из {all}", at + 1)
    }

    pub fn pack(photos: usize, films: usize) -> String {
        match (photos, films) {
            (1, 0) => "Фото".into(),
            (0, 1) => "Видео".into(),
            (photos, 0) => format!("{photos} фото"),
            (0, films) => format!("{films} видео"),
            (photos, films) => format!("{photos} фото и {films} видео"),
        }
    }

    /// What is in a message without words.
    pub fn gist(files: &[File]) -> String {
        let shapes = files.iter().filter_map(|file| file.picture);
        let films = shapes.clone().filter(|shape| shape.plays).count();
        let seen = shapes.count();
        match files {
            files if seen == files.len() => pack(seen - films, films),
            [file] => named(&file.name),
            files => several(files.len()),
        }
    }

    pub fn several(count: usize) -> String {
        format!("Файлы: {count}")
    }
}

/// `None` if nobody types.
pub fn typing(names: &[impl AsRef<str>]) -> Option<String> {
    let names: Vec<_> = names.iter().map(AsRef::as_ref).collect();
    let text = match names[..] {
        [] => return None,
        [one] => format!("{one} печатает"),
        [one, two] => format!("{one} и {two} печатают"),
        [one, two, three] => format!("{one}, {two} и {three} печатают"),
        [one, two, ..] => format!("{one}, {two} и ещё {} печатают", names.len() - 2),
    };
    Some(text)
}

pub mod reactions {
    pub const REACT: &str = "Реакция";

    pub fn react_with(emoji: &str) -> String {
        format!("{REACT} {emoji}")
    }

    pub fn count(emoji: &str, count: usize, who: &str) -> String {
        format!("{emoji} {count}: {who}")
    }
}

/// How the icons, the colours and the places of the channels are called.
pub mod signs {
    use crate::look::signs::nth;

    pub const ICON: &str = "Иконка";
    pub const TONE: &str = "Цвет";
    pub const PLACE: &str = "Место за окном";
    pub const USUAL: &str = "как обычно";

    pub fn icon(number: u8) -> Option<&'static str> {
        const NAMES: [&str; 18] = [
            "разговор",
            "солнце",
            "игра",
            "кино",
            "музыка",
            "палатка",
            "огонь",
            "сердце",
            "звезда",
            "чашка",
            "мяч",
            "машина",
            "лапа",
            "книга",
            "код",
            "фотоаппарат",
            "луна",
            "листок",
        ];
        nth(&NAMES, number)
    }

    pub fn tone(number: u8) -> Option<&'static str> {
        const NAMES: [&str; 8] = [
            "песочный",
            "коралловый",
            "розовый",
            "сиреневый",
            "голубой",
            "бирюзовый",
            "зелёный",
            "жёлтый",
        ];
        nth(&NAMES, number)
    }

    /// What is on the sign, for those who cannot see it.
    pub fn worn(icon: u8, tone: u8) -> String {
        let known = [self::icon(icon), self::tone(tone)];
        let known: Vec<_> = known.into_iter().flatten().collect();
        match known.is_empty() {
            true => USUAL.into(),
            false => known.join(", "),
        }
    }
}

/// How a person makes the window their own.
pub mod look {
    use crate::look::{Sheet, Talk};
    use crate::motion::Motion;
    use crate::scene::{Hour, Logo, Place, Weather};

    pub const MOTION: &str = "Движение";

    pub const SETS: &str = "Готовые виды";
    pub const USUAL: &str = "Караван";
    pub const CLEAR_DAY: &str = "Ясный день";
    pub const MIDNIGHT: &str = "Полночь";
    pub const CAMPFIRE: &str = "Костёр";
    pub const FROST: &str = "Мороз";
    pub const BY_THE_SEA: &str = "У моря";
    pub const KEEP_SET: &str = "Сохранить этот вид";
    pub const SET_NAME: &str = "Как его назвать";
    pub const SET_EXAMPLE: &str = "Например, «Вечер»";
    pub const SAVE_SET: &str = "Сохранить";
    pub const TOO_MANY_SETS: &str =
        "Двадцать видов уже есть. Удали какой-нибудь, и появится место для нового.";
    pub const DELETE_SET_ABOUT: &str = "Окно останется таким, как сейчас.";
    pub const DELETE_SET: &str = "Удалить";
    pub const KEEP: &str = "Оставить";

    pub fn delete_set(name: &str) -> String {
        format!("Удалить вид «{name}»")
    }

    pub const PLACE: &str = "Место за окном";
    pub const OWN_PICTURE: &str = "Своя картинка";
    pub const OTHER_PICTURE: &str = "Выбрать другую картинку";
    pub const PREPARING: &str = "Готовлю картинку";
    pub const HOUR: &str = "Который там час";
    pub const WEATHER: &str = "Погода";
    pub const SHEET: &str = "Лист";
    pub const DENSE: &str = "Плотность";
    pub const ROUND: &str = "Скругление";
    pub const TEXT: &str = "Размер текста";
    pub const ACCENT: &str = "Главный цвет";
    pub const OWN_COLOUR: &str = "Свой цвет";
    pub const FROM_PICTURE: &str = "Взять с картинки";
    pub const TALK: &str = "Сообщения";
    pub const LOGO: &str = "Логотип";
    pub const LOGO_MORE: &str = "Что меняется";
    pub const LOGO_ABOUT: &str = "Верблюд в окне и значок возле часов. Ярлык на рабочем столе остаётся \
         прежним: его рисует сама система, и программа его поменять не может.";
    pub const HOW_MUCH: &str = "Сколько движения";
    pub const RESTS_MORE: &str = "Не тратит ли это компьютер";
    pub const RESTS: &str =
        "Когда ты смотришь в другое окно, всё замирает само и не тратит компьютер.";
    pub const SYSTEM_STILL: &str =
        "В настройках компьютера анимации выключены, поэтому и здесь всё стоит на месте.";

    pub const THEME: &str = "Поделиться видом";
    pub const THEME_MORE: &str = "Как это работает";
    pub const THEME_ABOUT: &str = "Всё, что выбрано на этой вкладке, можно сохранить в файл и отдать другу. Он откроет его и увидит \
         такое же окно. Твоя картинка в файл не попадает.";
    pub const SAVE: &str = "Сохранить в файл";
    pub const OPEN: &str = "Открыть файл";
    pub const FILE: &str = "моё окно";
    pub const NOT_A_LOOK: &str = "Это не похоже на вид окна.";
    pub const NOT_SAVED: &str = "Не получилось сохранить файл.";
    pub const NOT_KEPT: &str = "Не получилось запомнить вид окна.";
    pub const PICTURE_NOT_KEPT: &str =
        "Картинку не получилось запомнить, она останется до закрытия окна.";

    pub fn place(place: Option<Place>) -> &'static str {
        match place {
            None => "У каждого канала своё",
            Some(Place::Dunes) => "Барханы",
            Some(Place::Peaks) => "Горы",
            Some(Place::Forest) => "Лес",
            Some(Place::Sea) => "Море",
            Some(Place::Steppe) => "Степь",
        }
    }

    pub fn hour(hour: Option<Hour>) -> &'static str {
        match hour {
            None => "По часам",
            Some(Hour::Morning) => "Утро",
            Some(Hour::Day) => "День",
            Some(Hour::Evening) => "Вечер",
            Some(Hour::Night) => "Ночь",
        }
    }

    pub fn weather(weather: Option<Weather>) -> &'static str {
        match weather {
            None => "Как у места",
            Some(Weather::Clear) => "Ясно",
            Some(Weather::Snow) => "Снег",
            Some(Weather::Rain) => "Дождь",
            Some(Weather::Fireflies) => "Светлячки",
            Some(Weather::Petals) => "Лепестки",
            Some(Weather::Embers) => "Искры",
        }
    }

    pub fn sheet(sheet: Sheet) -> &'static str {
        match sheet {
            Sheet::Dark => "Тёмный",
            Sheet::Light => "Светлый",
            Sheet::System => "Как в системе",
        }
    }

    pub fn talk(talk: Talk) -> &'static str {
        match talk {
            Talk::Roomy => "Просторно",
            Talk::Dense => "Плотно",
            Talk::Bubbles => "Пузыри",
        }
    }

    pub fn logo(logo: Logo) -> &'static str {
        match logo {
            Logo::Face => "Мудрец",
            Logo::Bubble => "Пузырь",
            Logo::Phones => "Меломан",
            Logo::Humps => "Горбы",
            Logo::Line => "Линия",
            Logo::Sunset => "Закат",
            Logo::Loaf => "Булочка",
            Logo::Rock => "Пещера",
        }
    }

    pub fn motion(motion: Motion) -> &'static str {
        match motion {
            Motion::All => "Всё",
            Motion::Calm => "Спокойно",
            Motion::Still => "Без него",
        }
    }

    pub fn motion_about(motion: Motion) -> &'static str {
        match motion {
            Motion::All => "Караван идёт, погода летит, а новое появляется с прыжком.",
            Motion::Calm => "Караван едва идёт, погода не спешит, а новое приходит без вспышки.",
            Motion::Still => "Пейзаж стоит, как картина.",
        }
    }

    /// `None` is the one of the sky.
    pub fn paint(accent: Option<u32>) -> String {
        accent.map_or_else(|| "Взять с неба".into(), |accent| format!("#{accent:06x}"))
    }
}

/// The panel where the group is looked after.
pub mod household {
    use crate::link::Automatic;

    pub const YOU: &str = "это ты";

    pub const RENAME: &str = "Переименовать группу";
    pub const RENAME_ABOUT: &str = "Новое название увидят все";

    pub const SUSPEND: &str = "Приостановить";
    pub const SUSPEND_ABOUT: &str = "Читать сможет, писать и говорить нет";
    pub const RETURN: &str = "Вернуть";
    pub const RETURN_ABOUT: &str = "Снова сможет писать и говорить";
    pub const REMOVE: &str = "Убрать из группы";
    pub const REMOVE_ABOUT: &str = "Вернуться можно по новой ссылке";
    pub const DO_REMOVE: &str = "Убрать";
    pub const REMOVE_DETAILS: &str = "Новые сообщения туда больше не придут, а старые останутся \
                                      и там, и у вас. Вернуться можно по новой ссылке.";

    pub const DECISIONS: &str = "Решения от этого имени";
    pub const DECISIONS_ABOUT: &str = "Здесь отменяют то, что сделал вор";
    pub const NO_DECISIONS: &str = "О группе от этого имени ничего не решали.";
    pub const DISOWN: &str = "Это был вор";
    pub const DISOWN_ASK: &str = "Отменить это решение?";
    pub const DISOWN_ABOUT: &str = "Пропадёт и всё, что потом написано с того же компьютера, \
                                    даже сообщения. Сам компьютер отключится от группы, и \
                                    вернуться с него получится только по 24 словам.";
    pub const DO_DISOWN: &str = "Отменить решение";

    pub const INVITES: &str = "Открытые приглашения";
    pub const NO_INVITES: &str = "Сейчас по ссылкам войти нельзя. Новая работает семь дней, и \
                                  войдёт по ней один человек.";
    pub const CANCEL_INVITE: &str = "Закрыть приглашение";
    pub const GONE: &str = "Больше не в группе";

    pub fn remove(name: &str) -> String {
        format!("{REMOVE}: {name}?")
    }

    /// `None` is the person at this computer.
    pub fn invited_by(name: Option<&str>) -> String {
        match name {
            Some(name) => format!("Ссылка от друга: {name}"),
            None => "Ссылка от тебя".into(),
        }
    }

    pub fn works_for(left_ms: u64) -> String {
        format!("работает ещё {}", super::span(left_ms))
    }

    pub fn ago(ago_ms: u64) -> String {
        match ago_ms < super::MINUTE {
            true => "только что".into(),
            false => format!("{} назад", super::span(ago_ms)),
        }
    }

    pub const WAYS: &str = "Кто на связи";
    pub const NOBODY: &str = "Сейчас никого нет в сети.";
    pub const DIRECT: &str = "напрямую";
    pub const RELAYED: &str = "через ретранслятор";
    pub const WALL: &str = "Windows не пускает к тебе друзей";
    pub const WALL_ABOUT: &str = "В брандмауэре стоит запрет для ARAvan. Он появляется, если в \
                                  окне Windows про доступ к сети нажать «Отмена». С ним труднее \
                                  соединиться напрямую. Можно его убрать: Windows переспросит, а \
                                  ARAvan уберёт только свой запрет.";
    pub const WALL_PASS: &str = "Разрешить";
    pub const WALL_ASKING: &str = "Жду, что ответит Windows…";
    pub const WALL_OPENED: &str = "Готово, Windows больше не мешает";
    pub const NOT_PASSED: &str = "Не получилось убрать запрет. Его можно снять и самому: в Windows \
                                  найди «Разрешение взаимодействия с приложением через брандмауэр» \
                                  и отметь там ARAvan.";
    pub const INTERNET: &str = "Твой интернет";
    pub const CHECK: &str = "Проверить интернет";
    pub const CHECK_ABOUT: &str = "Получится ли соединяться напрямую";
    pub const CHECKING: &str = "Проверяю, это несколько секунд…";
    pub const FITS_A_NODE: &str = "Здесь сможет работать и узел группы: компьютер, который всегда \
                                   включён и хранит переписку для всех. Такой режим появится \
                                   позже.";
    pub const SPACE: &str = "Место под файлы";
    pub const SPACE_MORE: &str = "Что будет, когда место кончится";
    pub const SPACE_ABOUT: &str = "Когда оно кончится, с этого компьютера пропадут файлы, \
                                   которые дольше всех не открывали. Скачать их снова можно \
                                   будет у друзей. Твои собственные файлы останутся, и всё, \
                                   что ты загрузил за последние сутки, тоже.";
    pub const AUTOMATIC: &str = "Загружать без нажатия";
    pub const AUTOMATIC_MORE: &str = "Что приедет само";
    pub const AUTOMATIC_ABOUT: &str = "Обычно файл друга приезжает, только когда на него нажмёшь. \
                                       Можно сделать так, чтобы картинки или вообще всё \
                                       небольшое приезжало само. Программы и архивы всё равно \
                                       подождут нажатия, а то, что уже загружено, никуда не \
                                       денется.";

    pub fn automatic(what: Automatic) -> &'static str {
        match what {
            Automatic::Nothing => "Ничего",
            Automatic::Pictures => "Картинки",
            Automatic::Small => "Всё до 25 МБ",
        }
    }

    pub fn taken(bytes: u64) -> String {
        format!("Сейчас занято {}.", super::files::size(bytes))
    }

    pub const BROKEN: &str = "Если что-то сломалось";
    pub const BROKEN_ABOUT: &str = "Программа помнит, что она делала последнее время. Сообщений, \
                                    имён и секретов в этой записи нет, но есть адреса, с которых \
                                    вы соединяетесь. Отправь её тому, кто чинит.";
    pub const SAVE_LOG: &str = "Сохранить журнал";
    pub const SAVE_LOG_ABOUT: &str = "Ляжет в «Загрузки», и папка откроется";
    pub const HAS_CRASHED: &str = "В прошлый раз в программе что-то сломалось. Открой в настройках \
                                   «О программе», сохрани журнал и отправь тому, кто чинит: что \
                                   случилось, записано там.";

    pub fn cannot_save_log(why: &std::io::Error) -> String {
        format!("Не получается сохранить журнал: {why}")
    }

    pub fn ms(ms: u32) -> String {
        format!("{ms} мс")
    }

    pub const STOLEN: &str = "Компьютер украли или он потерялся";
    pub const STOLEN_ABOUT: &str = "Сядь за другой, выбери «Я уже в группе», введи свои 24 слова \
                                    и скажи, что старый украли. Он сразу отключится, а переписка \
                                    приедет от друзей.";
    pub const INFECTED: &str = "Здесь завёлся вирус";
    pub const INFECTED_ABOUT: &str = "Не вводи слова на этом компьютере, вирус их подсмотрит. \
                                      Войди по ним с чистого и скажи, что старый сломан, тогда \
                                      этот отключится сам. Пока чистого нет, попроси админа \
                                      приостановить тебя.";
    pub const OWN_DECISIONS: &str = "Решения с других твоих компьютеров";
    pub const OWN_DECISIONS_MORE: &str = "Что с ними делать";
    pub const OWN_DECISIONS_ABOUT: &str = "Если чего-то ты не решал, отмени самое первое такое.";

    pub const ONESELF: &str = "Для этого понадобятся 24 слова";
    pub const STEP_DOWN: &str = "Перестать быть админом";
    pub const STEP_DOWN_ABOUT: &str = "Вернуть права сможет другой админ";
    pub const CUT_OFF: &str = "Отключить этот компьютер";
    pub const CUT_OFF_ABOUT: &str = "Если больше им не пользуешься";
    pub const LEAVE: &str = "Уйти из группы";
    pub const LEAVE_ABOUT: &str = "Вернуться можно по новой ссылке";

    pub const STEP_DOWN_DETAILS: &str = "Звать друзей и решать о них ты больше не сможешь. Вернуть \
                                         права сможет только другой админ.";
    pub const CUT_OFF_DETAILS: &str = "Писать и говорить с него больше не получится, пока там \
                                       снова не введут 24 слова.";
    pub const LEAVE_DETAILS: &str = "Твои сообщения останутся у друзей, а новых ты не увидишь. \
                                     Вернуться можно по новой ссылке.";
    pub const DISOWN_OWN_ABOUT: &str = "Пропадёт и всё, что потом написано с того компьютера, а \
                                        сам он отключится от группы.";
    pub const DO_STEP_DOWN: &str = "Отказаться от прав";
    pub const DO_CUT_OFF: &str = "Отключить";
    pub const DO_LEAVE: &str = "Уйти";
    pub const WORDS: &str = "Твои 24 слова";
    pub const WORDS_EXAMPLE: &str = "24 слова через пробел";

    pub const SUSPENDED: &str =
        "Админ приостановил тебя. Читать можно, а писать и говорить пока нет.";
    pub const IS_CUT_OFF: &str = "Этот компьютер отключён от группы. Вернуться можно по 24 словам.";
    pub const IS_OUT: &str = "Тебя больше нет в группе. Вернуться можно по новой ссылке.";
    pub const UNWELCOME: &str = "Друзья, которые сейчас в сети, не узнают этот компьютер. Если \
                                 ты в группе недавно, подожди остальных, и сообщения дойдут. А \
                                 может быть, тебя из неё убрали.";
    pub const COME_BACK: &str = "Вернуться";
    pub const START_OVER: &str = "Начать заново";

    pub const ABOUT_ONESELF: &str = "Всё, что решают о себе, лежит на вкладке «Мои компьютеры».";
    pub const IS_SENIOR: &str =
        "Этот человек стал админом раньше тебя, поэтому решать о нём ты не можешь.";

    pub fn who_decides(admins: &[&str]) -> String {
        match admins {
            [] => "Админов в группе не осталось, поэтому решать о людях некому.".into(),
            [one] => format!("Решать о людях может только админ: {one}."),
            _ => format!("Решать о людях могут только админы: {}.", admins.join(", ")),
        }
    }
}

const MINUTE: u64 = 60_000;

/// How long it is, in the largest unit: "6 дней".
pub fn span(ms: u64) -> String {
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let (n, forms) = match ms {
        DAY.. => (ms / DAY, ["день", "дня", "дней"]),
        HOUR.. => (ms / HOUR, ["час", "часа", "часов"]),
        _ => ((ms / MINUTE).max(1), ["минуту", "минуты", "минут"]),
    };
    format!("{n} {}", counted(n as usize, forms))
}

/// Of "день", "дня" and "дней".
fn counted(n: usize, [one, few, many]: [&'static str; 3]) -> &'static str {
    let teen = (11..=14).contains(&(n % 100));
    match n % 10 {
        1 if !teen => one,
        2..=4 if !teen => few,
        _ => many,
    }
}

pub const AUTOSTART: &str = "Запускать вместе с компьютером";
pub const AUTOSTART_FAILED: &str = "Не получилось изменить запуск вместе с компьютером.";

/// The settings, all of them.
pub mod options {
    use crate::options::Tab;

    pub const TITLE: &str = "Настройки";
    pub const BACK: &str = "Назад к друзьям";

    pub const SAVE: &str = "Сохранить";
    pub const TAKE_BACK: &str = "Отменить";
    pub const LEAVE_ASK: &str = "Сохранить перед уходом?";
    pub const NOTHING_LEFT: &str = "Сохранять больше нечего";
    pub const LEAVE_UNSAVED: &str = "Не сохранять";
    pub const STAY: &str = "Остаться";

    pub fn unsaved(what: &[&str]) -> String {
        format!("Не сохранено: {}", what.join(", "))
    }

    pub const YOU: &str = "Ты";
    pub const PROGRAM: &str = "Программа";
    pub const GROUP: &str = "Группа";

    pub fn tab(tab: Tab) -> &'static str {
        match tab {
            Tab::Me => "Профиль",
            Tab::Computers => "Мои компьютеры",
            Tab::Look => "Внешний вид",
            Tab::Sound => "Звук и голос",
            Tab::Space => "Файлы и место",
            Tab::Friends => "Друзья",
            Tab::Roles => "Роли",
            Tab::Ways => "Связь",
            Tab::About => "О программе",
        }
    }

    pub const ME_LEAD: &str = "Таким тебя видят друзья. Пробуй спокойно: им ничего не уйдёт, пока не нажмёшь «Сохранить».";
    pub const COMPUTERS_LEAD: &str = "Можно сидеть сразу с нескольких. Переписка и профиль у них \
                                      общие, а внешний вид и звук у каждого свои.";
    pub const LOOK_LEAD: &str = "Меняется сразу и только у тебя.";
    pub const SOUND_LEAD: &str = "Те же настройки открываются из голосовой комнаты.";
    pub const SPACE_LEAD: &str =
        "Программа хранит у себя то, что ты открывал, и сама убирает старое.";
    pub const ROLES_LEAD: &str =
        "Роль даёт права и подпись возле имени. У каждого друга одна роль.";
    pub const WAYS_LEAD: &str = "Компьютеры друзей говорят друг с другом сами, без сервера.";
    pub const ABOUT_LEAD: &str = "Мессенджер для своих, без сервера посередине.";

    pub fn friends_lead(all: usize, online: usize) -> String {
        let people = super::counted(all, ["человек", "человека", "человек"]);
        format!("{all} {people}, в сети {online}.")
    }

    pub const LICENCE: &str = "Программа свободная, под лицензией GPL-3.0: её код можно читать, менять и отдавать дальше.";
    pub const START: &str = "Запуск";
}

/// Those that belong to the person.
pub mod computers {
    use gpui_kit::SharedString;
    use jiff::civil::Date;

    pub const COME_IN: &str = "Войти на другом компьютере";
    pub const THIS: &str = "Этот компьютер";
    pub const ANOTHER: &str = "Другой твой компьютер";
    /// It has not said it yet.
    pub const NAMELESS: &str = "Компьютер без имени";

    pub fn online(is_online: bool) -> &'static str {
        match is_online {
            true => "в сети",
            false => "не в сети",
        }
    }

    pub fn added(day: Date, today: Date) -> String {
        format!("добавлен {}", super::day(day, today).to_lowercase())
    }

    pub fn called(name: Option<&str>) -> SharedString {
        name.unwrap_or(NAMELESS).to_string().into()
    }

    pub fn cut_off(name: &str) -> String {
        format!("Отключить «{name}»?")
    }

    pub const ONE_MORE: &str = "Добавить ещё один";
    pub const ONE_MORE_ABOUT: &str = "Поставь ARAvan на другой компьютер, выбери «Я уже в \
                                      группе», вставь ссылку и введи свои 24 слова. Там же \
                                      спросят, что стало со старым: остаётся у тебя или его \
                                      украли. Украденный отключится сразу.";
    pub const COPY_LINK: &str = "Скопировать ссылку";
    pub const WHY_WORDS: &str = "Почему нужны 24 слова";
    pub const WHY_WORDS_ABOUT: &str = "Они доказывают, что это ты, а не кто-то с твоей ссылкой. \
                                       С компьютера они стираются, как только записаны, поэтому \
                                       украсть их вместе с ним нельзя. Отключить свой компьютер \
                                       тоже можно только с ними.";
    pub const BAD_DAY: &str = "Если случилась беда";
}

/// Who may do what.
pub mod roles {
    use aravan_protocol::Right;

    pub const ROLES: &str = "Роли";
    pub const FOUNDER: &str = "Создатель";
    pub const ADMIN: &str = "Админ";
    pub const EVERYONE: &str = "Все друзья";
    /// On the card of a friend.
    pub const NONE: &str = "Без роли";
    pub const ROLE_OF_FRIEND: &str = "Роль, меняется сразу";

    pub const NEW: &str = "Новая роль";
    pub const NAME: &str = "Имя роли";
    pub const COLOUR: &str = "Цвет роли";
    pub const HOLDERS: &str = "У кого она";
    pub const NO_HOLDERS: &str = "Дать её пока некому.";
    pub const DELETE: &str = "Удалить роль";

    pub const FOUNDER_ABOUT: &str = "Тот, кто создал группу. Может всё, и убрать его не может \
                                     никто. Второго создателя не бывает.";
    pub const ADMIN_ABOUT: &str = "Может всё. Не может убрать только создателя и тех, кто стал \
                                   админом раньше.";
    pub const EVERYONE_ABOUT: &str = "То, что можно каждому, и новичку тоже. Писать, говорить и \
                                      слать файлы можно и так.";

    pub const PLACES: &str = "Каналы и комнаты";
    pub const PEOPLE: &str = "Люди";
    pub const ORDER: &str = "Порядок";

    pub const NOT_ALL: &str = "Почему не всё можно включить";
    pub const NOT_ALL_ABOUT: &str = "Убирать людей и раздавать роли может только админ. Так вор, \
                                     который сел за компьютер друга, не выгонит всех остальных. \
                                     Поэтому в своих ролях этих прав нет.";
    pub const FOR_ALL: &str = "Это и так можно каждому.";

    /// What it is called, and what it means.
    pub fn right(right: Right) -> [&'static str; 2] {
        match right {
            Right::MakePlaces => ["Создавать и менять", "Имя, иконка, цвет и место за окном."],
            Right::DropPlaces => [
                "Удалять",
                "Вместе с каналом у всех пропадает его переписка.",
            ],
            Right::Invite => [
                "Приглашать друзей",
                "Создавать ссылки и отменять свои. Одна ссылка пускает одного человека.",
            ],
            Right::Judge => [
                "Решать о людях и ролях",
                "Приостанавливать, убирать и раздавать роли всем, кроме тех, кто стал админом \
                 раньше.",
            ],
            Right::Clean => [
                "Удалять чужие сообщения",
                "На их месте останется пометка, что сообщение удалено.",
            ],
            Right::NameGroup => ["Менять название группы", "Новое название увидят все."],
            Right::BlockFiles => ["Запрещать файлы", "Запрещённый файл стирается у всех."],
            Right::MakeStories => [
                "Создавать и менять события",
                "Добавлять свои снимки может каждый и без этого.",
            ],
        }
    }

    pub const UNSAVED: &str = "Роли изменены, у друзей пока всё по-старому";
    pub const NAMELESS: &str = "Роли нужно имя";
    pub const SAVING: &str = "Сохраняю…";
    pub const SAVED: &str = "Новые права уже действуют";

    /// `why` is a sentence.
    pub fn not_saved(why: &str) -> String {
        format!("Роли не сохранены. {why}")
    }

    pub fn delete(name: &str) -> String {
        format!("{DELETE} «{name}»?")
    }

    pub const DELETE_ABOUT: &str = "Все, у кого она была, останутся в группе без роли. Для друзей \
                                    это случится, когда сохранишь.";

    pub const DO_MAKE_ADMIN: &str = "Сделать админом";

    pub fn make_admin(name: &str) -> String {
        format!("{DO_MAKE_ADMIN}: {name}?")
    }

    pub const MAKE_ADMIN_ABOUT: &str = "Сможет всё: приглашать и убирать людей, раздавать роли, \
                                        удалять каналы и чужие сообщения. Забрать права потом \
                                        сможешь ты и те, кто стал админом раньше тебя.";
}

/// How friends see the person.
pub mod me {
    use crate::guise::{Entrance, Frame};

    pub const HOW_SEEN: &str = "Как меня видят";
    pub const FRAME: &str = "Рамка";
    pub const NAME_AND_STATUS: &str = "Имя и статус";
    pub const NAMELESS: &str = "Без имени друзья тебя не узнают";
    pub const PREPARING: &str = "Фотография ещё готовится";

    /// `why` is a sentence.
    pub fn not_saved(why: &str) -> String {
        format!("Профиль не сохранён, друзья видят его прежним. {why}")
    }

    pub const PICTURE: &str = "Фотография";
    pub const CHOOSE_PICTURE: &str = "Выбрать";
    pub const CROP_PICTURE: &str = "Обрезать";
    pub const DRAWN_PICTURE: &str = "Вернуть рисунок";
    pub const TWO_COLOURS: &str = "Цвета имени и рамки";
    pub const OWN_NAME: &str = "Как тебя зовут";
    pub const PAIR: &str = "Готовые пары цветов";
    pub const PAIRS: [&str; 8] = [
        "Закат",
        "Барханы",
        "Оазис",
        "Мята",
        "Иней",
        "Лёд",
        "Сирень",
        "Персик",
    ];
    pub const COLOURS: &str = "Свои цвета";
    pub const FIRST_COLOUR: &str = "Первый цвет";
    pub const SECOND_COLOUR: &str = "Второй цвет";
    pub const SHINES: &str = "Имя переливается";
    pub const STATUS: &str = "Статус";
    pub const STATUS_EXAMPLE: &str = "Чем занят";
    pub const ENTRANCE: &str = "Появление в комнате";
    pub const ENTRANCE_ABOUT: &str = "Нажми, и увидишь его на карточке выше.";
    pub const ENTRANCE_CALM: &str =
        "Движение в окне убавлено, поэтому здесь ничего не сыграет. Друзья всё увидят.";

    pub const ITS_NAME: &str = "имя";
    pub const ITS_PICTURE: &str = "фотография";
    pub const ITS_FRAME: &str = "рамка";
    pub const ITS_COLOURS: &str = "цвета";
    pub const ITS_SHINE: &str = "переливание";
    pub const ITS_STATUS: &str = "статус";
    pub const ITS_ENTRANCE: &str = "появление";

    pub fn frame(frame: Frame) -> &'static str {
        match frame {
            Frame::None => "Без рамки",
            Frame::Caravan => "Караван",
            Frame::Fire => "Костёр",
            Frame::Orbit => "Орбиты",
            Frame::Aurora => "Сияние",
            Frame::Snow => "Сугроб",
            Frame::Petals => "Венок",
            Frame::Pixels => "Пиксели",
        }
    }

    pub fn entrance(entrance: Entrance) -> &'static str {
        match entrance {
            Entrance::Quiet => "Тихо",
            Entrance::Sparks => "Искры",
            Entrance::Salute => "Салют",
            Entrance::Bolt => "Молния",
            Entrance::Blizzard => "Метель",
            Entrance::Camel => "Верхом",
        }
    }
}

pub mod stories;

pub mod crop {
    pub const ZOOM: &str = "Увеличение";
    pub const NEARER: &str = "Ближе";
    pub const FARTHER: &str = "Дальше";
    pub const TURN: &str = "Повернуть";
    pub const PUT_BACK: &str = "Вернуть как было";
    pub const DONE: &str = "Готово";
    pub const SAMPLE: &str = "Так увидят друзья";

    pub fn times(zoom: f32) -> String {
        format!("×{zoom:.1}").replace('.', ",")
    }

    /// For those who do not see it.
    pub fn area(zoom: f32) -> String {
        format!("Рамка на картинке, {}", times(zoom))
    }
}

pub mod tray {
    pub const OPEN: &str = "Открыть";
    pub const QUIT: &str = "Выйти";
    pub const IN_A_ROOM: &str = "ты в голосовой комнате";
    pub const SHOWS: &str = "друзья видят твой экран";

    pub const STILL_SHOWS: &str = "Друзья всё ещё видят твой экран";
    pub const HOW_TO_STOP: &str = "Нажми, чтобы вернуться в окно и закончить показ.";
}

pub fn write_to(channel: &str) -> String {
    format!("Написать в «{channel}»")
}

/// `why` is a sentence.
pub fn waits_in(channel: &str, why: &str) -> String {
    format!("Сообщение не ушло и ждёт тебя в канале «{channel}». {why}")
}

/// The same while another one is being corrected.
pub fn waits_for_the_end(why: &str) -> String {
    format!("Сообщение не ушло. Оно вернётся, когда закончишь исправлять это. {why}")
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

pub fn calls(author: &str, channel: &str) -> String {
    format!("{author} зовёт тебя в «{channel}»")
}

fn new_messages(n: usize) -> &'static str {
    counted(n, ["новое сообщение", "новых сообщения", "новых сообщений"])
}

/// How many are in a voice room.
pub fn seated(n: usize) -> String {
    match n {
        0 => "никого".into(),
        n => format!("{n} {}", people(n)),
    }
}

fn people(n: usize) -> &'static str {
    counted(n, ["человек", "человека", "человек"])
}

pub fn time(at: &ZonedDateTime) -> String {
    at.strftime("%H:%M").to_string()
}

pub fn moment(at: &ZonedDateTime, today: Date) -> String {
    format!("{}, {}", day(at.date(), today), time(at))
}

pub fn in_channel(name: &str) -> String {
    format!("в «{name}»")
}

/// As they are said after a number.
pub(crate) const MONTHS: [&str; 12] = [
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

pub fn day(day: Date, today: Date) -> String {
    if day == today {
        return "Сегодня".into();
    }
    if today.yesterday().is_ok_and(|yesterday| day == yesterday) {
        return "Вчера".into();
    }
    date(day, today)
}

/// The same without «Сегодня».
pub fn date(day: Date, today: Date) -> String {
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
    fn long_address_is_shown_by_its_end() {
        let short = group::disguised("g\u{43e}ogle.com");
        assert!(short.contains("«g\u{43e}ogle.com»"), "{short}");
        let long = format!("{}.ya.ru.g\u{43e}ogle.com", "a".repeat(200));
        let long = group::disguised(&long);
        assert!(long.contains("a.ya.ru.g\u{43e}ogle.com»"), "{long}");
        assert!(long.contains("«…a") && long.chars().count() < 250, "{long}");
    }

    #[test]
    fn sizes_are_short() {
        use files::{come, size};
        const KB: u64 = 1024;
        const MB: u64 = KB * KB;
        for (bytes, words) in [
            (0, "0 байт"),
            (1023, "1023 байт"),
            (KB, "1 КБ"),
            (1536, "1,5 КБ"),
            (12 * KB + 700, "13 КБ"),
            (MB - 1, "1 МБ"),
            (412 * MB, "412 МБ"),
            (1434 * MB, "1,4 ГБ"),
            (u64::MAX, "16777216 ТБ"),
        ] {
            assert_eq!(size(bytes), words);
        }
        assert_eq!(come(216 * MB, 412 * MB), "216 из 412 МБ");
        assert_eq!(come(0, 3 * MB), "0 из 3 МБ");
        assert_eq!(come(10 * MB, 3 * MB), "3 из 3 МБ");
        assert_eq!(size(10 << 30), "10 ГБ");
        assert_eq!(come(0, 0), "0 из 0 байт");
    }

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
        assert_eq!(
            [0, 1, 3, 11].map(seated),
            ["никого", "1 человек", "3 человека", "11 человек"]
        );
        assert_eq!(news("Боря", "общий", 21), "«общий»: 21 новое сообщение");
        assert_eq!(news("Боря", "общий", 112), "«общий»: 112 новых сообщений");
        assert_eq!(news("Боря", "общий", 3), "«общий»: 3 новых сообщения");
    }

    #[test]
    fn spans_are_counted_in_russian() {
        const HOUR: u64 = 60 * MINUTE;
        const DAY: u64 = 24 * HOUR;
        let spans = [
            1,
            2 * MINUTE,
            HOUR - 1,
            HOUR,
            2 * HOUR,
            21 * HOUR,
            DAY,
            6 * DAY + 5,
            12 * DAY,
        ];
        assert_eq!(
            spans.map(span),
            [
                "1 минуту",
                "2 минуты",
                "59 минут",
                "1 час",
                "2 часа",
                "21 час",
                "1 день",
                "6 дней",
                "12 дней"
            ]
        );
        assert_eq!(household::ago(5), "только что");
        assert_eq!(household::ago(DAY), "1 день назад");
    }
}

pub mod news {
    pub const FETCH: &str = "Скачать";
    pub const NOT_NOW: &str = "Потом";
    pub const RESTART: &str = "Перезапустить и обновить";
    pub const OPEN_THE_PAGE: &str = "Открыть страницу";
    pub const CLOSE: &str = "Закрыть";
    pub const BY_HAND: &str =
        "Здесь программа не может обновить себя сама. Возьми новую версию на её странице.";
    pub const CHANGING: &str = "Обновляю…";
    pub const IN_A_CALL: &str = "Ты сейчас в разговоре, он прервётся на несколько секунд.";
    pub const UNSENT: &str = "Есть сообщение, которое ещё не отправлено, оно пропадёт.";
    pub const UNSAVED: &str = "Изменения в профиле не сохранены, они пропадут.";
    pub const LATER: &str = "Можно и потом: новая версия встанет сама при следующем запуске.";
    pub const TEAR_THE_CALL: &str = "Прервать разговор?";
    pub const RESTART_NOW: &str = "Перезапустить сейчас?";
    pub const NOT_FETCHED: &str = "Новая версия не скачалась. Проверь интернет и попробуй ещё раз.";
    pub const NOT_THAT: &str = "Пришло что-то не то, и программа это выбросила. Попробуй позже.";
    pub const NOT_KEPT: &str =
        "Новая версия скачалась, но не сохранилась. Проверь, осталось ли место на диске.";
    pub const NOT_PUT_ON: &str =
        "Не вышло заменить программу новой. Возьми новую версию на её странице.";

    pub fn is_out(version: &str) -> String {
        format!("Вышла версия {version}")
    }

    pub fn is_coming(percent: u8) -> String {
        format!("Скачиваю: {percent} %")
    }

    pub fn this_is(version: &str) -> String {
        format!("ARAvan {version}")
    }
}
