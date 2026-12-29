//! What the window wears: colours that come from the landscape behind it and
//! from the taste of the person. The reasons are in `docs/design`.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{ReduceMotionPreference, set_reduce_motion_preference};
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Theme, ThemeConfig};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, Global, Hsla, Rgba, WindowAppearance, black, px, rgb, transparent_black, white,
};
use serde_json::json;

use super::contrast::{brightness, contrast, legible, over};
use super::{Sheet, Taste, gives_way, taste};
use crate::motion::Motion;
use crate::scene::{Backdrop, Hour, Picture, Place, Scene};

/// How well everything must be read, the way WCAG counts it.
const TEXT: f32 = 7.;
const MUTED: f32 = 4.5;
const FAINT: f32 = 3.;

/// The veil never lets anything brighter than this through under words.
const UNDER: Hsla = Hsla {
    h: 0.,
    s: 0.,
    l: 0.35,
    a: 1.,
};

/// The colours of what lies right on the landscape and not on the sheet.
#[derive(Clone, Copy, PartialEq)]
pub struct Air {
    pub text: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub hover: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    /// What is off or is about to end.
    pub danger: Hsla,
    pub on_danger: Hsla,
}

/// Lies under the open channel. The landscape is as bright there as white words
/// allow, so the mark can only be darker, and its light edge is seen at night.
pub fn mark() -> Hsla {
    black().opacity(0.28)
}

/// Between the window and a picture that lies over all of it. White words are
/// read on it whatever is behind.
pub fn curtain() -> Hsla {
    black().opacity(0.95)
}

/// Under white words that lie on somebody's picture.
pub fn plate() -> Hsla {
    black().opacity(0.78)
}

/// The frame of a photo that has been printed. It is white under any light.
pub fn paper() -> Hsla {
    white().opacity(0.97)
}

/// Around a film that takes the whole monitor.
pub fn darkness() -> Hsla {
    black()
}

impl Air {
    pub fn button(&self, cx: &App) -> ButtonCustomVariant {
        ButtonCustomVariant::new(cx)
            .foreground(self.muted)
            .hover_foreground(self.text)
            .hover(self.hover)
            .active(self.hover)
    }

    fn new(accent: Hsla) -> Air {
        let (accent, on_accent) = with_words(legible(accent, UNDER, FAINT));
        let danger = legible(rgb(0xe5432f).into(), UNDER, FAINT);
        let (danger, on_danger) = with_words(danger);
        Air {
            text: white(),
            muted: white().opacity(0.84),
            faint: white().opacity(0.7),
            hover: white().opacity(0.18),
            accent,
            on_accent,
            danger,
            on_danger,
        }
    }
}

/// A button that is seen on anything, because nothing shines through it.
pub fn solid(id: impl Into<ElementId>, (back, ink): (Hsla, Hsla), cx: &App) -> Button {
    let paint = ButtonCustomVariant::new(cx)
        .color(back)
        .foreground(ink)
        .hover_foreground(ink)
        .hover(back.opacity(back.a * 0.88))
        .active(back.opacity(back.a * 0.76));
    Button::new(id)
        .active(gives_way)
        .custom(paint)
        .bg(back)
        .rounded(cx.theme().radius + px(2.))
}

struct Wardrobe {
    outside: (Place, Hour),
    /// Of one's own. It may be there and not be worn.
    picture: Option<Arc<Picture>>,
    system: WindowAppearance,
    air: Air,
    mine: Hsla,
    called: Hsla,
    lit: Hsla,
    hardest: Hsla,
    still: bool,
}

impl Global for Wardrobe {}

pub(super) fn init(cx: &mut App) {
    cx.set_global(Wardrobe {
        outside: (Place::Dunes, Hour::Evening),
        picture: None,
        system: cx.window_appearance(),
        air: Air::new(white()),
        mine: transparent_black(),
        called: transparent_black(),
        lit: transparent_black(),
        hardest: black(),
        still: false,
    });
    dress(cx);
}

/// What can be seen from the window.
pub fn overlook(place: Place, hour: Hour, cx: &mut App) {
    if cx.global::<Wardrobe>().outside != (place, hour) {
        cx.global_mut::<Wardrobe>().outside = (place, hour);
        dress(cx);
    }
}

