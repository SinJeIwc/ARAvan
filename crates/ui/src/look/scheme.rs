//! Themes. Each of them is a file with colours in `assets/themes` and its own
//! way of painting the light behind the glass.

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeSet};
use gpui_kit::{App, Global, WindowAppearance};

use super::Light;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    /// Day or glow, whichever the computer is set to.
    System,
    #[default]
    Glow,
    Day,
    Midnight,
    Hearth,
}

impl Scheme {
    /// Everything but [`Scheme::System`], which only chooses between them.
    pub const REAL: [Scheme; 4] = [Scheme::Glow, Scheme::Day, Scheme::Midnight, Scheme::Hearth];

    /// The name for files. It must not change, or the choice is forgotten.
    pub fn name(self) -> &'static str {
        match self {
            Scheme::System => "system",
            Scheme::Glow => "glow",
            Scheme::Day => "day",
            Scheme::Midnight => "midnight",
            Scheme::Hearth => "hearth",
        }
    }

    pub fn named(name: &str) -> Option<Scheme> {
        let mut all = Scheme::REAL.into_iter().chain([Scheme::System]);
        all.find(|scheme| scheme.name() == name)
    }

    pub(super) fn file(self) -> &'static str {
        match self {
            Scheme::Day => include_str!("../../assets/themes/day.json"),
            Scheme::Midnight => include_str!("../../assets/themes/midnight.json"),
            Scheme::Hearth => include_str!("../../assets/themes/hearth.json"),
            Scheme::System | Scheme::Glow => include_str!("../../assets/themes/glow.json"),
        }
    }

    fn config(self) -> Rc<ThemeConfig> {
        let set: ThemeSet = serde_json::from_str(self.file()).expect("checked by a test");
        let theme = set.themes.into_iter().next();
        Rc::new(theme.expect("checked by a test"))
    }
}

struct Wardrobe {
    chosen: Scheme,
    system: WindowAppearance,
    light: &'static Light,
    themes: Vec<(Scheme, Rc<ThemeConfig>, Theme)>,
}

impl Global for Wardrobe {}

impl Wardrobe {
    fn worn(&self) -> Scheme {
        use WindowAppearance::{Light, VibrantLight};
        match (self.chosen, self.system) {
            (Scheme::System, Light | VibrantLight) => Scheme::Day,
            (Scheme::System, _) => Scheme::Glow,
            (scheme, _) => scheme,
        }
    }
}

pub(super) fn init(cx: &mut App) {
    let themes = Scheme::REAL.map(|scheme| {
        let config = scheme.config();
        let mut theme = Theme::default();
        theme.apply_config(&config);
        (scheme, config, theme)
    });
    let wardrobe = Wardrobe {
        chosen: Scheme::default(),
        system: cx.window_appearance(),
        light: Light::home(),
        themes: themes.into(),
    };
    cx.set_global(wardrobe);
    dress(cx);
}

/// What the person has chosen.
pub fn chosen(cx: &App) -> Scheme {
    cx.global::<Wardrobe>().chosen
}

/// What is on the screen. Never [`Scheme::System`].
pub fn worn(cx: &App) -> Scheme {
    cx.global::<Wardrobe>().worn()
}

/// Changes the theme of all windows.
pub fn wear(scheme: Scheme, cx: &mut App) {
    cx.global_mut::<Wardrobe>().chosen = scheme;
    dress(cx);
}

/// The person has switched the whole computer to light or to dark.
pub fn system_is(appearance: WindowAppearance, cx: &mut App) {
    let wardrobe = cx.global_mut::<Wardrobe>();
    let before = wardrobe.worn();
    wardrobe.system = appearance;
    if wardrobe.worn() != before {
        dress(cx);
    }
}

pub(super) fn light_is(light: &'static Light, cx: &mut App) {
    cx.global_mut::<Wardrobe>().light = light;
}

pub(super) fn light(cx: &App) -> &'static Light {
    cx.global::<Wardrobe>().light
}

pub(super) fn theme(scheme: Scheme, cx: &App) -> &Theme {
    let themes = &cx.global::<Wardrobe>().themes;
    let found = themes.iter().find(|(name, ..)| *name == scheme);
    &found.unwrap_or(&themes[0]).2
}

fn dress(cx: &mut App) {
    let wardrobe = cx.global::<Wardrobe>();
    let (worn, light) = (wardrobe.worn(), wardrobe.light);
    let found = wardrobe.themes.iter().find(|(name, ..)| *name == worn);
    if let Some(config) = found.map(|(_, config, _)| config.clone()) {
        Theme::update(cx, |theme| theme.apply_config(&config));
    }
    light.shine(cx);
}
