//! Glow behind the window: a landscape that has been blurred beforehand and is
//! only 64 by 40 dots, so it costs nothing to draw. Themes repaint it.

use std::sync::{Arc, LazyLock};

use aravan_protocol::ChannelId;
use gpui_kit::component::Theme;
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Hsla, Img, ObjectFit, RenderImage, Rgba, div, hsla, img, relative, rgb};
use image::RgbaImage;

use super::face::{drawn_by_us, shown};
use super::{Scheme, scheme, worn};

pub struct Light {
    pub name: &'static str,
    /// Buttons, unread counts and whatever else should stand out: on dark glass
    /// and on light one.
    accents: [Hsla; 2],
    glow: Picture,
    day: Picture,
    hearth: Picture,
}

struct Picture {
    image: Arc<RenderImage>,
    #[cfg(test)]
    extremes: [[f32; 3]; 2],
}

static ALL: LazyLock<[Light; 6]> = LazyLock::new(|| {
    macro_rules! light {
        ($name:literal, $dark:literal, $day:literal) => {{
            let drawn = drawn_by_us(include_bytes!(concat!(
                "../../assets/light/",
                $name,
                ".png"
            )));
            Light {
                name: $name,
                accents: [rgb($dark).into(), rgb($day).into()],
                day: repainted(&drawn, daylight),
                hearth: repainted(&drawn, embers),
                glow: Picture::of(drawn),
            }
        }};
    }
    [
        light!("lake", 0x9fe3c4, 0x0b6b4f),
        light!("dusk", 0xffc58a, 0x8f4708),
        light!("north", 0xb9b4ff, 0x4c41c4),
        light!("rose", 0xffb1c4, 0xa82350),
        light!("meadow", 0xe3e58c, 0x565b00),
        light!("sea", 0x9fd4ff, 0x0a5896),
    ]
});

impl Light {
    /// All friends see a channel in the same light.
    pub fn of(channel: &ChannelId) -> &'static Light {
        let first = usize::from(channel.0.0[0]);
        &ALL[first % ALL.len()]
    }

    /// For the screens outside of any channel.
    pub fn home() -> &'static Light {
        &ALL[0]
    }

    pub fn all() -> &'static [Light] {
        &*ALL
    }

    pub fn accent(&self, scheme: Scheme) -> Hsla {
        let [dark, day] = self.accents;
        match scheme {
            Scheme::Day => day,
            _ => dark,
        }
    }

    /// Tints the controls of all windows.
    pub fn shine(&'static self, cx: &mut App) {
        scheme::light_is(self, cx);
        let accent = self.accent(worn(cx));
        Theme::update(cx, |theme| {
            theme.primary = accent;
            theme.primary_hover = accent.opacity(0.88);
            theme.primary_active = accent.opacity(0.76);
            theme.button_primary = accent;
            theme.button_primary_hover = accent.opacity(0.88);
            theme.button_primary_active = accent.opacity(0.76);
            theme.ring = accent.opacity(0.6);
            theme.caret = accent;
            theme.link = accent;
            theme.link_hover = accent;
            theme.link_active = accent;
            theme.selection = accent.opacity(0.3);
        });
    }

    fn picture(&self, scheme: Scheme) -> Option<&Picture> {
        match scheme {
            Scheme::System | Scheme::Glow => Some(&self.glow),
            Scheme::Day => Some(&self.day),
            Scheme::Hearth => Some(&self.hearth),
            Scheme::Midnight => None,
        }
    }

    /// The glow as it is, with soft edges. Not every theme has one.
    pub(super) fn picture_of(&self, scheme: Scheme) -> Option<Img> {
        let image = self.picture(scheme)?.image.clone();
        let picture = img(image).absolute().inset_0().size_full();
        Some(picture.object_fit(ObjectFit::Fill))
    }

    /// The glow over the whole of its parent.
    pub fn glow(&self, scheme: Scheme) -> Div {
        // The picture is tiny, and when it is stretched, the outer half of its
        // outer dots fades into nothing. That part stays outside.
        let bigger = div()
            .absolute()
            .left(relative(-0.01))
            .right(relative(-0.01))
            .top(relative(-0.02))
            .bottom(relative(-0.02))
            .children(self.picture_of(scheme));
        div().absolute().inset_0().overflow_hidden().child(bigger)
    }

    /// The darkest and the brightest dot, if there is any glow at all.
    #[cfg(test)]
    pub fn extremes(&self, scheme: Scheme) -> Option<[[f32; 3]; 2]> {
        Some(self.picture(scheme)?.extremes)
    }
}

impl Picture {
    fn of(drawn: RgbaImage) -> Picture {
        Picture {
            #[cfg(test)]
            extremes: extremes(&drawn),
            image: shown(drawn),
        }
    }
}

#[cfg(test)]
fn extremes(drawn: &RgbaImage) -> [[f32; 3]; 2] {
    let brightness = |dot: &&image::Rgba<u8>| {
        let [r, g, b, _] = dot.0.map(u32::from);
        r * 21 + g * 72 + b * 7
    };
    let color = |dot: &image::Rgba<u8>| [dot[0], dot[1], dot[2]].map(|c| f32::from(c) / 255.);
    let darkest = drawn.pixels().min_by_key(brightness).unwrap();
    let brightest = drawn.pixels().max_by_key(brightness).unwrap();
    [color(darkest), color(brightest)]
}

fn repainted(drawn: &RgbaImage, paint: fn(Hsla) -> Hsla) -> Picture {
    let mut picture = drawn.clone();
    for dot in picture.pixels_mut() {
        let [r, g, b, a] = dot.0.map(|c| f32::from(c) / 255.);
        let color = Rgba::from(paint(Rgba { r, g, b, a }.into()));
        // The colour is between 0 and 1, so this never loses anything.
        dot.0 = [color.r, color.g, color.b, 1.].map(|c| (c * 255.).round() as u8);
    }
    Picture::of(picture)
}

/// The night landscapes are dark almost everywhere, so what counts as bright in
/// them is far from white.
fn height(color: Hsla) -> f32 {
    (color.l * 1.7).min(1.)
}

/// The same place at noon.
fn daylight(color: Hsla) -> Hsla {
    let saturation = color.s.clamp(0.35, 0.7);
    hsla(color.h, saturation, 0.76 + 0.2 * height(color), 1.)
}

/// The same place by the fire: the brighter, the closer to the flame. A little
/// of the old colour stays, so that channels still differ.
fn embers(color: Hsla) -> Hsla {
    let height = height(color);
    let fire: Rgba = hsla(
        (8. + 24. * height) / 360.,
        0.6 + 0.2 * height,
        0.04 + 0.5 * height,
        1.,
    )
    .into();
    let old = Rgba::from(color);
    let mix = |fire: f32, old: f32| fire * 0.85 + old * 0.15;
    Rgba {
        r: mix(fire.r, old.r),
        g: mix(fire.g, old.g),
        b: mix(fire.b, old.b),
        a: 1.,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use aravan_protocol::EventId;

    use super::*;

    #[test]
    fn everyone_sees_the_same_light() {
        let light = |first| {
            let mut id = [9; 32];
            id[0] = first;
            Light::of(&ChannelId(EventId(id))).name
        };
        assert_eq!([0, 1, 6, 255].map(light), ["lake", "dusk", "lake", "rose"]);
    }
}