pub fn outside(cx: &App) -> (Place, Hour) {
    cx.global::<Wardrobe>().outside
}

/// Gives the person's own picture to the window, or takes it away. Returns the
/// one that was there.
pub fn hang(picture: Option<Arc<Picture>>, cx: &mut App) -> Option<Arc<Picture>> {
    let old = std::mem::replace(&mut cx.global_mut::<Wardrobe>().picture, picture);
    dress(cx);
    old
}

pub fn picture(cx: &App) -> Option<Arc<Picture>> {
    cx.global::<Wardrobe>().picture.clone()
}

/// The picture, if it is what the person wants to see now.
pub fn worn_picture(cx: &App) -> Option<Arc<Picture>> {
    picture(cx).filter(|_| taste(cx).picture)
}

fn with_backdrop<R>(cx: &App, act: impl FnOnce(&dyn Backdrop) -> R) -> R {
    match worn_picture(cx) {
        Some(picture) => act(&picture.whole()),
        None => {
            let (place, hour) = outside(cx);
            act(&Scene::new(place, hour))
        }
    }
}

/// What a main colour looks like, and `None` is the one of the sky.
pub fn painted(accent: Option<u32>, cx: &App) -> Hsla {
    let own = accent.map(|accent| rgb(accent).into());
    let light = usize::from(is_light(cx));
    own.unwrap_or_else(|| with_backdrop(cx, |backdrop| backdrop.accents()[light]))
}

/// The person has switched the whole computer to light or to dark.
pub fn system_is(appearance: WindowAppearance, cx: &mut App) {
    let before = is_light(cx);
    cx.global_mut::<Wardrobe>().system = appearance;
    if is_light(cx) != before {
        dress(cx);
    }
}

pub fn air(cx: &App) -> Air {
    cx.global::<Wardrobe>().air
}

/// What the person's own messages lie on when they are in bubbles.
pub fn mine(cx: &App) -> Hsla {
    cx.global::<Wardrobe>().mine
}

/// Behind a message that calls the person.
pub fn called(cx: &App) -> Hsla {
    cx.global::<Wardrobe>().called
}

/// Behind the message that the person was looking for.
pub fn lit(cx: &App) -> Hsla {
    cx.global::<Wardrobe>().lit
}

/// What coloured words may lie on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ground {
    /// The sheet with the messages, whatever lights it up.
    Sheet,
    /// Right on the landscape.
    Air,
}

/// Any colour at all, made lighter or darker until words in it can be read.
pub fn written(colour: Hsla, on: Ground, cx: &App) -> Hsla {
    let hardest = match on {
        Ground::Sheet => cx.global::<Wardrobe>().hardest,
        Ground::Air => UNDER,
    };
    // Pure colours are hard on the eyes when they lie on something dark.
    let colour = match brightness(hardest) > 0.18 {
        true => colour,
        false => over(white().opacity(0.12), colour),
    };
    legible(colour, hardest, MUTED + MARGIN)
}

/// What a small label of this colour lies on, and the ink on it. The sheet
/// shines through a little. On the landscape there may be anything behind, so
/// nothing does.
pub fn label(colour: Hsla, on: Ground, cx: &App) -> (Hsla, Hsla) {
    match on {
        Ground::Sheet => {
            let paper = colour.opacity(0.24);
            let under = over(paper, cx.global::<Wardrobe>().hardest);
            (paper, legible(colour, under, MUTED + MARGIN))
        }
        Ground::Air => with_words(colour),
    }
}

/// The wall and the floor of a tile in a voice room, made of the colour that is
/// the person's own. White words are read on both.
pub fn tile(own: Hsla) -> (Hsla, Hsla) {
    let calm = Hsla {
        s: own.s * 0.72,
        ..own
    };
    // The floor of a black one would not be seen.
    let wall = legible(legible(calm, black(), FAINT), white(), MUTED + MARGIN);
    let floor = Hsla {
        h: (wall.h + 0.95).fract(),
        l: wall.l * 0.6,
        ..wall
    };
    (wall, floor)
}

