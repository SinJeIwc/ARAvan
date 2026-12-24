//! What went wrong and which command helps.

use aravan_core::CoreError;
use aravan_core::identity::IdentityError;
use aravan_core::journal::JournalError;
use aravan_core::net::{JoinError, NodeError};
use aravan_protocol::JoinRefusal;

pub const NO_GROUP: &str = "Ты пока не в группе. Создай свою (create) или войди по ссылке (join).";

const NEW_PROFILE: &str = "Возьми новый профиль: --profile ИМЯ.";

pub fn explain(error: &CoreError) -> String {
    let what = aravan_words::explain(error);
    match advice(error) {
        Some(advice) => format!("{what} {advice}"),
        None => what,
    }
}

fn advice(error: &CoreError) -> Option<&'static str> {
    Some(match error {
        CoreError::AlreadyRunning => "Закрой другое окно и повтори.",
        CoreError::AlreadyInGroup => {
            "Открой чат командой run или возьми новый профиль: --profile ИМЯ."
        }
        CoreError::KeysLost => "Попроси у друга ссылку командой /device и запусти recover.",
        CoreError::Identity(IdentityError::AlreadyExists | IdentityError::Damaged)
        | CoreError::Join(JoinError::Refused(JoinRefusal::BadCertificate))
        | CoreError::Node(NodeError::Journal(JournalError::OtherGroup)) => NEW_PROFILE,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_keys_suggest_the_recover_command() {
        let text = explain(&CoreError::KeysLost);
        assert!(
            text.contains("24 словам") && text.contains("recover"),
            "{text}"
        );
        assert_eq!(explain(&CoreError::NotAdmin), "Это может только админ.");
    }
}
