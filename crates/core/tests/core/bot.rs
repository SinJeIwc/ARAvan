//! The model is told what really happened in the channel, and what it says
//! back is only for the one who asked.

use std::sync::Mutex;

use aravan_core::mind::{Answered, Ask, Mind, MindError, NoMind};
use aravan_core::{Core, CoreError};

use super::{Home, channel, texts};

/// A model that says the same thing to everything and remembers what it heard.
struct Parrot {
    says: Box<dyn Fn() -> Result<String, MindError> + Send + Sync>,
    heard: Mutex<Vec<String>>,
}

impl Parrot {
    fn says(what: &'static str) -> Parrot {
        Parrot {
            says: Box::new(move || Ok(what.into())),
            heard: Mutex::default(),
        }
    }

    fn cannot(trouble: fn() -> MindError) -> Parrot {
        Parrot {
            says: Box::new(move || Err(trouble())),
            heard: Mutex::default(),
        }
    }

    /// Everything it was told, rules and question together.
    fn heard(&self) -> String {
        self.heard.lock().unwrap().join("\n")
    }
}

impl Mind for Parrot {
    fn answer<'a>(&'a self, ask: Ask) -> Answered<'a> {
        self.heard
            .lock()
            .unwrap()
            .push(ask.rules + "\n" + &ask.talk);
        Box::pin(std::future::ready((self.says)()))
    }

    fn model(&self) -> &str {
        "попугай"
    }
}

#[tokio::test]
async fn the_day_is_summed_up_out_of_the_real_talk() {
    let home = Home::new();
    let anya = home.create().await;
    let channel = channel(&anya).await;
    anya.send(channel, "купил билеты в кино", None)
        .await
        .unwrap();
    anya.send(channel, "на девять вечера", None).await.unwrap();

    let parrot = Parrot::says("Говорили про кино.");
    let said = anya.day_summary(&parrot, channel).await.unwrap();
    assert_eq!(said, "Говорили про кино.");
    let heard = parrot.heard();
    assert!(heard.contains("купил билеты в кино"), "{heard}");
    assert!(heard.contains("на девять вечера"), "{heard}");
    assert!(heard.contains("Аня"), "the name of whoever wrote it");
    assert!(heard.contains("— сообщений здесь: 2"), "{heard}");

    // The summary is a note for the one who asked: the history knows nothing
    // of it, so friends will never hear it either.
    assert_eq!(
        texts(&anya).await,
        ["купил билеты в кино", "на девять вечера"]
    );
    anya.stop().await;
}

#[tokio::test]
async fn a_question_is_asked_about_this_very_channel() {
    let home = Home::new();
    let anya = home.create().await;
    let channel = channel(&anya).await;
    anya.send(channel, "вчера доделал крышу", None)
        .await
        .unwrap();

    let parrot = Parrot::says("Крышу.");
    let question = "что я доделал?";
    assert_eq!(
        anya.bot_answer(&parrot, channel, question).await.unwrap(),
        "Крышу."
    );
    let heard = parrot.heard();
    assert!(heard.contains("Вопрос: что я доделал?"), "{heard}");
    assert!(heard.contains("вчера доделал крышу"), "{heard}");
    // So that "я" in a question is somebody.
    assert!(heard.contains("Спрашивает: Аня."), "{heard}");
    anya.stop().await;
}

/// A question about the voice rooms has no answer in the history, and the
/// model must say so instead of making one up.
#[tokio::test]
async fn the_model_hears_what_the_history_does_not_keep() {
    let home = Home::new();
    let anya = home.create().await;
    let channel = channel(&anya).await;
    let parrot = Parrot::says("Этого в переписке нет.");
    let question = "сколько времени я провёл в войсе?";
    anya.bot_answer(&parrot, channel, question).await.unwrap();
    let heard = parrot.heard();
    assert!(heard.contains("Про голосовые комнаты"), "{heard}");
    assert!(
        heard.contains("Интернета у тебя нет"),
        "and nothing about weather"
    );
    assert!(heard.contains("Ничего не придумывай"), "{heard}");
    anya.stop().await;
}

#[tokio::test]
async fn a_computer_without_a_model_is_not_a_broken_one() {
    let home = Home::new();
    let anya = home.create().await;
    let channel = channel(&anya).await;
    let silent = anya.day_summary(&NoMind, channel).await.unwrap_err();
    assert!(
        matches!(silent, CoreError::Mind(MindError::Silent)),
        "{silent:?}"
    );

    // Everything else goes on as before.
    anya.send(channel, "ну и ладно", None).await.unwrap();
    assert_eq!(texts(&anya).await, ["ну и ладно"]);
    anya.stop().await;
}

#[tokio::test]
async fn nonsense_from_the_model_is_a_trouble_and_nothing_more() {
    let home = Home::new();
    let anya = home.create().await;
    let channel = channel(&anya).await;
    for trouble in [
        (|| MindError::Nonsense) as fn() -> MindError,
        || MindError::TooSlow,
        || MindError::NoSuchModel("qwen2.5:7b".into()),
        || MindError::Refused("что-то не так".into()),
    ] {
        let parrot = Parrot::cannot(trouble);
        let said = anya.day_summary(&parrot, channel).await;
        assert!(matches!(said, Err(CoreError::Mind(_))), "{said:?}");
    }
    assert!(still_works(&anya, channel).await);
    anya.stop().await;
}

#[tokio::test]
async fn a_question_about_nothing_never_reaches_the_model() {
    let home = Home::new();
    let anya = home.create().await;
    let channel = channel(&anya).await;
    let parrot = Parrot::says("не спросили");
    for empty in ["", "   ", "\n\t "] {
        let said = anya.bot_answer(&parrot, channel, empty).await;
        let Err(CoreError::Mind(MindError::NoQuestion)) = said else {
            panic!("asked all the same: {said:?}");
        };
    }
    assert!(parrot.heard().is_empty(), "the model was not bothered");
    anya.stop().await;
}

async fn still_works(core: &Core, channel: aravan_protocol::ChannelId) -> bool {
    core.send(channel, "всё равно пишем", None).await.is_ok()
}
