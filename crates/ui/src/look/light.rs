//! Glow behind the window: a landscape that has been blurred beforehand and is
//! only 64 by 40 dots, so it costs nothing to draw.

use std::sync::{Arc, LazyLock};

use aravan_protocol::ChannelId;
use gpui_kit::component::Theme;
use gpui_kit::{
    App, Div, Hsla, ObjectFit, ParentElement, RenderImage, Styled, StyledImage, div, img, relative,
    rgb,
};

pub struct Light {
    pub name: &'static str,
    /// Buttons, unread counts and whatever else should stand out.
    pub accent: Hsla,
    picture: Arc<RenderImage>,
}

static ALL: LazyLock<[Light; 6]> = LazyLock::new(|| {
    macro_rules! light {
        ($name:literal, $accent:literal) => {
            Light {
                name: $name,
                accent: rgb($accent).into(),
                picture: super::face::built_in(include_bytes!(concat!(
                    "../../assets/light/",
                    $name,
                    ".png"
                ))),
            }
        };
    }
    [
        light!("lake", 0x9fe3c4),
        light!("dusk", 0xffc58a),
        light!("north", 0xb9b4ff),
        light!("rose", 0xffb1c4),
        light!("meadow", 0xe3e58c),
        light!("sea", 0x9fd4ff),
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

    /// Tints the controls of all windows.
    pub fn shine(&self, cx: &mut App) {
        let accent = self.accent;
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

    /// The glow over the whole of its parent.
    pub fn glow(&self) -> Div {
        let picture = img(self.picture.clone())
            .size_full()
            .object_fit(ObjectFit::Fill);
        // The picture is tiny, and when it is stretched, the outer half of its
        // outer dots fades into nothing. That part stays outside.
        let bigger = div()
            .absolute()
            .left(relative(-0.01))
            .right(relative(-0.01))
            .top(relative(-0.02))
            .bottom(relative(-0.02))
            .child(picture);
        div().absolute().inset_0().overflow_hidden().child(bigger)
    }

    #[cfg(test)]
    pub fn brightest(&self) -> [f32; 3] {
        let (dots, _) = self.picture.as_bytes(0).unwrap().as_chunks::<4>();
        let brightest = dots.iter().max_by_key(|dot| {
            u32::from(dot[2]) * 21 + u32::from(dot[1]) * 72 + u32::from(dot[0]) * 7
        });
        let dot = brightest.unwrap();
        [dot[2], dot[1], dot[0]].map(|c| f32::from(c) / 255.)
    }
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
