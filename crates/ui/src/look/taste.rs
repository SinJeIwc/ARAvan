//! Everything a person chooses about their window. A new setting is a new
//! field of [`Taste`]: files, themes and damaged values take care of
//! themselves.

use std::ops::RangeInclusive;

use gpui_kit::{App, Global};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::motion::Motion;
use crate::scene::{Hour, Logo, Place, Weather};

/// Below that, text cannot be read over a bright sky. In percent.
pub const GLASS: RangeInclusive<u8> = 70..=100;
pub const RADIUS: RangeInclusive<u8> = 0..=24;
pub const TEXT: RangeInclusive<u8> = 13..=18;

/// Main colours to begin with. Any other one will do as well.
pub const PAINTS: [u32; 7] = [
    0xff7a59, 0xffc145, 0x5fd38d, 0x3fc1c9, 0x5b8cff, 0xa97bff, 0xff7eb6,
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Taste {
    /// `None` is the one of the channel.
    pub place: Option<Place>,
    /// A picture of one's own instead of any place.
    pub picture: bool,
    /// `None` is by the clock.
    pub hour: Option<Hour>,
    /// `None` is as the place has it.
    pub weather: Option<Weather>,
    pub sheet: Sheet,
    /// How dense the sheet is.
    pub glass: u8,
    /// `None` is from the sky.
    #[serde(with = "colour")]
    pub accent: Option<u32>,
    pub radius: u8,
    pub text: u8,
    pub talk: Talk,
    pub motion: Motion,
    pub logo: Logo,
    /// Whether the camels walk over a game while the person sits in a room
    /// and looks at something else. Somebody who plays with the sound alone,
    /// or who wants nothing of their own over the game, turns it off.
    pub strip: bool,
}

/// What the messages lie on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sheet {
    #[default]
    Dark,
    Light,
    /// Whichever the computer is set to.
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Talk {
    #[default]
    Bubbles,
    Roomy,
    Dense,
}

impl Default for Taste {
    fn default() -> Self {
        Taste {
            place: None,
            picture: false,
            hour: None,
            weather: None,
            sheet: Sheet::default(),
            glass: *GLASS.end(),
            accent: None,
            radius: 14,
            text: 15,
            talk: Talk::default(),
            motion: Motion::default(),
            logo: Logo::default(),
            strip: true,
        }
    }
}

impl Taste {
    /// Whatever is not clear stays as it is by default, the rest is taken.
    pub fn from_json(text: &str) -> Taste {
        Taste::shared(text).unwrap_or_default()
    }

    /// The same, but `None` if it is not a taste at all.
    pub fn shared(text: &str) -> Option<Taste> {
        let text = text.trim_start_matches('\u{feff}');
        let saved: Map<String, Value> = serde_json::from_str(text).ok()?;
        let Ok(Value::Object(known)) = serde_json::to_value(Taste::default()) else {
            return None;
        };
        let mut clear = Map::new();
        for (name, value) in saved
            .into_iter()
            .filter(|(name, _)| known.contains_key(name))
        {
            clear.insert(name.clone(), value);
            if Taste::deserialize(&clear).is_err() {
                clear.remove(&name);
            }
        }
        let taste = Taste::deserialize(&clear).ok()?.fitted();
        (!clear.is_empty()).then_some(taste)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("there is nothing in it that could fail")
    }

    /// Before there were settings, one could choose one of these.
    pub fn from_theme(name: &str) -> Taste {
        let usual = Taste::default();
        match name {
            "day" => Taste {
                sheet: Sheet::Light,
                hour: Some(Hour::Day),
                ..usual
            },
            "midnight" => Taste {
                hour: Some(Hour::Night),
                motion: Motion::Still,
                ..usual
            },
            "hearth" => Taste {
                place: Some(Place::Dunes),
                hour: Some(Hour::Evening),
                weather: Some(Weather::Embers),
                ..usual
            },
            "system" => Taste {
                sheet: Sheet::System,
                ..usual
            },
            _ => usual,
        }
    }

    fn fitted(mut self) -> Taste {
        let fit = |value: u8, range: RangeInclusive<u8>| value.clamp(*range.start(), *range.end());
        self.glass = fit(self.glass, GLASS);
        self.radius = fit(self.radius, RADIUS);
        self.text = fit(self.text, TEXT);
        self
    }
}

#[derive(Default)]
struct Chosen(Taste);

impl Global for Chosen {}

pub(super) fn init(cx: &mut App) {
    cx.set_global(Chosen::default());
}

pub fn taste(cx: &App) -> &Taste {
    &cx.global::<Chosen>().0
}

/// All windows follow it at once, and the program is told to remember it.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Taste)) {
    let mut new = taste(cx).clone();
    change(&mut new);
    let new = new.fitted();
    if new != *taste(cx) {
        cx.set_global(Chosen(new));
        super::dress::dress(cx);
    }
}

/// The same as [`on_change`], for the program itself.
pub fn watch(cx: &mut App, act: impl FnMut(&mut App) + 'static) -> gpui_kit::Subscription {
    cx.observe_global::<Chosen>(act)
}