/// What a window in some other taste would be made of.
pub struct Swatch {
    pub paper: Hsla,
    pub ink: Hsla,
    pub accent: Hsla,
}

pub fn swatch(taste: &Taste, behind: &dyn Backdrop, cx: &App) -> Swatch {
    let light = is_light_in(taste, cx);
    let own = taste.accent.map(|accent| rgb(accent).into());
    let accent = own.unwrap_or_else(|| behind.accents()[usize::from(light)]);
    let cloth = Cloth::new(light, f32::from(taste.glass) / 100., accent, behind);
    Swatch {
        paper: cloth.paper.opacity(cloth.dense),
        ink: cloth.ink,
        accent: cloth.accent,
    }
}

fn is_light(cx: &App) -> bool {
    is_light_in(taste(cx), cx)
}

fn is_light_in(taste: &Taste, cx: &App) -> bool {
    use WindowAppearance::{Light, VibrantLight};
    match taste.sheet {
        Sheet::Dark => false,
        Sheet::Light => true,
        Sheet::System => matches!(cx.global::<Wardrobe>().system, Light | VibrantLight),
    }
}

/// Changes the clothes of all windows.
pub(super) fn dress(cx: &mut App) {
    let clothes = with_backdrop(cx, |behind| sewn(taste(cx), is_light(cx), behind));
    let wardrobe = cx.global_mut::<Wardrobe>();
    (wardrobe.air, wardrobe.mine) = (clothes.air, clothes.mine);
    wardrobe.called = clothes.called;
    wardrobe.lit = clothes.lit;
    wardrobe.hardest = clothes.hardest;
    let still = taste(cx).motion == Motion::Still;
    let before = std::mem::replace(&mut cx.global_mut::<Wardrobe>().still, still);
    if before != still {
        ask_the_kit_to_stand(still, cx);
    }
    Theme::update(cx, |theme| theme.apply_config(&clothes.theme));
}

/// Its menus and dialogs move on their own.
fn ask_the_kit_to_stand(still: bool, cx: &mut App) {
    let ask = match still {
        true => ReduceMotionPreference::Reduce,
        false => ReduceMotionPreference::System,
    };
    // Where the system says nothing, the last answer would stay for good.
    cx.set_reduce_motion(still);
    set_reduce_motion_preference(ask, cx);
}

struct Clothes {
    theme: Rc<ThemeConfig>,
    air: Air,
    mine: Hsla,
    called: Hsla,
    lit: Hsla,
    /// Of all that words may lie on, what coloured ones are read worst on.
    hardest: Hsla,
}

fn sewn(taste: &Taste, light: bool, backdrop: &dyn Backdrop) -> Clothes {
    let own = taste.accent.map(|accent| Hsla::from(rgb(accent)));
    let [on_dark, on_light] = backdrop.accents().map(|accent| own.unwrap_or(accent));
    let accent = if light { on_light } else { on_dark };
    let cloth = Cloth::new(light, f32::from(taste.glass) / 100., accent, backdrop);
    let radius = usize::from(taste.radius);
    let theme = json!({
        "name": "ARAvan",
        "mode": if light { "light" } else { "dark" },
        "font.size": f32::from(taste.text),
        "radius": radius,
        "radius.lg": radius + 6,
        "shadow": false,
        "colors": colours(&cloth).into_iter().collect::<serde_json::Map<_, _>>(),
    });
    // Friends' bubbles lie on them.
    let [called, lit] = [0.09, 0.2].map(|most| cloth.tint(most, &[cloth.ink.opacity(BUBBLE)]));
    let calls = over(called, cloth.worst);
    let papers = [calls, over(lit, cloth.worst), over(lit, calls)];
    // In the panels nothing shines through, and that may be worse.
    let card = over(cloth.ink.opacity(BUBBLE), cloth.paper);
    let papers = papers.into_iter();
    let papers = papers.chain([cloth.bubble(), cloth.raised(), card]);
    let dark = |a: &Hsla, b: &Hsla| brightness(*a).total_cmp(&brightness(*b));
    let hardest = match light {
        true => papers.min_by(dark),
        false => papers.max_by(dark),
    };
    Clothes {
        theme: Rc::new(serde_json::from_value(theme).expect("checked by a test")),
        air: Air::new(on_dark),
        mine: cloth.tint(0.26, &[]),
        called,
        lit,
        hardest: hardest.unwrap_or(cloth.worst),
    }
}

