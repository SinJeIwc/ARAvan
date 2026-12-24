//! What went wrong, in words that help.

use aravan_core::CoreError;
use aravan_core::identity::IdentityError;
use aravan_core::journal::JournalError;
use aravan_core::net::{JoinError, NodeError};
use aravan_core::store::StoreError;
use aravan_protocol::{BodyError, JoinRefusal, Reject};

pub const NO_GROUP: &str = "Ты пока не в группе. Создай свою (create) или войди по ссылке (join).";

pub fn explain(error: &CoreError) -> String {
    match error {
        CoreError::AlreadyRunning => {
            "ARAvan с этим профилем уже запущен. Закрой другое окно и повтори.".into()
        }
        CoreError::AlreadyInGroup => {
            "Этот профиль уже в группе. Открой чат командой run или возьми другой: --profile ИМЯ."
                .into()
        }
        CoreError::KeysLost => {
            "История на месте, а ключей от неё нет. Вернись по своим 24 словам: \
             попроси у друга ссылку командой /device и запусти recover."
                .into()
        }
        CoreError::NotAdmin => "Это может только админ.".into(),
        CoreError::Unknown => "Такого сообщения или человека нет.".into(),
        CoreError::Link(_) => {
            "Ссылка не подходит. Скопируй её целиком, от aravan:// до последней буквы.".into()
        }
        CoreError::Folder(e) => format!("Не получается работать с папкой данных: {e}"),
        CoreError::Identity(e) => identity(e),
        CoreError::Join(e) => join(e),
        CoreError::Node(e) => node(e),
    }
}

fn identity(error: &IdentityError) -> String {
    match error {
        IdentityError::AlreadyExists => {
            "В этом профиле уже есть другой человек. Возьми новый профиль: --profile ИМЯ.".into()
        }
        IdentityError::Damaged => {
            "Сохранённые ключи повреждены. Войди заново по фразе из 24 слов в новом профиле.".into()
        }
        IdentityError::BadPhrase => {
            "Фраза не подходит. Нужны все 24 слова по порядку, без ошибок.".into()
        }
        IdentityError::Unavailable(e) => {
            format!("Хранилище паролей системы не отвечает: {e}")
        }
    }
}

fn join(error: &JoinError) -> String {
    match error {
        JoinError::Unreachable => "Никто из группы не отвечает. Попроси кого-нибудь открыть \
             ARAvan и повтори с той же ссылкой."
            .into(),
        JoinError::WrongClock { ahead_ms } => format!(
            "Часы на этом компьютере {} по сравнению с часами друга. Проверьте время на обоих \
             и повтори с той же ссылкой.",
            clock(*ahead_ms)
        ),
        JoinError::Refused(reason) => match reason {
            JoinRefusal::Incompatible => {
                "У тебя и у друзей разные версии ARAvan. Обновите обе и повтори.".into()
            }
            JoinRefusal::WrongGroup => "Эта ссылка из другой группы.".into(),
            JoinRefusal::BadCertificate => {
                "Этот компьютер отключён от группы. Войди по фразе в новом профиле.".into()
            }
            JoinRefusal::BadInvite => "Приглашение больше не действует. Попроси новое.".into(),
            JoinRefusal::InviteExpired => {
                "Приглашению больше семи дней, оно устарело. Попроси новое.".into()
            }
            JoinRefusal::InviteUsed => {
                "По этой ссылке уже кто-то вошёл. Попроси для себя отдельную.".into()
            }
            JoinRefusal::NotMember => {
                "В этой группе такого человека нет. Проверь фразу и ссылку.".into()
            }
        },
        JoinError::Node(e) => node(e),
    }
}

fn node(error: &NodeError) -> String {
    match error {
        NodeError::Journal(JournalError::Rejected(reason)) => match reason {
            Reject::Suspended => "Тебя приостановили, писать пока нельзя.".into(),
            Reject::NotMember | Reject::BadDevice => "Ты больше не в этой группе.".into(),
            Reject::NotAdmin => "Это может только админ.".into(),
            Reject::NotAuthor => "Это не твоё сообщение.".into(),
            Reject::LastAdmin => "Ты последний админ. Сначала назначь ещё одного.".into(),
            other => format!("Так нельзя: {other}"),
        },
        NodeError::Journal(JournalError::Body(BodyError::Limit(_)) | JournalError::TooLarge) => {
            "Слишком длинно. Раздели на несколько сообщений.".into()
        }
        NodeError::Journal(JournalError::Store(StoreError::NewerSchema)) => {
            "Историю записала более новая версия ARAvan. Обнови программу.".into()
        }
        NodeError::Journal(JournalError::OtherGroup) => {
            "В этом профиле история другой группы. Возьми новый: --profile ИМЯ.".into()
        }
        NodeError::Journal(e) => format!("Не получается записать историю: {e}"),
        NodeError::Stopped(_) => "ARAvan остановлен.".into(),
        NodeError::Network(e) => format!("Нет сети: {e}"),
    }
}

/// "спешат на 7 мин"
pub fn clock(ahead_ms: i64) -> String {
    let way = if ahead_ms > 0 {
        "спешат"
    } else {
        "отстают"
    };
    let minutes = (ahead_ms.unsigned_abs() + 30_000) / 60_000;
    match minutes {
        0..120 => format!("{way} на {minutes} мин"),
        _ => format!("{way} на {} ч", (minutes + 30) / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn clock_error_in_words() {
        assert_eq!(clock(7 * 60_000 + 200), "спешат на 7 мин");
        assert_eq!(clock(-61_000), "отстают на 1 мин");
        assert_eq!(clock(-3 * 3_600_000), "отстают на 3 ч");
    }
}
