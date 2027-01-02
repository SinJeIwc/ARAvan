//! What went wrong, in words that help. The terminal and the window say the
//! same, so there is nothing here about commands or buttons.
#![forbid(unsafe_code)]

mod network;

use std::io::ErrorKind;

use aravan_core::files::Danger;
use aravan_core::identity::IdentityError;
use aravan_core::journal::JournalError;
use aravan_core::mind::MindError;
use aravan_core::net::{JoinError, NodeError};
use aravan_core::screen::ScreenError;
use aravan_core::sound::Trouble;
use aravan_core::store::StoreError;
use aravan_core::view::{Decision, clean_line};
use aravan_core::{CoreError, CoreEvent};
use aravan_protocol::{
    Body, BodyError, Closings, JoinRefusal, MAX_ATTACHMENTS, PROTOCOL_VERSION, Reject, Role,
    RoleCard,
};

pub use network::{Network, network};

pub fn explain(error: &CoreError) -> String {
    match error {
        CoreError::AlreadyRunning => "ARAvan здесь уже запущен.".into(),
        CoreError::AlreadyInGroup => "Здесь уже есть группа.".into(),
        CoreError::KeysLost => {
            "История на месте, а ключей от неё нет. Вернись по своим 24 словам.".into()
        }
        CoreError::PhraseInText => {
            "Это похоже на твои 24 слова, поэтому сообщение не отправлено. Кто их узнает, \
             сможет стать тобой."
                .into()
        }
        CoreError::Unknown => "Такого сообщения, человека или комнаты нет.".into(),
        CoreError::PictureTooLarge => "Картинка слишком большая.".into(),
        CoreError::NotAPicture => "Это не похоже на картинку.".into(),
        CoreError::NoName => "Имя не может быть пустым.".into(),
        CoreError::TooManyFiles => {
            format!("В одном сообщении может быть не больше {MAX_ATTACHMENTS} файлов.")
        }
        CoreError::BadFile(name, e) => match e.kind() {
            ErrorKind::NotFound => format!("Файла «{name}» нет."),
            ErrorKind::IsADirectory => {
                format!("«{name}» — это папка. Упакуй её в архив и отправь его.")
            }
            _ => format!("Не получается прочитать «{name}»: {e}"),
        },
        CoreError::FileBlocked => "Админ заблокировал этот файл.".into(),
        CoreError::NoFile => "Этот файл ещё не скачан.".into(),
        CoreError::Link(_) => {
            "Ссылка не подходит. Скопируй её целиком, от aravan:// до последней буквы. Если она \
             целая, то у вас с другом разные версии ARAvan."
                .into()
        }
        CoreError::PhraseNeeded => {
            "Для этого нужны твои 24 слова. Одного компьютера мало, его могли и украсть.".into()
        }
        CoreError::StillStands => {
            "Тот компьютер отключён, но само решение осталось в силе. Отменить его может только \
             админ, который получил права раньше."
                .into()
        }
        CoreError::NotAPhoto(name) => {
            format!("«{name}» — не снимок и не видео, а в «Историях» только они.")
        }
        CoreError::StoriesExist => "«Истории» в группе уже есть, а вторые не нужны.".into(),
        CoreError::NoStories => "«Историй» в группе нет. Похоже, их только что удалили.".into(),
        CoreError::NotInRoom => "Это работает только в голосовой комнате.".into(),
        CoreError::Screen(e) => screen(e),
        CoreError::Mind(e) => model(e),
        CoreError::Folder(e) => format!("Не получается работать с папкой данных: {e}"),
        CoreError::Identity(e) => identity(e),
        CoreError::Join(e) => join(e),
        CoreError::Node(e) => node(e),
    }
}

