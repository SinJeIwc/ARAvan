//! The dialog with nothing but the picture.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Subscription, Window};

use super::{Crop, Frame, Piece};
use crate::board::{Board, Sign, board, body, button, cancel, foot, show};
use crate::words::crop as say;

type Done = Rc<dyn Fn(Piece, &mut Window, &mut App)>;

struct Asking {
    crop: Entity<Crop>,
    name: &'static str,
    done: Done,
    _watching: Subscription,
}

const WIDE: f32 = 480.;
/// Everything in the dialog except for the picture, and what is above it.
const AROUND: f32 = 400.;

/// `name` is what the picture is for. `done` is not called if the person
/// changes their mind.
pub fn ask(
    name: &'static str,
    piece: Piece,
    frame: Frame,
    done: impl Fn(Piece, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let crop = cx.new(|cx| Crop::new(frame, AROUND, cx));
    crop.update(cx, |crop, cx| crop.show(piece, window, cx));
    let asking = cx.new(|cx| Asking {
        _watching: cx.observe(&crop, |_, _, cx| cx.notify()),
        crop: crop.clone(),
        name,
        done: Rc::new(done),
    });
    show(asking, |_| (), window, cx);
    let focus = crop.read(cx).focus.clone();
    window.focus(&focus, cx);
}

impl Asking {
    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let piece = self.crop.read(cx).piece().cloned();
        window.close_dialog(cx);
        if let Some(piece) = piece {
            let done = self.done.clone();
            // It may want to open another dialog.
            window.defer(cx, move |window, cx| done(piece, window, cx));
        }
    }
}

impl Board for Asking {
    fn board(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let sign = Sign {
            icon: IconName::Crop,
            name: Some(self.name.into()),
            bad: false,
        };
        let entered = cx.listener(|this, (): &(), window, cx| this.done(window, cx));
        let done = button("done")
            .primary()
            .label(say::DONE)
            .on_click(cx.listener(|this, _, window, cx| this.done(window, cx)));
        board(dialog, WIDE, sign, window, cx)
            .on_ok(move |_, window, cx| {
                entered(&(), window, cx);
                false
            })
            .child(body().child(self.crop.clone()))
            .footer(foot().child(cancel()).child(done))
    }
}
