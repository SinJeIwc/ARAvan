//! How well one colour is seen on another, counted the way WCAG does.

use gpui_kit::{Hsla, Rgba};

/// What it looks like when `top` lies over something solid.
pub fn over(top: Hsla, under: Hsla) -> Hsla {
    let (a, b) = (Rgba::from(top), Rgba::from(under));
    let mix = |a: f32, b: f32| a * top.a + b * (1. - top.a);
    Rgba {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: 1.,
    }
    .into()
}

/// From 0 for black to 1 for white.
pub fn brightness(colour: Hsla) -> f32 {
    let Rgba { r, g, b, .. } = colour.into();
    let [r, g, b] = [r, g, b].map(|part| match part <= 0.040_45 {
        true => part / 12.92,
        false => ((part + 0.055) / 1.055).powf(2.4),
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// From 1, when they are the same, to 21 for black and white. `colour` may let
/// `on` through.
pub fn contrast(colour: Hsla, on: Hsla) -> f32 {
    let (a, b) = (brightness(over(colour, on)), brightness(on));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The same colour, only lighter or darker if it cannot be told from `on`.
pub fn legible(colour: Hsla, on: Hsla, least: f32) -> Hsla {
    // Whichever of black and white is seen better.
    let step = if brightness(on) > 0.18 { -0.01 } else { 0.01 };
    let mut colour = colour;
    while contrast(colour, on) < least && (0. ..=1.).contains(&colour.l) {
        colour.l += step;
    }
    colour.l = colour.l.clamp(0., 1.);
    colour
}

#[cfg(test)]
mod tests {
    use gpui_kit::{black, rgb, white};

    use super::*;

    #[test]
    fn contrast_is_counted_as_everywhere() {
        assert!((contrast(white(), black()) - 21.).abs() < 0.01);
        assert!((contrast(rgb(0x767676).into(), white()) - 4.54).abs() < 0.01);
        assert!((contrast(white().opacity(0.), black()) - 1.).abs() < 0.01);
    }

    #[test]
    fn legible_keeps_what_is_seen_already() {
        let amber = Hsla::from(rgb(0xffb765));
        assert_eq!(legible(amber, black(), 4.5), amber);
        let on_white = legible(amber, white(), 4.5);
        assert!(contrast(on_white, white()) >= 4.5);
        assert_eq!((on_white.h, on_white.s), (amber.h, amber.s));
        // Nothing can be seen that well, but it has to end.
        legible(rgb(0x808080).into(), rgb(0x808080).into(), 21.);
    }
}
