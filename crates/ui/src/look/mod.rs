//! The look is called "Light": dark glass over a glow that every channel has
//! of its own. The reasons and the measures are in `docs/design`.

pub mod face;
mod icons;
mod light;

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeSet};
use gpui_kit::{App, Hsla, Rems, hsla, rems};

pub use icons::Icons;
pub use light::Light;

const THEME: &str = include_str!("../../assets/light.json");

/// Call it once, before the first window.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    gpui_kit::component::set_locale("ru");
    let theme = Rc::new(theme());
    Theme::update(cx, |current| current.apply_config(&theme));
    Light::home().shine(cx);
}

fn theme() -> ThemeConfig {
    let mut set: ThemeSet = serde_json::from_str(THEME).expect("the theme is checked by a test");
    set.themes.remove(0)
}

/// Colours that GPUI Kit has no place for.
pub trait Look {
    /// Dark glass that the text lies on.
    fn panel(&self) -> Hsla;
    /// For what matters least, like the time of a message.
    fn faint(&self) -> Hsla;
}

impl Look for Theme {
    fn panel(&self) -> Hsla {
        hsla(207. / 360., 0.33, 0.053, 0.6)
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
    use gpui_kit::{Rgba, TestAppContext};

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
    fn text_is_readable_on_every_light(cx: &mut TestAppContext) {
        cx.update(init);
        for light in Light::all() {
            let brightest = light.brightest();
            cx.update(|cx| {
                let theme = Theme::global(cx);
                let glass = blend(theme.panel().into(), brightest);
                for (color, least) in [
                    (theme.foreground, 7.0),
                    (theme.muted_foreground, 4.5),
                    (theme.faint(), 3.0),
                    (light.accent, 4.5),
                ] {
                    let text = blend(color.into(), glass);
                    let contrast = contrast(text, glass);
                    assert!(contrast >= least, "{} {color:?} {contrast}", light.name);
                }
                let accent = blend(light.accent.into(), [0.; 3]);
                let on_accent = blend(theme.primary_foreground.into(), accent);
                assert!(contrast(on_accent, accent) >= 4.5, "{}", light.name);
            });
        }
    }

    #[gpui_kit::test]
    fn light_changes_the_accent_of_all_controls(cx: &mut TestAppContext) {
        cx.update(init);
        for light in Light::all() {
            cx.update(|cx| {
                light.shine(cx);
                assert_eq!(Theme::global(cx).primary, light.accent);
            });
        }
    }
}
