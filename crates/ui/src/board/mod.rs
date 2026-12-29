//! The frame that every dialog has: above is what is outside the window, with a
//! sign on it, and below are the words and the buttons.

mod asks;
mod naming;
mod scenery;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::dialog::{Dialog, DialogId};
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FontWeight, SharedString, Window, div, px,
    white,
};

use crate::look::{curtain, dp, gives_way, with_words};
use crate::scene::{Vista, round_corners};
use crate::words::group::{CANCEL, CLOSE, DELETE, SURE};

pub use asks::{Ask, question};
pub use naming::{Answer, Dress, Kind, Naming, Special, fits};
pub use scenery::{Scenery, landscape, places};

/// What stands on the landscape.
pub struct Sign {
    pub icon: IconName,
    /// A short one: a long question is better asked below.
    pub name: Option<SharedString>,
    /// What this is about cannot be undone.
    pub bad: bool,
}

/// How high the landscape is.
const HIGH: f32 = 132.;
/// How far the sign hangs down from it.
const HANGS: f32 = 20.;
/// Between the landscape and the edge.
const EDGE: f32 = 6.;
/// Between the words and the edge.
const SIDE: f32 = 24.;

/// Something that is shown as a dialog.
pub trait Board: Sized + 'static {
    fn board(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog;
}

/// `gone` is for when the person closes it and not the program.
pub fn show<B: Board>(
    board: Entity<B>,
    gone: impl Fn(&mut App) + Clone + 'static,
    window: &mut Window,
    cx: &mut App,
) -> DialogId {
    window.open_dialog(cx, move |dialog, window, cx| {
        let gone = gone.clone();
        let dialog = board.update(cx, |board, cx| board.board(dialog, window, cx));
        dialog.on_close(move |_, _, cx| gone(cx))
    })
}

/// `wide` is in points, as everything else is.
pub fn board(dialog: Dialog, wide: f32, sign: Sign, window: &Window, cx: &App) -> Dialog {
    board_with(dialog, wide, sign, None, window, cx)
}

pub fn board_with(
    dialog: Dialog,
    wide: f32,
    sign: Sign,
    own: Option<Scenery>,
    window: &Window,
    cx: &App,
) -> Dialog {
    // It hangs from a fixed height: in the very middle its buttons would move
    // whenever a line is added.
    let high = window.viewport_size().height;
    let free = high - dp(600.).to_pixels(window.rem_size());
    dialog
        .margin_top((free * 0.35).max(high * 0.05))
        .w(dp(wide).to_pixels(window.rem_size()))
        .p_0()
        .close_button(false)
        .title(view(sign, own, window, cx))
}

fn view(sign: Sign, mut own: Option<Scenery>, window: &Window, cx: &App) -> AnyElement {
    let over = own.as_mut().and_then(|own| own.over.take());
    let theme = cx.theme();
    // In a low window the words matter more.
    let high = dp(HIGH).to_pixels(window.rem_size());
    let high = high.min(window.viewport_size().height * 0.22);
    let round = (theme.radius_lg - dp(EDGE).to_pixels(window.rem_size())).max(px(0.));
    let outside = match &own {
        Some(own) => Some(Vista::living(own.landscape.clone())),
        None => Vista::outside(cx),
    };
    let outside = outside.map(|view| match sign.name {
        Some(_) => view.lettered(px(50.)),
        None => view,
    });
    let painted = own.as_ref().and_then(|own| own.paint).map(with_words);
    let (paint, ink) = painted.unwrap_or(match sign.bad {
        true => (theme.danger, theme.danger_foreground),
        false => (theme.primary, theme.primary_foreground),
    });
    // Not a border: the kit lets a little of the paint shine around it.
    let rim = dp(5.);
    let tile = div()
        .id("tile")
        .test_support()
        .when_some(own.as_ref(), |tile, own| tile.aria_label(own.worn.clone()))
        .flex_none()
        .size(dp(66.))
        .p(rim)
        .rounded(theme.radius_lg)
        .bg(theme.background)
        .child(
            h_flex()
                .size_full()
                .justify_center()
                .rounded(theme.radius_lg - rim.to_pixels(window.rem_size()))
                .bg(paint)
                .text_color(ink)
                .child(Icon::from(sign.icon).size(dp(27.))),
        );
    let name = sign.name.map(|name| {
        div()
            .id("sign")
            .test_support()
            .aria_label(name.clone())
            .min_w_0()
            .pb(dp(18.))
            .truncate()
            .text_size(dp(21.))
            .line_height(dp(28.))
            .font_weight(FontWeight::BOLD)
            .text_color(white())
            .child(name)
    });
    let edge = dp(EDGE);
    div()
        .id("board")
        .test_support()
        .relative()
        .flex_none()
        .pt(edge)
        .px(edge)
        .pb(dp(HANGS))
        .child(
            div()
                .id("scenery")
                .test_support()
                .when_some(own, |view, own| view.aria_label(own.place))
                .relative()
                .h(high)
                .bg(theme.muted)
                .overflow_hidden()
                .children(outside)
                .children(over.map(|over| div().absolute().inset_0().child(over)))
                .child(round_corners(round, theme.background)),
        )
        .child(
            h_flex()
                .absolute()
                .left(dp(SIDE - 5.))
                .right(dp(SIDE))
                .bottom_0()
                .gap(dp(10.))
                .child(tile)
                .children(name),
        )
        .child(
            div()
                .absolute()
                .top(dp(EDGE + 9.))
                .right(dp(EDGE + 9.))
                .child(cross(cx)),
        )
        .into_any_element()
}