/// What was decided about the group: "удаление: Вася".
pub fn decision(decision: &Decision) -> String {
    let role_named = |what, card: &RoleCard| format!("{what} «{}»", clean_line(&card.name));
    let what = match &decision.what {
        Body::MemberAdd { .. } => "новый человек в группе",
        Body::MemberRemove { .. } => "удаление",
        Body::MemberRole { role, .. } => match role {
            Role::Admin => "назначение админом",
            Role::Member => "снята роль",
            Role::Own(_) => "выдана роль",
        },
        Body::MemberSeen { .. } => "отметка, что уже написано",
        Body::RoleCreate(card) => return role_named("новая роль", card),
        Body::RoleEdit { role: None, .. } => "изменены права всех друзей",
        Body::RoleEdit { card, .. } => return role_named("изменена роль", card),
        Body::RoleDelete { .. } => "удалена роль",
        Body::MemberSuspend { suspended, .. } => match suspended {
            true => "приостановка",
            false => "конец приостановки",
        },
        Body::DeviceRevoke { .. } => "отключение компьютера",
        Body::InviteCreate { .. } => "новое приглашение",
        Body::InviteSeen { invites } => match names_nobody(invites) {
            true => "закрыты приглашения, по которым никто не вошёл",
            false => "кто вошёл по приглашению",
        },
        Body::InviteClose { invites } => match names_nobody(invites) {
            true => "отмена приглашения",
            false => "решение, кто вошёл по приглашению",
        },
        _ => "изменение в группе",
    };
    match decision.about.join(", ") {
        names if names.is_empty() => what.into(),
        names => format!("{what}: {names}"),
    }
}

fn names_nobody(invites: &Closings) -> bool {
    invites.iter().all(|(_, door)| door.is_none())
}

fn screen(error: &ScreenError) -> String {
    match error {
        ScreenError::Missing => "Этот компьютер не умеет работать с видео.".into(),
        ScreenError::NotAllowed => {
            "Система не даёт снимать экран. Разреши это в её настройках.".into()
        }
        ScreenError::Gone => "Этого окна больше нет.".into(),
        ScreenError::Broken(e) => format!("С экраном что-то не так: {e}"),
    }
}

/// The model works on this computer and nowhere else, so every trouble with
/// it is something the person can put right themselves.
fn model(error: &MindError) -> String {
    match error {
        MindError::Silent => {
            "Модель на этом компьютере молчит. Похоже, Ollama сейчас не запущена.".into()
        }
        MindError::NoSuchModel(name) => format!(
            "Модели «{name}» на этом компьютере нет. Её скачивают один раз, и дальше она \
             работает без интернета."
        ),
        MindError::TooSlow => {
            "Модель думает слишком долго. Попробуй ещё раз или возьми модель поменьше.".into()
        }
        MindError::Nonsense => "Модель ответила чем-то, что на ответ не похоже.".into(),
        MindError::Refused(said) => format!("Модель не взялась отвечать: {said}"),
        MindError::NoQuestion => "Вопроса нет. Напиши после команды, о чём спросить.".into(),
    }
}

