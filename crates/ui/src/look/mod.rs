//! How the window looks: one sheet over a living landscape, in colours that
//! come from it. The reasons and the measures are in `docs/design`.

pub(crate) mod contrast;
mod dress;
pub mod face;
mod icons;
mod sets;
pub(crate) mod signs;
mod taste;

use gpui_kit::component::input::Search;
use gpui_kit::component::{ActiveTheme as _, Theme};
use gpui_kit::{
    App, BoxShadow, Hsla, KeyBinding, Rems, StyleRefinement, Styled as _, black, point, px, rems,
};

pub use dress::{
    Air, Ground, Swatch, air, called, curtain, darkness, hang, label, lit, mark, mine, outside,
    overlook, painted, paper, picture, plate, solid, swatch, system_is, tile, with_words,
    worn_picture, written,
};
pub use icons::Icons;
pub use sets::{
    MOST_SETS, SET_NAME, Set, add_set, keep_sets, on_new_sets, own_sets, ready_sets,
    sets_from_json, sets_to_json,
};
pub use taste::{GLASS, PAINTS, RADIUS, Sheet, TEXT, Talk, Taste, change, on_change, taste, watch};

/// Call it once, before the first window.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    let find = if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-f"
    };
    // The kit itself does it only for fields.
    cx.bind_keys([KeyBinding::new(find, Search, None)]);
    gpui_kit::component::set_locale("ru");
    taste::init(cx);
    sets::init(cx);
    dress::init(cx);
}

/// What the kit calls by other names.
pub trait Look {
    /// The sheet that the messages lie on.
    fn panel(&self) -> Hsla;
    /// For what matters least, like the time of a message.
    fn faint(&self) -> Hsla;
}

impl Look for Theme {
    fn panel(&self) -> Hsla {
        self.sidebar
    }

    fn faint(&self) -> Hsla {
        self.foreground.opacity(dress::faint(self.is_dark()))
    }
}

/// What a button does under the finger.
pub fn gives_way(style: StyleRefinement) -> StyleRefinement {
    style.top(px(1.))
}

/// Under what lies over the sheet.
pub fn shade(cx: &App) -> BoxShadow {
    let dark = if cx.theme().is_dark() { 0.6 } else { 0.22 };
    BoxShadow {
        color: black().opacity(dark),
        offset: point(px(0.), px(4.)),
        blur_radius: px(28.),
        spread_radius: px(0.),
        inset: false,
    }
}

/// How high the bar at the top of the window is.
pub const BAR: Rems = Rems(44. / 15.);

/// Between the channels, the sheet and the edges of the window.
pub const GAP: Rems = Rems(12. / 15.);

/// Measures of the mockup, which was drawn with text of 15 points. They grow
/// together with the text.
pub fn dp(points: f32) -> Rems {
    rems(points / 15.)
}
