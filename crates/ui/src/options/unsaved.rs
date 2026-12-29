//! What has been changed and not told to the friends: the bar over the sheet
//! and the question for whoever leaves.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, FontWeight, SharedString, Window, div};

use super::Options;
use crate::board::{Sign, board, button, foot, question};
use crate::look::{dp, gives_way, shade};
use crate::words::options as say;

pub struct Unsaved {
    pub words: SharedString,
    /// Whether the friends may be told that at all.
    pub fits: bool,
}

/// So that whatever is at the bottom of the sheet can be seen over the bar.
pub const ROOM: f32 = 84.;

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

const WIDE: f32 = 460.;

/// `up` is where it is on its way from below, up to 1.
pub fn bar(unsaved: Unsaved, up: f32, cx: &mut Context<Options>) -> impl IntoElement + use<> {
    let theme = cx.theme();
    // It has to be seen over anything, so it is the other way round.
    let (paper, ink) = (theme.foreground, theme.background);
    let quiet = ButtonCustomVariant::new(cx)
        .color(ink.opacity(0.09))
        .foreground(ink)
        .hover(ink.opacity(0.16))
        .active(ink.opacity(0.16));
    let button = |id| Button::new(id).active(gives_way).h(dp(40.)).px(dp(18.));
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(dp(18. - 110. * (1. - up)))
        .px(dp(18.))
        .flex()
        .justify_center()
        .child(
            h_flex()
                .id("save-bar")
                .test_support()
                .aria_label(unsaved.words.clone())
                .occlude()
                // It comes up right under the mouse of whoever clicks twice.
                .capture_any_mouse_down(|press, _, cx| {
                    if press.click_count > 1 {
                        cx.stop_propagation();
                    }
                })
                .w_full()
                .max_w(dp(620.))
                .flex_wrap()
                .gap(dp(10.))
                .p(dp(11.))
                .pl(dp(20.))
                .rounded(theme.radius_lg)
                .bg(paper)
                .text_color(ink)
                .shadow(vec![shade(cx)])
                .child(
                    div()
                        .flex_1()
                        .min_w(dp(130.))
                        .line_height(dp(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(unsaved.words),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .gap(dp(10.))
                        .child(
                            button("take-back")
                                .custom(quiet)
                                .label(say::TAKE_BACK)
                                .on_click(
                                    cx.listener(|options, _, _, cx| options.page().forget(cx)),
                                ),
                        )
                        .child(
                            button("save")
                                .primary()
                                .label(say::SAVE)
                                .disabled(!unsaved.fits)
                                .on_click(cx.listener(|options, _, _, cx| options.page().save(cx))),
                        ),
                ),
        )
}

/// Asks what to do with it. If the person does not stay, `then` comes next.
pub fn ask(options: Entity<Options>, then: Then, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    window.open_dialog(cx, move |dialog, window, cx| {
        // It may change under the question: a photo gets ready, for example.
        let unsaved = options.read(cx).unsaved(cx).unwrap_or(Unsaved {
            words: say::NOTHING_LEFT.into(),
            fits: true,
        });
        let leave = |act: fn(&Options, &mut App)| {
            let (options, then) = (options.clone(), then.clone());
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                window.close_dialog(cx);
                options.update(cx, |options, cx| act(options, cx));
                then(window, cx);
            }
        };
        let sign = Sign {
            icon: IconName::Pencil,
            name: None,
            bad: false,
        };
        let forget = button("leave-unsaved")
            .label(say::LEAVE_UNSAVED)
            .on_click(leave(|options, cx| options.page().forget(cx)));
        let save = button("save-and-leave")
            .primary()
            .label(say::SAVE)
            .disabled(!unsaved.fits)
            .on_click(leave(|options, cx| options.page().save(cx)));
        let stay = button("stay")
            .ghost()
            .label(say::STAY)
            .on_click(|_, window, cx| window.close_dialog(cx));
        board(dialog, WIDE, sign, window, cx)
            .child(question(say::LEAVE_ASK, unsaved.words, cx))
            .footer(foot().child(stay).child(forget).child(save))
    });
}
