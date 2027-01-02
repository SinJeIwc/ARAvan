//! The bot and the window: who waits for whom.

use std::sync::{Arc, Mutex};

use aravan_core::mind::{Answered, Ask, Mind, MindError, NoMind};
use aravan_ui::link::{Command, Said, Update};
use tokio::sync::Notify;

use super::*;

/// A model that says the same thing and remembers what it was asked.
struct Parrot {
    says: &'static str,
    heard: Mutex<Vec<String>>,
}

impl Parrot {
    fn new(says: &'static str) -> Arc<Parrot> {
        Arc::new(Parrot {
            says,
            heard: Mutex::default(),
        })
    }
}

impl Mind for Parrot {
    fn answer<'a>(&'a self, ask: Ask) -> Answered<'a> {
        self.heard.lock().unwrap().push(ask.talk);
        Box::pin(std::future::ready(Ok(self.says.into())))
    }

    fn model(&self) -> &str {
        "попугай"
    }
}

/// A model that thinks until it is told to stop, the way a real one thinks for
/// a minute over a day of talk.
#[derive(Default)]
struct Slow {
    /// Let go with `notify_one`: on a busy computer the task may not have
    /// begun waiting yet, and the permit waits for it.
    go: Notify,
}

impl Mind for Slow {
    fn answer<'a>(&'a self, _: Ask) -> Answered<'a> {
        Box::pin(async move {
            self.go.notified().await;
            Ok("Успел подумать.".into())
        })
    }

    fn model(&self) -> &str {
        "задумчивый"
    }
}

fn start_thinking(home: &Home, mind: Arc<dyn Mind>) -> Program {
    let computer = Computer {
        mind,
        ..computer(home)
    };
    launch(home.config(&[]), home, computer, None)
}

async fn said(link: &mut Link) -> Said {
    hear(link, |update| match update {
        Update::Bot(said) => Some(said),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_day_is_told_out_of_what_was_really_said() {
    let home = Home::new();
    let parrot = Parrot::new("Говорили про кино.");
    let program = start_thinking(&home, parrot.clone());
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;
    send(&link, channel, "купил билеты в кино");
    message(&mut link).await;

    order(&link, Command::SumUpTheDay(channel));
    let Said::Answer(answer) = said(&mut link).await else {
        panic!("no answer");
    };
    assert_eq!(answer, "Говорили про кино.");
    let heard = parrot.heard.lock().unwrap().join("\n");
    assert!(heard.contains("купил билеты в кино"), "{heard}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_is_answered_and_nobody_else_hears_it() {
    let home = Home::new();
    let parrot = Parrot::new("В кино.");
    let program = start_thinking(&home, parrot.clone());
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;

    order(
        &link,
        Command::AskBot {
            channel,
            question: "куда мы идём?".into(),
        },
    );
    let Said::Answer(answer) = said(&mut link).await else {
        panic!("no answer");
    };
    assert_eq!(answer, "В кино.");
    let heard = parrot.heard.lock().unwrap().join("\n");
    assert!(heard.contains("Вопрос: куда мы идём?"), "{heard}");
    // The question is not a message, so the channel is as empty as it was.
    order(&link, Command::Load { channel, count: 50 });
    assert!(page(&mut link).await.0.is_empty(), "the question was sent");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_without_a_model_says_so_in_words() {
    let home = Home::new();
    let program = start_thinking(&home, Arc::new(NoMind));
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;

    order(&link, Command::SumUpTheDay(channel));
    let Said::Trouble(trouble) = said(&mut link).await else {
        panic!("answered all the same");
    };
    assert!(trouble.contains("Ollama"), "{trouble}");

    // And writing goes on as before.
    send(&link, channel, "ну и ладно");
    assert_eq!(message(&mut link).await.text.as_deref(), Some("ну и ладно"));
}

/// The model takes seconds to think, and the window must not wait for it.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_waits_for_a_model_that_thinks_long() {
    let home = Home::new();
    let slow = Arc::new(Slow::default());
    let program = start_thinking(&home, slow.clone());
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;

    order(&link, Command::SumUpTheDay(channel));
    // While it is thinking, everything else is done at once.
    send(&link, channel, "пишем дальше");
    assert_eq!(
        message(&mut link).await.text.as_deref(),
        Some("пишем дальше")
    );

    slow.go.notify_one();
    let Said::Answer(answer) = said(&mut link).await else {
        panic!("no answer");
    };
    assert_eq!(answer, "Успел подумать.");
}

/// Whoever has put the note away is not waiting any more.
#[tokio::test(flavor = "multi_thread")]
async fn a_forgotten_question_brings_no_answer() {
    let home = Home::new();
    let slow = Arc::new(Slow::default());
    let program = start_thinking(&home, slow.clone());
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;

    order(&link, Command::SumUpTheDay(channel));
    order(&link, Command::ForgetBot);
    send(&link, channel, "и так сойдёт");
    message(&mut link).await;
    slow.go.notify_one();

    // Nothing of the bot comes after that, only what was asked for.
    order(&link, Command::Load { channel, count: 50 });
    let nothing = hear(&mut link, |update| match update {
        Update::Bot(_) => Some(true),
        Update::Page { .. } => Some(false),
        _ => None,
    });
    assert!(!nothing.await, "an answer came to a note that is gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_about_nothing_is_never_asked() {
    let home = Home::new();
    let parrot = Parrot::new("не спросили");
    let program = start_thinking(&home, parrot.clone());
    let mut link = program.engine.attach();
    create(&link);
    let channel = group(&mut link).await.channels[0].id;

    order(
        &link,
        Command::AskBot {
            channel,
            question: "   ".into(),
        },
    );
    let Said::Trouble(trouble) = said(&mut link).await else {
        panic!("answered all the same");
    };
    assert!(trouble.contains("Вопроса нет"), "{trouble}");
    assert!(parrot.heard.lock().unwrap().is_empty());
    let _ = MindError::NoQuestion;
}
