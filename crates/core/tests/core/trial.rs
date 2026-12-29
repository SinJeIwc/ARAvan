//! A person listens to themselves before they go to a room.

use aravan_core::room::VoiceSettings;
use aravan_core::sound::Stage;

use super::voice::{friends, room, sees};
use super::*;

const LEFT: Duration = Duration::from_millis(4_500);

fn speaks(stage: Option<Stage>) -> bool {
    matches!(stage, Some(Stage::Speak { left }) if left < LEFT)
}

#[tokio::test(flavor = "multi_thread")]
async fn person_hears_themselves() {
    let all = friends(&["Аня"]).await;
    let (anya, booth) = (&all[0].core, &all[0].booth);
    assert!(anya.trial().is_none() && anya.level().is_none());
    anya.begin_trial().await.unwrap();
    assert_eq!(booth.open.load(SeqCst), 1);
    eventually("the voice", || async { anya.level() > Some(0.5) }).await;
    eventually("some words", || async { speaks(anya.trial()) }).await;
    assert!(booth.heard.lock().unwrap().is_none());
    anya.listen_to_trial();
    assert_eq!(anya.trial(), Some(Stage::Listen));
    booth.starts_to_hear().await;
    let over = Some(Stage::Over { heard: true });
    eventually("the end", || async { anya.trial() == over }).await;
    anya.end_trial().await;
    assert!(anya.trial().is_none() && anya.level().is_none());
    assert_eq!(booth.open.load(SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_else_hears_it_and_a_room_ends_it() {
    let all = friends(&["Аня", "Боря"]).await;
    let [anya, borya] = &all[..] else {
        unreachable!()
    };
    let room = room(&all).await;
    borya.core.join_room(room).await.unwrap();
    anya.core.begin_trial().await.unwrap();
    borya.booth.stops_hearing().await;
    sees(borya, &[borya]).await;

    anya.core.join_room(room).await.unwrap();
    assert!(anya.core.trial().is_none());
    assert_eq!(anya.booth.open.load(SeqCst), 1);
    borya.booth.starts_to_hear().await;
    eventually("the voice", || async { anya.core.level() > Some(0.5) }).await;
    // The microphone is busy.
    anya.core.begin_trial().await.unwrap();
    assert!(anya.core.trial().is_none());
    assert_eq!(anya.booth.open.load(SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn sliders_go_on_with_it_and_another_microphone_does_not() {
    let alone = friends(&["Аня"]).await.remove(0);
    let (anya, booth) = (alone.core, alone.booth);
    anya.begin_trial().await.unwrap();
    let deaf_to_all = VoiceSettings {
        gain: false,
        volume: 10,
        threshold: 100,
        ..VoiceSettings::default()
    };
    anya.set_voice_settings(deaf_to_all.clone()).await.unwrap();
    eventually("some words", || async { speaks(anya.trial()) }).await;
    assert!(anya.level() < Some(0.5), "{:?}", anya.level());
    let another = VoiceSettings {
        microphone: Some("Старый микрофон".into()),
        ..deaf_to_all
    };
    anya.set_voice_settings(another).await.unwrap();
    assert!(anya.trial().is_none());
    assert_eq!(booth.open.load(SeqCst), 0);

    anya.begin_trial().await.unwrap();
    anya.stop().await;
    assert_eq!(booth.open.load(SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_makes_themselves_unheard_by_mistake() {
    let all = friends(&["Аня"]).await;
    let anya = &all[0].core;
    let kept = async |volume, threshold| {
        let wanted = VoiceSettings {
            volume,
            threshold,
            ..VoiceSettings::default()
        };
        anya.set_voice_settings(wanted).await.unwrap();
        let settings = anya.voice_settings().await.unwrap();
        (settings.volume, settings.threshold)
    };
    assert_eq!(kept(150, 30).await, (150, 30));
    assert_eq!(kept(0, 0).await, (10, 0));
    assert_eq!(kept(u32::MAX, u32::MAX).await, (200, 100));
}