fn identity(error: &IdentityError) -> String {
    match error {
        IdentityError::Damaged => {
            "Сохранённые ключи повреждены. Вернись по своим 24 словам.".into()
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
                "Этот компьютер отключён от группы. Вернись по своим 24 словам.".into()
            }
            JoinRefusal::BadInvite => "Приглашение больше не действует. Попроси новое.".into(),
            JoinRefusal::InviteExpired => {
                "Приглашению больше семи дней, оно устарело. Попроси новое.".into()
            }
            JoinRefusal::InviteUsed => {
                "По этой ссылке уже кто-то вошёл. Попроси для себя отдельную.".into()
            }
            JoinRefusal::InviteRevoked => {
                "Это приглашение отменили. Если тебя ждут, попроси новое.".into()
            }
            JoinRefusal::NotMember => {
                "В этой группе такого человека нет. Проверь фразу и ссылку.".into()
            }
            JoinRefusal::UnknownInvite => {
                "Друзья, которые сейчас в сети, про это приглашение ещё не слышали. Попроси того, \
                 кто его сделал, открыть ARAvan и повтори с той же ссылкой."
                    .into()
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
            Reject::NotAllowed => "Тебе это не разрешили. Попроси админа.".into(),
            Reject::UnknownRole => "Такой роли больше нет.".into(),
            Reject::NotSenior => {
                "Этот человек стал админом раньше тебя, решать за него ты не можешь.".into()
            }
            Reject::NotAuthor => "Это не твоё сообщение.".into(),
            Reject::InviteUsed => "По этому приглашению уже вошли, отменять поздно.".into(),
            Reject::InviteRevoked => "Это приглашение уже отменено.".into(),
            Reject::UnknownInvite => "Такого приглашения нет.".into(),
            Reject::InviteExpired => "Приглашение уже устарело.".into(),
            Reject::BadInvite => {
                "Это приглашение и так не действует: тот, кто его сделал, больше не может приглашать.".into()
            }
            Reject::AlreadyMember => "Этот человек уже в группе.".into(),
            Reject::NotConfirmed => {
                "Пока непонятно, как этот человек попал в группу. Удали его и пригласи заново."
                    .into()
            }
            Reject::NeedsOwnerKey => {
                "Это человек решает за себя сам, для этого нужны его 24 слова.".into()
            }
            Reject::AdminCannotBeSuspended => {
                "Приостановить себя нельзя. И нельзя сделать админом того, кто приостановлен."
                    .into()
            }
            other => format!("Так нельзя: {other}"),
        },
        NodeError::Journal(JournalError::LastAdmin) => {
            "Ты последний админ. Сначала назначь ещё одного.".into()
        }
        NodeError::Journal(JournalError::Body(BodyError::Limit("name"))) => {
            "Слишком длинное название. Сократи его.".into()
        }
        NodeError::Journal(JournalError::Body(BodyError::Limit(_)) | JournalError::TooLarge) => {
            "Слишком длинно. Раздели на несколько сообщений.".into()
        }
        NodeError::Journal(JournalError::Store(StoreError::NewerSchema)) => {
            "Историю записала более новая версия ARAvan. Обнови программу.".into()
        }
        NodeError::Journal(JournalError::Store(StoreError::OlderFormat)) => {
            "Эту историю записала пробная версия ARAvan, новая её прочитать не может. \
             Убери её из папки данных и создай группу заново."
                .into()
        }
        NodeError::Journal(JournalError::OtherGroup) => "Здесь лежит история другой группы.".into(),
        NodeError::Journal(e) => format!("Не получается записать историю: {e}"),
        NodeError::Stopped(_) => "ARAvan остановлен.".into(),
        NodeError::Folder(e) => format!("Не получается работать с папкой файлов: {e}"),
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

/// What a person should know about an event, `name` being the friend it is
/// about. `None` if it is not a trouble.
pub fn trouble(event: &CoreEvent, name: &str) -> Option<String> {
    Some(match event {
        CoreEvent::NotWelcome(_) => {
            "Друзья, которые сейчас в сети, не узнают этот компьютер. Либо они ещё не слышали о \
             тебе, либо тебя убрали из группы."
                .into()
        }
        CoreEvent::Incompatible { version, .. } if version.major < PROTOCOL_VERSION.major => {
            format!("{name}: старая версия ARAvan, там нужно обновиться.")
        }
        CoreEvent::Incompatible { .. } => format!("{name}: новая версия ARAvan. Обнови свою."),
        CoreEvent::WrongClock { ahead_ms, .. } => {
            let clock = clock(*ahead_ms);
            format!("{name}: часы {clock} по сравнению с твоими. Проверьте время.")
        }
        CoreEvent::LogForked { .. } => {
            format!("{name}: история раздвоилась. Нужно войти заново по 24 словам.")
        }
        CoreEvent::Failed(e) => format!("Историю больше не получается записать: {e}"),
        CoreEvent::FilesFailed(e) => format!("Файлы не получается сохранять: {e}"),
        CoreEvent::SoundTrouble(Trouble::Microphone(e)) => {
            format!("Микрофон не работает, поэтому тебя не слышно. Причина: {e}")
        }
        CoreEvent::SoundTrouble(Trouble::Speakers(e)) => {
            format!("Колонки не работают, поэтому ничего не слышно. Причина: {e}")
        }
        CoreEvent::ScreenEnded => "Показ закончился: этого окна больше нет.".into(),
        CoreEvent::RoomTakenOver => "Теперь ты в комнате с другого своего компьютера.".into(),
        CoreEvent::Message(_)
        | CoreEvent::MessageChanged(_)
        | CoreEvent::Notice(_)
        | CoreEvent::File(_)
        | CoreEvent::Files
        | CoreEvent::Album
        | CoreEvent::GroupChanged
        | CoreEvent::Read
        | CoreEvent::Presence
        | CoreEvent::Viewers
        | CoreEvent::PeerConnected(_)
        | CoreEvent::PeerDisconnected(_) => return None,
    })
}

/// "3,4 МБ"
pub fn size(bytes: u64) -> String {
    let (unit, name) = match bytes {
        0..KB => return format!("{bytes} Б"),
        KB..MB => (KB, "КБ"),
        MB..GB => (MB, "МБ"),
        GB.. => (GB, "ГБ"),
    };
    let tenths = (u128::from(bytes) * 10 + u128::from(unit) / 2) / u128::from(unit);
    match tenths {
        0..100 if tenths % 10 != 0 => format!("{},{} {name}", tenths / 10, tenths % 10),
        _ => format!("{} {name}", (tenths + 5) / 10),
    }
}

const KB: u64 = 1024;
const MB: u64 = 1024 * KB;
const GB: u64 = 1024 * MB;

/// Continues "game.exe, 3 МБ, …"
pub fn danger(danger: Danger) -> &'static str {
    match danger {
        Danger::Program => "это программа",
        Danger::Macros => "это документ, в котором может быть программа",
        Danger::Disk => "это образ диска, внутри может быть программа",
        Danger::Archive => "это архив, внутри может быть что угодно",
    }
}

/// Goes next to a file that is not what it seems.
pub const OPEN_WITH_CARE: &str = "Открывай, только если точно знаешь, от кого это и зачем.";

#[cfg(test)]
mod tests {
    use aravan_core::CoreError;
    use aravan_core::identity::IdentityError;
    use aravan_core::journal::JournalError;
    use aravan_core::net::{JoinError, NodeError};
    use aravan_core::store::StoreError;
    use aravan_core::view::Decision;
    use aravan_protocol::{
        Body, BodyError, DeviceId, EventId, JoinRefusal, Reject, Role, RoleCard, RoleId, Seen,
        UserId,
    };

    use aravan_core::mind::MindError;

    use super::{clock, decision, explain, size};

    /// Everything about the model is something the person can put right on
    /// their own computer, so every phrase says what is wrong with it.
    #[test]
    fn words_about_the_model_in_words() {
        let say = |trouble| explain(&CoreError::Mind(trouble));
        assert!(say(MindError::Silent).contains("Ollama"));
        let missing = say(MindError::NoSuchModel("qwen2.5:7b".into()));
        assert!(missing.contains("«qwen2.5:7b»"), "{missing}");
        assert!(missing.contains("без интернета"), "{missing}");
        assert!(say(MindError::TooSlow).contains("долго"));
        assert!(say(MindError::Nonsense).contains("не похоже"));
        assert!(say(MindError::Refused("нет места".into())).contains("нет места"));
        assert!(say(MindError::NoQuestion).contains("Вопроса нет"));
    }

    #[test]
    fn words_about_roles_in_words() {
        let card = |name: &str| RoleCard {
            name: name.into(),
            ..RoleCard::default()
        };
        let role = RoleId(EventId([1; 32]));
        let given = |role| Body::MemberRole {
            user: UserId([2; 32]),
            role,
            seen: Seen::default(),
            owner_sig: None,
        };
        let edited = |role| Body::RoleEdit {
            role,
            card: card("сто\nрож"),
        };
        for (what, about, words) in [
            (given(Role::Admin), "Боря", "назначение админом: Боря"),
            (given(Role::Member), "Боря", "снята роль: Боря"),
            (given(Role::Own(role)), "Боря", "выдана роль: Боря"),
            (Body::RoleCreate(card("сторож")), "", "новая роль «сторож»"),
            (edited(Some(role)), "", "изменена роль «сто рож»"),
            (edited(None), "", "изменены права всех друзей"),
            (Body::RoleDelete { role }, "", "удалена роль"),
        ] {
            assert_eq!(say(what, about), words);
        }
    }

    fn say(what: Body, about: &str) -> String {
        decision(&Decision {
            id: EventId([1; 32]),
            author: UserId([2; 32]),
            about: about.split_whitespace().map(str::to_string).collect(),
            device: DeviceId([3; 32]),
            seq: 4,
            at_ms: 5,
            what,
        })
    }

    #[test]
    fn words_about_invites_in_words() {
        let id = EventId([1; 32]);
        let seen = |doors: &[Option<EventId>]| Body::InviteSeen {
            invites: doors.iter().map(|door| (id, *door)).collect(),
        };
        let used = say(seen(&[None, Some(id)]), "Гена");
        assert_eq!(used, "кто вошёл по приглашению: Гена");
        assert_eq!(
            say(seen(&[None]), ""),
            "закрыты приглашения, по которым никто не вошёл"
        );
        let invites = vec![(id, None)];
        let cancelled = say(Body::InviteClose { invites }, "");
        assert_eq!(cancelled, "отмена приглашения");
    }

    #[test]
    fn long_name_is_not_a_long_message() {
        let too_long = |what| {
            let error = JournalError::Body(BodyError::Limit(what));
            explain(&CoreError::Node(NodeError::Journal(error)))
        };
        assert_eq!(too_long("name"), "Слишком длинное название. Сократи его.");
        assert!(too_long("text").contains("на несколько сообщений"));
    }

    #[test]
    fn clock_error_in_words() {
        assert_eq!(clock(7 * 60_000 + 200), "спешат на 7 мин");
        assert_eq!(clock(-61_000), "отстают на 1 мин");
        assert_eq!(clock(-3 * 3_600_000), "отстают на 3 ч");
    }

    #[test]
    fn size_in_words() {
        assert_eq!(size(1023), "1023 Б");
        assert_eq!(size(1024), "1 КБ");
        assert_eq!(size(1536 * 1024), "1,5 МБ");
        assert_eq!(size(25 * 1024 * 1024 - 1), "25 МБ");
        assert_eq!(size(4_700_000_000), "4,4 ГБ");
        assert_eq!(size(u64::MAX), "17179869184 ГБ");
    }

    #[test]
    fn explanations_do_not_mention_commands() {
        let refusals = [
            JoinRefusal::Incompatible,
            JoinRefusal::WrongGroup,
            JoinRefusal::BadCertificate,
            JoinRefusal::BadInvite,
            JoinRefusal::InviteExpired,
            JoinRefusal::InviteUsed,
            JoinRefusal::InviteRevoked,
            JoinRefusal::NotMember,
            JoinRefusal::UnknownInvite,
        ];
        let refusals = refusals.map(|reason| JoinError::Refused(reason).into());
        let journal = [
            JournalError::OtherGroup,
            JournalError::TooLarge,
            JournalError::Store(StoreError::OlderFormat),
            JournalError::Store(StoreError::NewerSchema),
            JournalError::Rejected(Reject::Suspended),
            JournalError::LastAdmin,
            JournalError::Rejected(Reject::UnknownInvite),
            JournalError::Rejected(Reject::NotSenior),
            JournalError::Rejected(Reject::NotConfirmed),
            JournalError::Rejected(Reject::InviteUsed),
            JournalError::Rejected(Reject::InviteRevoked),
        ];
        let journal = journal.map(|error| NodeError::Journal(error).into());
        let others = [
            CoreError::AlreadyRunning,
            CoreError::AlreadyInGroup,
            CoreError::KeysLost,
            CoreError::Unknown,
            CoreError::PictureTooLarge,
            CoreError::NotAPicture,
            CoreError::TooManyFiles,
            CoreError::FileBlocked,
            CoreError::NoFile,
            CoreError::NotAPhoto("море.jpg".into()),
            CoreError::StoriesExist,
            CoreError::NoStories,
            CoreError::PhraseNeeded,
            CoreError::StillStands,
            IdentityError::Damaged.into(),
            IdentityError::BadPhrase.into(),
            JoinError::Unreachable.into(),
            JoinError::WrongClock { ahead_ms: 9 }.into(),
        ];
        for error in refusals.into_iter().chain(journal).chain(others) {
            let text = explain(&error);
            let command = ["--", " /", "recover", "профил"];
            assert!(!command.iter().any(|c| text.contains(c)), "{text}");
            assert!(text.ends_with('.'), "{text}");
        }
    }
}