/// The few colours that all the others are made of.
struct Cloth {
    light: bool,
    paper: Hsla,
    /// How much of the landscape the paper hides.
    dense: f32,
    /// The sheet where it is read worst.
    worst: Hsla,
    ink: Hsla,
    accent: Hsla,
    on_accent: Hsla,
}

impl Cloth {
    fn new(light: bool, glass: f32, accent: Hsla, backdrop: &dyn Backdrop) -> Cloth {
        let [on_dark, on_light] = backdrop.tints();
        // A little of what is outside, so that the sheet belongs there.
        let (paper, ink) = match light {
            true => (
                over(on_light.opacity(0.1), rgb(0xfbf8f3).into()),
                rgb(0x1d1a22),
            ),
            false => (
                over(on_dark.opacity(0.06), rgb(0x15101f).into()),
                rgb(0xf7f3ee),
            ),
        };
        let mut cloth = Cloth {
            light,
            paper,
            dense: glass,
            worst: paper,
            ink: ink.into(),
            accent,
            on_accent: white(),
        };
        // Text is read worst where the landscape is least like the paper.
        let dark = |a: &Hsla, b: &Hsla| brightness(*a).total_cmp(&brightness(*b));
        let behind = match light {
            true => backdrop.colours().into_iter().min_by(dark),
            false => backdrop.colours().into_iter().max_by(dark),
        };
        let behind = behind.unwrap_or(paper);
        cloth.worst = cloth.on(behind);
        while !cloth.is_read_on(cloth.bubble()) && cloth.dense < 1. {
            cloth.dense = (cloth.dense + 0.01).min(1.);
            cloth.worst = cloth.on(behind);
        }
        // Menus are a little lighter than the sheet.
        let accent = legible(accent, cloth.bubble(), MUTED + MARGIN);
        let accent = legible(accent, cloth.raised(), MUTED + MARGIN);
        (cloth.accent, cloth.on_accent) = with_words(accent);
        cloth
    }

    /// The paper with that behind it.
    fn on(&self, behind: Hsla) -> Hsla {
        over(self.paper.opacity(self.dense), behind)
    }

    /// Under what friends have said. It is a little nearer to the ink than the
    /// sheet, so whatever is read here is read there too.
    fn bubble(&self) -> Hsla {
        over(self.ink.opacity(BUBBLE), self.worst)
    }

    fn is_read_on(&self, paper: Hsla) -> bool {
        let inks = [(1., TEXT), (self.muted(), MUTED), (self.faint(), FAINT)];
        inks.into_iter()
            .all(|(opacity, least)| contrast(self.ink.opacity(opacity), paper) >= least + MARGIN)
    }

    fn raised(&self) -> Hsla {
        match self.light {
            true => over(white().opacity(0.6), self.paper),
            false => over(self.ink.opacity(0.05), self.paper),
        }
    }

    fn muted(&self) -> f32 {
        if self.light { 0.74 } else { 0.68 }
    }

    fn faint(&self) -> f32 {
        faint(!self.light)
    }

    /// The accent, as dense as this or less, so that everything can be read on
    /// it and on what may lie on it.
    fn tint(&self, most: f32, on_it: &[Hsla]) -> Hsla {
        let mut tint = self.accent.opacity(most);
        let is_read = |tint| {
            let paper = over(tint, self.worst);
            let papers = on_it.iter().map(|other| over(*other, paper));
            papers.chain([paper]).all(|paper| {
                self.is_read_on(paper) && contrast(self.accent, paper) >= MUTED + MARGIN
            })
        };
        while !is_read(tint) && tint.a > 0. {
            tint.a = (tint.a - 0.01).max(0.);
        }
        tint
    }