/// Calls back whenever something is chosen.
pub fn on_change<T: 'static>(
    cx: &mut gpui_kit::Context<T>,
    act: impl FnMut(&mut T, &mut gpui_kit::Context<T>) + 'static,
) -> gpui_kit::Subscription {
    cx.observe_global::<Chosen>(act)
}

/// `#ffb765`, as people write colours.
mod colour {
    use serde::{Deserialize as _, Deserializer, Serialize as _, Serializer, de::Error as _};

    pub fn serialize<S: Serializer>(colour: &Option<u32>, to: S) -> Result<S::Ok, S::Error> {
        colour
            .map(|colour| format!("#{:06x}", colour & 0xff_ffff))
            .serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<u32>, D::Error> {
        let Some(text) = Option::<String>::deserialize(from)? else {
            return Ok(None);
        };
        let digits = text.strip_prefix('#').filter(|digits| {
            digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
        });
        let digits = digits.ok_or_else(|| D::Error::custom("not a colour"))?;
        u32::from_str_radix(digits, 16)
            .map(Some)
            .map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strange() -> Taste {
        Taste {
            place: Some(Place::Sea),
            picture: true,
            hour: Some(Hour::Night),
            weather: Some(Weather::Fireflies),
            sheet: Sheet::System,
            glass: 81,
            accent: Some(0x00ff7f),
            radius: 3,
            text: 17,
            talk: Talk::Bubbles,
            motion: Motion::Calm,
            logo: Logo::Loaf,
            strip: false,
        }
    }

    #[test]
    fn taste_survives_a_restart() {
        for taste in [Taste::default(), strange()] {
            assert_eq!(Taste::from_json(&taste.to_json()), taste);
        }
        // People may want to change the file by hand.
        let file = strange().to_json();
        for line in [
            "\"accent\": \"#00ff7f\"",
            "\"place\": \"sea\"",
            "\"glass\": 81",
        ] {
            assert!(file.contains(line), "{line} in {file}");
        }
    }

    #[test]
    fn damaged_taste_is_repaired() {
        for nothing in ["", "{", "[1, 2]", "null", "\"dunes\"", "\0\u{feff}{}"] {
            assert_eq!(Taste::from_json(nothing), Taste::default(), "{nothing}");
        }
        let file = r##"{
            "place": "moon", "glass": 5, "radius": 200, "text": 9000, "accent": "red",
            "sheet": "light", "motion": {"legs": 4}, "hour": "night", "picture": 1,
            "talk": "bubbles", "horns": true
        }"##;
        let repaired = Taste {
            glass: 70,
            radius: 24,
            sheet: Sheet::Light,
            hour: Some(Hour::Night),
            talk: Talk::Bubbles,
            ..Taste::default()
        };
        assert_eq!(Taste::from_json(file), repaired);
        for colour in ["#12345", "#1234567", "#-12345", "#zzzzzz", "", "#ффффф"] {
            let file = format!(r#"{{"accent": "{colour}", "text": 13}}"#);
            let taste = Taste::from_json(&file);
            assert_eq!((taste.accent, taste.text), (None, 13), "{colour}");
        }
    }

    #[test]
    fn old_look_wears_the_first_logo() {
        let old = Taste::from_json(r#"{"sheet": "light", "radius": 3}"#);
        assert_eq!((old.logo, old.radius), (Logo::Face, 3));
        let odd = Taste::from_json(r#"{"logo": "dragon", "radius": 3}"#);
        assert_eq!((odd.logo, odd.radius), (Logo::Face, 3));
    }

    #[test]
    fn chosen_talk_stays() {
        let chosen = Taste::from_json(r#"{"talk": "roomy", "radius": 3}"#);
        assert_eq!(chosen.talk, Talk::Roomy);
        let old = Taste::from_json(r#"{"radius": 3}"#);
        assert_eq!(
            (old.talk, Taste::default().talk),
            (Talk::Bubbles, Talk::Bubbles)
        );
    }

    #[test]
    fn old_theme_becomes_a_taste() {
        assert_eq!(Taste::from_theme("glow"), Taste::default());
        assert_eq!(Taste::from_theme("solarized"), Taste::default());
        let day = Taste::from_theme("day");
        assert_eq!((day.sheet, day.hour), (Sheet::Light, Some(Hour::Day)));
        let midnight = Taste::from_theme("midnight");
        assert_eq!(midnight.motion, Motion::Still);
        assert_eq!(
            (midnight.sheet, midnight.hour),
            (Sheet::Dark, Some(Hour::Night))
        );
        let hearth = Taste::from_theme("hearth");
        assert_eq!(
            (hearth.place, hearth.hour),
            (Some(Place::Dunes), Some(Hour::Evening))
        );
        assert_eq!(hearth.weather, Some(Weather::Embers));
        assert_eq!(Taste::from_theme("system").sheet, Sheet::System);
    }

    #[gpui_kit::test]
    fn change_stays_within_bounds(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::look::init(cx);
            change(cx, |taste| (taste.glass, taste.text) = (0, 255));
            assert_eq!((taste(cx).glass, taste(cx).text), (70, 18));
        });
    }
}
