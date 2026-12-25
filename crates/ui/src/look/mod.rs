//! How the window looks: glass over a glow that every channel has of its own,
//! in one of several themes. The reasons and the measures are in `docs/design`.

pub mod face;
mod icons;
mod light;
mod preview;
mod scheme;
mod taste;

use gpui_kit::component::Theme;
use gpui_kit::{App, Hsla, Rems, rems};

pub use icons::Icons;
pub use light::Light;
pub use preview::preview;
pub use scheme::{Scheme, chosen, system_is, worn};
pub use taste::{GLASS, RADIUS, Sheet, TEXT, Talk, Taste, change, on_change, taste};

/// Call it once, before the first window.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    gpui_kit::component::set_locale("ru");
    taste::init(cx);
    scheme::init(cx);
}

fn dress(cx: &mut App) {
    let scheme = match taste(cx).sheet {
        Sheet::Dark => Scheme::Glow,
        Sheet::Light => Scheme::Day,
        Sheet::System => Scheme::System,
    };
    scheme::wear(scheme, cx);
}

/// What the kit calls by other names.
pub trait Look {
    /// The glass that the text lies on.
    fn panel(&self) -> Hsla;
    /// For what matters least, like the time of a message.
    fn faint(&self) -> Hsla;
}

impl Look for Theme {
    fn panel(&self) -> Hsla {
        self.sidebar
    }

    fn faint(&self) -> Hsla {
        self.foreground.opacity(0.5)
    }
}

/// Measures of the mockup, which was drawn with text of 15 points. They grow
/// together with the text.
pub fn dp(points: f32) -> Rems {
    rems(points / 15.)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use gpui_kit::{Rgba, TestAppContext, WindowAppearance};

    use super::scheme::wear;
    use super::*;

    fn blend(over: Rgba, under: [f32; 3]) -> [f32; 3] {
        let mix = |c: f32, u: f32| c * over.a + u * (1. - over.a);
        [
            mix(over.r, under[0]),
            mix(over.g, under[1]),
            mix(over.b, under[2]),
        ]
    }

    /// Contrast as WCAG counts it.
    fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
        let luminance = |c: [f32; 3]| {
            let linear = c.map(|c| match c <= 0.04045 {
                true => c / 12.92,
                false => ((c + 0.055) / 1.055).powf(2.4),
            });
            0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
        };
        let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
        a.max(b) / a.min(b)
    }

    #[gpui_kit::test]
    fn text_is_readable_in_every_theme_and_light(cx: &mut TestAppContext) {
        cx.update(init);
        for (scheme, light) in everything() {
            cx.update(|cx| {
                wear(scheme, cx);
                light.shine(cx);
                let theme = Theme::global(cx);
                let bare = blend(theme.background.into(), [0.; 3]);
                for under in light.extremes(scheme).unwrap_or([bare; 2]) {
                    let glass = blend(theme.panel().into(), under);
                    for (color, least) in [
                        (theme.foreground, 7.0),
                        (theme.muted_foreground, 4.5),
                        (theme.faint(), 3.0),
                        (theme.primary, 4.5),
                    ] {
                        let contrast = contrast(blend(color.into(), glass), glass);
                        let where_ = (scheme, light.name);
                        assert!(contrast >= least, "{where_:?} {color:?} {contrast}");
                    }
                }
                let accent = blend(theme.primary.into(), [0.; 3]);
                let on_accent = blend(theme.primary_foreground.into(), accent);
                let contrast = contrast(on_accent, accent);
                assert!(contrast >= 4.5, "{scheme:?} {} {contrast}", light.name);
            });
        }
    }

    fn everything() -> impl Iterator<Item = (Scheme, &'static Light)> {
        let lights = |scheme| Light::all().iter().map(move |light| (scheme, light));
        Scheme::REAL.into_iter().flat_map(lights)
    }

    /// The kit silently puts its own colour in place of a forgotten or a
    /// misspelt one.
    #[test]
    fn themes_forget_no_colour() {
        let colours = |scheme: Scheme| {
            let file: serde_json::Value = serde_json::from_str(scheme.file()).unwrap();
            let colours = file["themes"][0]["colors"].as_object().unwrap();
            for (name, colour) in colours {
                let code = colour.as_str().unwrap().strip_prefix('#').unwrap();
                assert!([6, 8].contains(&code.len()), "{scheme:?} {name}");
                assert!(u32::from_str_radix(code, 16).is_ok(), "{scheme:?} {name}");
            }
            colours.keys().cloned().collect::<BTreeSet<_>>()
        };
        for scheme in Scheme::REAL {
            assert_eq!(colours(scheme), colours(Scheme::Glow), "{scheme:?}");
        }
    }

    #[gpui_kit::test]
    fn accent_follows_both_the_theme_and_the_light(cx: &mut TestAppContext) {
        cx.update(init);
        cx.update(|cx| {
            let accent = |cx: &App| Theme::global(cx).primary;
            let (lake, dusk) = (&Light::all()[0], &Light::all()[1]);
            assert_eq!(accent(cx), lake.accent(Scheme::Glow));
            dusk.shine(cx);
            assert_eq!(accent(cx), dusk.accent(Scheme::Glow));
            wear(Scheme::Day, cx);
            assert_eq!(accent(cx), dusk.accent(Scheme::Day));
            assert_ne!(dusk.accent(Scheme::Day), dusk.accent(Scheme::Glow));
        });
    }

    #[gpui_kit::test]
    fn system_theme_follows_the_system(cx: &mut TestAppContext) {
        cx.update(init);
        cx.update(|cx| {
            system_is(WindowAppearance::Light, cx);
            assert_eq!(worn(cx), Scheme::Glow, "nobody has asked to follow it");
            wear(Scheme::System, cx);
            assert_eq!((chosen(cx), worn(cx)), (Scheme::System, Scheme::Day));
            assert!(!Theme::global(cx).is_dark());
            system_is(WindowAppearance::Dark, cx);
            assert_eq!((chosen(cx), worn(cx)), (Scheme::System, Scheme::Glow));
            assert!(Theme::global(cx).is_dark());
        });
    }

    #[test]
    fn theme_is_found_by_its_name() {
        for scheme in Scheme::REAL.into_iter().chain([Scheme::System]) {
            assert_eq!(Scheme::named(scheme.name()), Some(scheme));
        }
        assert_eq!(Scheme::named("solarized"), None);
    }
}