/// It lies on the landscape, whatever that is.
fn cross(cx: &App) -> Button {
    let paint = ButtonCustomVariant::new(cx)
        .color(curtain().opacity(0.5))
        .foreground(white())
        .hover(curtain().opacity(0.7))
        .active(curtain().opacity(0.7));
    // Escape does the same, and the first place belongs to the question.
    Button::new("close-board")
        .tab_stop(false)
        .active(gives_way)
        .custom(paint)
        .accessibility_label(CLOSE)
        .size(dp(32.))
        .p_0()
        .rounded_full()
        .child(Icon::from(IconName::X).size(dp(17.)))
        .on_click(|_, window, cx| leave(window, cx))
}

/// The button that deletes, and it works from the second press. `calm` is for
/// when the mouse has gone away after the first one.
pub fn delete(
    is_sure: bool,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    calm: impl Fn(&mut Window, &mut App) + 'static,
) -> Button {
    let label = if is_sure { SURE } else { DELETE };
    button("delete")
        .danger()
        .label(label)
        .on_click(move |click, window, cx| {
            // The second half of a double click is not an answer.
            if click.click_count() < 2 {
                press(click, window, cx);
            }
        })
        .on_hover(move |over, window, cx| {
            if !over && is_sure {
                calm(window, cx);
            }
        })
}

/// What will be gone with it. It is below the button, or that would run away
/// from the mouse.
pub fn consequences(words: &'static str, cx: &App) -> impl IntoElement + use<> {
    div()
        .id("consequences")
        .test_support()
        .aria_label(words)
        .mt(dp(-10.))
        .px(dp(SIDE))
        .pb(dp(SIDE))
        .line_height(dp(21.))
        .text_color(cx.theme().danger)
        .child(words)
}

/// As with Escape: whoever has opened it learns that it is gone.
pub fn leave(window: &mut Window, cx: &mut App) {
    window.dispatch_action(Box::new(Cancel), cx);
}

/// What is asked. If there is no room for all of it, it scrolls.
pub fn body() -> Div {
    v_flex().px(dp(SIDE)).pt(dp(16.)).pb(dp(8.)).gap(dp(14.))
}

/// The buttons, which are always within reach.
pub fn foot() -> Div {
    h_flex()
        .flex_none()
        .flex_wrap()
        .justify_end()
        .gap(dp(8.))
        .px(dp(SIDE))
        .pt(dp(8.))
        .pb(dp(SIDE))
}

pub fn button(id: &'static str) -> Button {
    Button::new(id).active(gives_way).h(dp(42.)).px(dp(18.))
}

pub fn cancel() -> Button {
    button("cancel")
        .ghost()
        .label(CANCEL)
        .on_click(|_, window, cx| leave(window, cx))
}

/// What follows from it, in a quieter voice.
pub fn about(words: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .line_height(dp(22.))
        .text_color(cx.theme().muted_foreground)
        .child(words.into())
}

/// Something to fill in, and what it is over it.
pub fn part(words: &'static str, field: AnyElement, cx: &App) -> Div {
    let caption = div()
        .text_size(dp(14.))
        .line_height(dp(20.))
        .text_color(cx.theme().muted_foreground)
        .child(SharedString::from(words));
    v_flex().gap(dp(8.)).child(caption).child(field)
}
