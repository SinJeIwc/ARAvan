//! Looks that have a name and can be put on with one press.

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Sheet, Talk, Taste};
use crate::scene::{Hour, Place, Weather};
use crate::words::look as say;

pub const MOST_SETS: usize = 20;
/// In letters.
pub const SET_NAME: usize = 24;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub name: String,
    pub taste: Taste,
}

impl Set {
    /// `None` if nothing is left of the name.
    pub fn named(name: &str, taste: Taste) -> Option<Set> {
        let words: Vec<_> = name.split_whitespace().collect();
        let name: String = words.join(" ").chars().take(SET_NAME).collect();
        let name = name.trim_end().to_string();
        (!name.is_empty()).then_some(Set { name, taste })
    }
}

/// The program comes with these.
pub fn ready_sets() -> Vec<Set> {
    let usual = Taste::default();
    let sets = [
        (say::USUAL, usual.clone()),
        (
            say::CLEAR_DAY,
            Taste {
                sheet: Sheet::Light,
                hour: Some(Hour::Day),
                ..usual.clone()
            },
        ),
        (
            say::MIDNIGHT,
            Taste {
                hour: Some(Hour::Night),
                ..usual.clone()
            },
        ),
        (
            say::CAMPFIRE,
            Taste {
                place: Some(Place::Forest),
                hour: Some(Hour::Night),
                weather: Some(Weather::Embers),
                accent: Some(0xff7a59),
                ..usual.clone()
            },
        ),
        (
            say::FROST,
            Taste {
                place: Some(Place::Peaks),
                hour: Some(Hour::Morning),
                weather: Some(Weather::Snow),
                sheet: Sheet::Light,
                accent: Some(0x5b8cff),
                ..usual.clone()
            },
        ),
        (
            say::BY_THE_SEA,
            Taste {
                place: Some(Place::Sea),
                hour: Some(Hour::Evening),
                weather: Some(Weather::Clear),
                accent: Some(0xff7eb6),
                radius: 20,
                talk: Talk::Bubbles,
                ..usual
            },
        ),
    ];
    let sets = sets.into_iter().map(|(name, taste)| Set {
        name: name.into(),
        taste,
    });
    sets.collect()
}

/// Puts it where the one with the same name was. `false` if there is no room.
pub fn add_set(sets: &mut Vec<Set>, new: Set) -> bool {
    match sets.iter().position(|set| set.name == new.name) {
        Some(old) => sets[old] = new,
        None if sets.len() >= MOST_SETS => return false,
        None => sets.push(new),
    }
    true
}

pub fn sets_to_json(sets: &[Set]) -> String {
    serde_json::to_string_pretty(sets).expect("there is nothing in it that could fail")
}

/// Whatever is not a set is left out.
pub fn sets_from_json(text: &str) -> Vec<Set> {
    let text = text.trim_start_matches('\u{feff}');
    let mut sets = vec![];
    for saved in serde_json::from_str::<Vec<Value>>(text).unwrap_or_default() {
        let taste = Taste::shared(&saved["taste"].to_string());
        let set = taste.zip(saved["name"].as_str());
        if let Some(set) = set.and_then(|(taste, name)| Set::named(name, taste)) {
            add_set(&mut sets, set);
        }
    }
    sets
}

#[derive(Default)]
struct Kept(Vec<Set>);

impl Global for Kept {}

pub(super) fn init(cx: &mut App) {
    cx.set_global(Kept::default());
}

/// Those that the person has made.
pub fn own_sets(cx: &App) -> &[Set] {
    &cx.global::<Kept>().0
}

pub fn keep_sets(sets: Vec<Set>, cx: &mut App) {
    cx.set_global(Kept(sets));
}

pub fn on_new_sets<T: 'static>(
    cx: &mut gpui_kit::Context<T>,
    act: impl FnMut(&mut T, &mut gpui_kit::Context<T>) + 'static,
) -> gpui_kit::Subscription {
    cx.observe_global::<Kept>(act)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_survive_anything() {
        for nothing in ["", "{", "null", "{\"name\": \"x\"}", "[1, null, [], {}]"] {
            assert_eq!(sets_from_json(nothing), [], "{nothing}");
        }
        let long = "ы".repeat(1000);
        let file = format!(
            r#"[
                {{"name": "Вечер", "taste": {{"place": "sea"}}}},
                {{"name": " \n ", "taste": {{"place": "sea"}}}},
                {{"name": 7, "taste": {{"place": "sea"}}}},
                {{"name": "Без вида"}},
                {{"name": "{long}", "taste": {{"glass": 5, "horns": 2}}}},
                {{"name": "Вечер", "taste": {{"place": "peaks", "text": "big"}}}}
            ]"#
        );
        let sets = sets_from_json(&file);
        let names: Vec<_> = sets.iter().map(|set| set.name.clone()).collect();
        assert_eq!(names, ["Вечер".to_string(), "ы".repeat(SET_NAME)]);
        assert_eq!(sets[0].taste.place, Some(Place::Peaks), "the last one");
        assert_eq!(sets[1].taste.glass, 70);

        let sets = (0..100).map(|number| Set {
            name: number.to_string(),
            taste: Taste::default(),
        });
        let sets: Vec<_> = sets.collect();
        assert_eq!(sets_from_json(&sets_to_json(&sets)), sets[..MOST_SETS]);
    }

    #[test]
    fn ready_sets_are_different() {
        let sets = ready_sets();
        assert_eq!(sets[0].taste, Taste::default());
        for (number, set) in sets.iter().enumerate() {
            assert!(set.name.chars().count() <= 12, "it has little room");
            let others = &sets[number + 1..];
            assert!(others.iter().all(|other| other.taste != set.taste));
        }
    }
}
