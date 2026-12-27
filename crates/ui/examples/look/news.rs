//! A new version that does not exist. `--news offered` is one that can be
//! fetched, `coming` and `ready` are what comes after, and with `by-hand` the
//! program cannot renew itself.

use std::time::Duration;

use aravan_ui::link::{News, Step, Update};
use tokio::sync::mpsc::UnboundedSender;

const ABOUT: &str = "Дорога стала веселее.\n\n\
    - Верблюды поют, если в комнате больше трёх человек.\n\
    - Экран друга открывается вдвое быстрее, даже если интернет так себе.\n\
    - В поиске можно выбрать, от кого было сообщение.\n\n\
    ### Мелочи\n\n\
    Починили погоду над степью: дождь больше не идёт вверх.";

fn news(step: Step) -> Update {
    Update::News(News {
        version: "0.2.0".into(),
        about: ABOUT.into(),
        step,
    })
}

pub fn first(said: Option<String>) -> Option<Update> {
    let step = match said.as_deref()? {
        "coming" => Step::Coming(62),
        "ready" => Step::Ready,
        "changing" => Step::Changing,
        "by-hand" => Step::ByHand,
        _ => Step::Offered,
    };
    Some(news(step))
}

pub fn fetch(updates: UnboundedSender<Update>) {
    std::thread::spawn(move || {
        for percent in (0..100).step_by(3) {
            let _ = updates.send(news(Step::Coming(percent)));
            std::thread::sleep(Duration::from_millis(120));
        }
        let _ = updates.send(news(Step::Ready));
    });
}