    /// What tells about trouble, and the words to write on it.
    fn danger(&self) -> (Hsla, Hsla) {
        let red = rgb(if self.light { 0xc4351f } else { 0xe5432f });
        let mut red = legible(red.into(), self.worst, MUTED + MARGIN);
        // The kit writes with it on a paler red.
        let button = |red: Hsla| over(red.opacity(0.2), self.raised());
        while contrast(red, button(red)) < MUTED + MARGIN && (0.01..0.99).contains(&red.l) {
            red = legible(red, button(red), MUTED + MARGIN);
        }
        with_words(red)
    }
}

/// Colours in a file are rounded.
const MARGIN: f32 = 0.05;

/// How much ink there is in what friends' messages lie on.
const BUBBLE: f32 = 0.07;

/// How dense the ink is for what matters least.
pub(super) fn faint(dark: bool) -> f32 {
    if dark { 0.5 } else { 0.62 }
}

/// This colour, and the one to write on it.
pub fn with_words(colour: Hsla) -> (Hsla, Hsla) {
    // White is read well on anything darker than that, and what is lighter can
    // only become lighter still.
    let words = match brightness(colour) > 0.18 {
        true => rgb(0x1d1220).into(),
        false => white(),
    };
    (legible(colour, words, MUTED + MARGIN), words)
}

fn colours(cloth: &Cloth) -> Vec<(String, serde_json::Value)> {
    let Cloth {
        light,
        paper,
        ink,
        accent,
        on_accent,
        ..
    } = *cloth;
    let pen = |opacity| ink.opacity(opacity);
    // These also lie on the landscape, under the buttons of the window.
    let solid = |opacity| match light {
        true => over(pen(opacity), paper),
        false => pen(opacity),
    };
    let (danger, on_danger) = cloth.danger();
    let nothing = transparent_black();
    let colours = [
        ("background", paper),
        ("sidebar.background", paper.opacity(cloth.dense)),
        ("foreground", ink),
        ("muted.background", pen(BUBBLE)),
        ("muted.foreground", pen(cloth.muted())),
        ("border", pen(0.12)),
        ("input.border", pen(0.14)),
        ("window.border", pen(0.12)),
        ("accent.background", pen(0.1)),
        ("accent.foreground", ink),
        ("secondary.background", pen(0.08)),
        ("secondary.hover.background", solid(0.13)),
        ("secondary.active.background", solid(0.18)),
        ("secondary.foreground", ink),
        ("primary.background", accent),
        ("primary.hover.background", accent.opacity(0.88)),
        ("primary.active.background", accent.opacity(0.76)),
        ("primary.foreground", on_accent),
        ("button.primary.background", accent),
        ("button.primary.hover.background", accent.opacity(0.88)),
        ("button.primary.active.background", accent.opacity(0.76)),
        ("button.primary.foreground", on_accent),
        ("ring", accent.opacity(0.6)),
        ("caret", accent),
        ("link", accent),
        ("link.hover", accent),
        ("link.active", accent),
        ("selection.background", accent.opacity(0.3)),
        ("popover.background", cloth.raised()),
        ("popover.foreground", ink),
        ("danger.background", danger),
        ("danger.hover.background", danger.opacity(0.88)),
        ("danger.active.background", danger.opacity(0.76)),
        ("danger.foreground", on_danger),
        ("title_bar.background", nothing),
        ("title_bar.border", nothing),
        ("scrollbar.background", nothing),
        ("scrollbar.thumb.background", pen(0.2)),
        ("scrollbar.thumb.hover.background", pen(0.32)),
        ("overlay", black().opacity(if light { 0.35 } else { 0.6 })),
        ("skeleton.background", pen(0.08)),
    ];
    let colours = colours.into_iter();
    colours
        .map(|(name, colour)| (name.into(), hex(colour).into()))
        .collect()
}

