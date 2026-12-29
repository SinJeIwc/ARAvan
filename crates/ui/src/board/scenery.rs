//! A dialog that is about a place shows this place and not what is outside the
//! window: the person may have chosen something else for themselves.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Hsla, Window};

use crate::controls::Choice;
use crate::look;
use crate::scene::{Hour, Landscape, Place, Vista};
use crate::words::look as called;

/// What some dialogs have instead of what is outside the window.
pub struct Scenery {
    /// Whoever shows it has to be drawn anew when it moves.
    pub landscape: Entity<Landscape>,
    pub place: &'static str,
    /// Of the sign, if it is not the usual one.
    pub paint: Option<Hsla>,
    /// What is on the sign, for those who cannot see it.
    pub worn: String,
    /// Lies on the landscape.
    pub over: Option<AnyElement>,
}

/// It moves as much as the person allows everything to move.
pub fn landscape(place: Place, hour: Hour, window: &mut Window, cx: &mut App) -> Entity<Landscape> {
    let taste = look::taste(cx).clone();
    cx.new(|cx| {
        let mut view = Landscape::new(place, hour, window, cx);
        view.weather(taste.weather, cx);
        view.pace(taste.motion, cx);
        view
    })
}

/// All places in small, one of them chosen.
pub fn places(
    words: &'static str,
    (place, hour): (Place, Hour),
    act: impl Fn(Place, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let name = look::air(cx).text;
    let views = Place::ALL.map(|place| {
        let view = Vista::new(place, hour).named();
        (view.into_any_element(), name)
    });
    let name = |place| called::place(Some(place));
    Choice::new("place", words, place, Place::ALL, name, act).small_views(views, window, cx)
}
