//! What went wrong and which command helps.

use aravan_core::CoreError;
use aravan_core::identity::IdentityError;
use aravan_core::journal::JournalError;
use aravan_core::net::{JoinError, NodeError};
use aravan_core::store::StoreError;
use aravan_protocol::JoinRefusal;

pub const NO_GROUP: &str = "Ты пока не в группе. Создай свою (create) или войди по ссылке (join).";

const COME_BACK: &str = "Попроси у друга ссылку командой /device и запусти recover.";
const NEW_PROFILE: &str = "Возьми новый профиль: --profile ИМЯ.";

pub fn explain(error: &CoreError) -> String {
    let what = aravan_words::explain(error);
    match advice(error) {
        Some(advice) => format!("{what} {advice}"),
        None => what,
    }
}

/// "6 дн", "5 ч", "12 мин"
pub fn duration(ms: u64) -> String {
    const MINUTE: u64 = 60_000;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    match ms {
        DAY.. => format!("{} дн", ms / DAY),
        HOUR.. => format!("{} ч", ms / HOUR),
        _ => format!("{} мин", ms / MINUTE),
    }
}

fn advice(error: &CoreError) -> Option<&'static str> {
    Some(match error {
        CoreError::AlreadyRunning => "Закрой другое окно и повтори.",
        CoreError::AlreadyInGroup => {
            "Открой чат командой run или возьми новый профиль: --profile ИМЯ."
        }
        CoreError::KeysLost | CoreError::Identity(IdentityError::Damaged) => COME_BACK,
        CoreError::Join(JoinError::Refused(JoinRefusal::BadCertificate)) => {
            "Попроси у друга ссылку командой /device и запусти recover. А если тебя удаляли, \
             возьми новый профиль: --profile ИМЯ."
        }
        CoreError::Node(NodeError::Journal(
            JournalError::OtherGroup | JournalError::Store(StoreError::OlderFormat),
        )) => NEW_PROFILE,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_in_words() {
        assert_eq!(duration(7 * 24 * 3_600_000), "7 дн");
        assert_eq!(duration(24 * 3_600_000 - 1), "23 ч");
        assert_eq!(duration(3_599_999), "59 мин");
        assert_eq!(duration(0), "0 мин");
    }

    #[test]
    fn lost_keys_suggest_the_recover_command() {
        let text = explain(&CoreError::KeysLost);
        assert!(
            text.contains("24 словам") && text.contains("recover"),
            "{text}"
        );
        assert_eq!(explain(&CoreError::NoFile), "Этот файл ещё не скачан.");
    }
}