fn hex(colour: Hsla) -> String {
    let Rgba { r, g, b, a } = colour.into();
    let [r, g, b, a] = [r, g, b, a].map(|part| (part * 255.).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::Theme;
    use gpui_kit::{Hsla, TestAppContext, WindowAppearance, black, px, rgb, white};

    use super::super::{Look as _, Sheet, Talk, Taste, change, contrast::contrast, contrast::over};
    use super::*;
    use crate::scene::{Hour, Place, Scene};

    /// What is written on it, how it is called and how well it must be read.
    fn is_read(cx: &gpui_kit::App, on: Hsla, whose: &str) {
        let theme = Theme::global(cx);
        for (what, colour, least) in [
            ("text", theme.foreground, 7.0),
            ("muted", theme.muted_foreground, 4.5),
            ("faint", theme.faint(), 3.0),
            ("primary", theme.primary, 4.5),
        ] {
            let contrast = contrast(colour, on);
            assert!(contrast >= least, "{whose}: {what} {contrast}");
        }
    }

    fn check(cx: &gpui_kit::App, whose: &str) {
        let theme = Theme::global(cx);
        let sheets = with_backdrop(cx, |backdrop| backdrop.colours()).into_iter();
        for sheet in sheets.map(|behind| over(theme.panel(), behind)) {
            is_read(cx, sheet, whose);
            is_read(cx, over(theme.muted, sheet), &format!("{whose}, bubble"));
            is_read(cx, over(mine(cx), sheet), &format!("{whose}, own bubble"));
            for (light, what) in [(called(cx), "to me"), (lit(cx), "lit")] {
                let paper = over(light, sheet);
                is_read(cx, paper, &format!("{whose}, {what}"));
                let bubble = over(theme.muted, paper);
                is_read(cx, bubble, &format!("{whose}, bubble {what}"));
            }
            let trouble = contrast(theme.danger, sheet);
            assert!(trouble >= 4.5, "{whose}: trouble {trouble}");
            let ours = over(theme.primary.opacity(0.22), sheet);
            let words = contrast(theme.foreground, ours);
            assert!(words >= 4.5, "{whose}: our reaction {words}");
            // The card of a file, with a sign that it is dangerous.
            for card in [theme.muted, mine(cx)].map(|card| over(card, sheet)) {
                let sign = contrast(theme.danger, card);
                assert!(sign >= 3., "{whose}: sign {sign}");
                let button = over(theme.secondary, card);
                let words = contrast(theme.secondary_foreground, button);
                assert!(words >= 4.5, "{whose}: button {words}");
            }
        }
        is_read(cx, theme.popover, whose);
        // What has been found, with the words marked.
        for paper in [theme.background, over(theme.muted, theme.background)] {
            is_read(cx, paper, &format!("{whose}, found"));
            let mark = over(theme.primary.opacity(0.32), paper);
            let words = contrast(theme.foreground, mark);
            assert!(words >= 4.5, "{whose}: marked {words}");
        }
        // The kit writes on a button that deletes with its own colour.
        let button = over(theme.danger.opacity(0.2), theme.popover);
        let delete = contrast(theme.danger, button);
        assert!(delete >= 4.5, "{whose}: delete {delete}");
        let air = air(cx);
        for (accent, on_it) in [
            (theme.primary, theme.primary_foreground),
            (theme.button_primary, theme.button_primary_foreground),
            (theme.danger, theme.danger_foreground),
            (air.accent, air.on_accent),
            (air.danger, air.on_danger),
            (over(curtain(), white()), over(air.muted, black())),
        ] {
            let contrast = contrast(on_it, accent);
            assert!(contrast >= 4.5, "{whose}: on the accent {contrast}");
        }
        for solid in [theme.primary, theme.popover, theme.background, air.accent] {
            assert!(solid.a > 0.999, "{whose}");
        }
    }

    #[gpui_kit::test]
    fn text_is_readable_everywhere(cx: &mut TestAppContext) {
        cx.update(crate::look::init);
        for place in Place::ALL {
            for hour in Hour::ALL {
                for sheet in [Sheet::Dark, Sheet::Light] {
                    for glass in [70, 100] {
                        cx.update(|cx| {
                            overlook(place, hour, cx);
                            change(cx, |taste| (taste.sheet, taste.glass) = (sheet, glass));
                            check(cx, &format!("{place:?} {hour:?} {sheet:?} {glass}"));
                        });
                    }
                }
            }
        }
    }

    #[gpui_kit::test]
    fn any_picture_keeps_the_text_readable(cx: &mut TestAppContext) {
        cx.update(crate::look::init);
        cx.update(|cx| change(cx, |taste| taste.picture = true));
        for (name, picture) in crate::scene::worst_pictures() {
            cx.update(|cx| hang(Some(Arc::new(picture)), cx));
            for sheet in [Sheet::Dark, Sheet::Light] {
                for glass in [70, 100] {
                    cx.update(|cx| {
                        change(cx, |taste| (taste.sheet, taste.glass) = (sheet, glass));
                        check(cx, &format!("{name} {sheet:?} {glass}"));
                    });
                }
            }
        }
    }

    #[gpui_kit::test]
    fn any_accent_is_legible(cx: &mut TestAppContext) {
        cx.update(crate::look::init);
        for accent in [0x000000, 0xffffff, 0xffff00, 0x0000ff, 0x777777, 0xff0000] {
            for sheet in [Sheet::Dark, Sheet::Light] {
                for hour in Hour::ALL {
                    cx.update(|cx| {
                        overlook(Place::Sea, hour, cx);
                        change(cx, |taste| {
                            (taste.sheet, taste.accent) = (sheet, Some(accent));
                        });
                        check(cx, &format!("{accent:06x} {sheet:?} {hour:?}"));
                    });
                }
            }
        }
    }

    fn names_are_read(cx: &gpui_kit::App, whose: &str) {
        let theme = Theme::global(cx);
        let card = over(theme.muted, theme.background);
        let mut papers = vec![theme.popover, theme.background, card];
        for behind in with_backdrop(cx, |backdrop| backdrop.colours()) {
            let sheet = over(theme.panel(), behind);
            let calls = over(called(cx), sheet);
            papers.extend([sheet, calls, over(lit(cx), sheet), over(lit(cx), calls)]);
        }
        // Nothing on the landscape is brighter than this under words.
        let air = [0., 0.2, 0.35].map(|l| Hsla { l, ..black() });
        let paints = [
            0x000000, 0xffffff, 0xffff00, 0x0000ff, 0xff0000, 0x00ff00, 0xff00ff, 0x808080,
            0x15101f, 0xfbf8f3,
        ];
        for number in crate::look::signs::tones() {
            for (ground, papers) in [(Ground::Sheet, &papers[..]), (Ground::Air, &air)] {
                let colour = crate::look::signs::colour(number, ground, cx).unwrap();
                for paper in papers {
                    let read = contrast(colour, *paper);
                    assert!(read >= 4.5, "{whose}: icon {number} {ground:?} {read}");
                }
            }
            let (paint, ink) = with_words(crate::look::signs::tone(number).unwrap());
            assert!(contrast(ink, paint) >= 4.5, "{whose}: sign {number}");
            for (ground, papers) in [(Ground::Sheet, &papers[..]), (Ground::Air, &air)] {
                let tone = crate::look::signs::role_tone(number);
                let (paint, ink) = label(tone, ground, cx);
                for paper in papers {
                    let read = contrast(ink, over(paint, *paper));
                    assert!(read >= 4.5, "{whose}: role {number} {ground:?} {read}");
                }
            }
        }
        for (n, from) in paints.into_iter().enumerate() {
            for to in paints[n..].iter().copied() {
                let colours = [from, to].map(|colour| rgb(colour).into());
                for (ground, papers) in [(Ground::Sheet, &papers[..]), (Ground::Air, &air)] {
                    for colour in crate::guise::shades(colours, ground, cx) {
                        for paper in papers {
                            let read = contrast(colour, *paper);
                            assert!(
                                read >= 4.5,
                                "{whose}: {from:06x} {to:06x} {ground:?} {read}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// Friends choose the colours, so they may be black on black.
    #[gpui_kit::test]
    fn any_name_is_read_anywhere(cx: &mut TestAppContext) {
        cx.update(crate::look::init);
        for sheet in [Sheet::Dark, Sheet::Light] {
            for glass in [70, 100] {
                cx.update(|cx| {
                    change(cx, |taste| (taste.sheet, taste.glass) = (sheet, glass));
                });
                for (place, hour) in Place::ALL.into_iter().zip(Hour::ALL.into_iter().cycle()) {
                    cx.update(|cx| {
                        overlook(place, hour, cx);
                        names_are_read(cx, &format!("{place:?} {hour:?} {sheet:?} {glass}"));
                    });
                }
                for (name, picture) in crate::scene::worst_pictures() {
                    cx.update(|cx| {
                        change(cx, |taste| taste.picture = true);
                        hang(Some(Arc::new(picture)), cx);
                        names_are_read(cx, &format!("{name} {sheet:?} {glass}"));
                        change(cx, |taste| taste.picture = false);
                    });
                }
            }
        }
    }

    #[gpui_kit::test]
    fn window_wears_what_is_outside(cx: &mut TestAppContext) {
        cx.update(crate::look::init);
        cx.update(|cx| {
            let look = |cx: &gpui_kit::App| {
                let theme = Theme::global(cx);
                (theme.background, theme.primary)
            };
            overlook(Place::Dunes, Hour::Evening, cx);
            let evening = look(cx);
            overlook(Place::Dunes, Hour::Night, cx);
            assert_ne!(look(cx).1, evening.1, "the accent is from the sky");
            overlook(Place::Forest, Hour::Evening, cx);
            assert_ne!(look(cx).0, evening.0, "the sheet is a little of the ground");
            change(cx, |taste| taste.accent = Some(0x50e0a0));
            assert_eq!(look(cx).1, Hsla::from(rgb(0x50e0a0)));
        });
    }

    #[gpui_kit::test]
    fn sizes_are_as_chosen(cx: &mut TestAppContext) {
        cx.update(crate::look::init);
        cx.update(|cx| {
            change(cx, |taste| {
                *taste = Taste {
                    radius: 4,
                    text: 18,
                    talk: Talk::Dense,
                    ..Taste::default()
                };
            });
            let theme = Theme::global(cx);
            assert_eq!((theme.radius, theme.radius_lg), (px(4.), px(10.)));
            assert_eq!(theme.font_size, px(18.));
        });
    }

    #[gpui_kit::test]
    fn system_sheet_follows_the_system(cx: &mut TestAppContext) {
        cx.update(crate::look::init);
        cx.update(|cx| {
            let is_dark = |cx: &gpui_kit::App| Theme::global(cx).is_dark();
            system_is(WindowAppearance::Light, cx);
            assert!(is_dark(cx), "nobody has asked to follow it");
            change(cx, |taste| taste.sheet = Sheet::System);
            assert!(!is_dark(cx));
            system_is(WindowAppearance::Dark, cx);
            assert!(is_dark(cx));
            change(cx, |taste| taste.sheet = Sheet::Light);
            assert!(!is_dark(cx));
        });
    }

    #[test]
    fn names_are_read_on_the_tiles() {
        let given = (0..8).map(|n| crate::scene::rug(aravan_protocol::UserId([n; 32])));
        let chosen = [0x000000, 0xffffff, 0xffff00, 0x0000ff, 0x808080, 0x100000];
        let chosen = chosen.map(|colour| Hsla::from(rgb(colour)));
        for (n, own) in given.chain(chosen).enumerate() {
            let (wall, floor) = tile(own);
            for colour in [wall, floor] {
                assert!(contrast(white(), colour) >= 4.5, "{n} {colour:?}");
            }
            assert!(contrast(wall, floor) > 1.3, "{n}: the floor is seen");
        }
    }

    /// The kit silently puts its own colour in place of a misspelt one.
    #[test]
    fn colours_have_the_names_the_kit_knows() {
        let scene = Scene::new(Place::Dunes, Hour::Evening);
        let clothes = sewn(&Taste::default(), false, &scene);
        let known = serde_json::to_value(clothes.theme.as_ref()).unwrap();
        for (name, colour) in colours(&Cloth::new(false, 1., scene.accents()[0], &scene)) {
            assert_eq!(known["colors"][&name], colour, "{name}");
        }
        assert_eq!(hex(white()), "#ffffffff");
        assert_eq!(hex(black().opacity(0.)), "#00000000");
    }
}
