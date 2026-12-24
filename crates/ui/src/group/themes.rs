//! Choosing a theme. The window puts it on at once, so that one can see it.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, FontWeight, SharedString, Window, div, px};
use tokio::sync::mpsc::UnboundedSender;

use crate::link::Command;
use crate::look::{self, Scheme, dp, preview};
use crate::words::theme as say;

pub fn choose(commands: UnboundedSender<Command>, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let card = |scheme| card(scheme, commands.clone(), cx);
        let pair = |left, right| h_flex().gap(dp(12.)).child(card(left)).child(card(right));
        dialog
            .title(say::TITLE)
            .w(px(520.))
            .p(dp(24.))
            // Nothing should lie over the window that is being judged.
            .overlay(false)
            .child(
                v_flex()
                    .pt(dp(4.))
                    .gap(dp(12.))
                    .child(pair(Scheme::Glow, Scheme::Day))
                    .child(pair(Scheme::Midnight, Scheme::Hearth))
                    .child(system(commands.clone(), cx)),
            )
    });
}

fn words(scheme: Scheme) -> &'static str {
    match scheme {
        Scheme::System => say::SYSTEM,
        Scheme::Glow => say::GLOW,
        Scheme::Day => say::DAY,
        Scheme::Midnight => say::MIDNIGHT,
        Scheme::Hearth => say::HEARTH,
    }
}

fn card(scheme: Scheme, commands: UnboundedSender<Command>, cx: &App) -> Div {
    let inside = v_flex()
        .size_full()
        .gap(dp(10.))
        .child(div().w_full().h(dp(112.)).child(preview(scheme, cx)))
        .child(name(scheme, cx).px(dp(4.)));
    option(scheme, inside, commands, cx).flex_1().h(dp(164.))
}

fn system(commands: UnboundedSender<Command>, cx: &App) -> Div {
    let about = div()
        .text_size(dp(13.))
        .text_color(cx.theme().muted_foreground)
        .child(say::SYSTEM_ABOUT);
    let words = v_flex()
        .flex_1()
        .min_w_0()
        .items_start()
        .gap(dp(3.))
        .child(name(Scheme::System, cx))
        .child(about);
    let picture = div().w(dp(132.)).h_full().flex_none();
    let inside = h_flex()
        .size_full()
        .gap(dp(14.))
        .pr(dp(4.))
        .child(picture.child(preview(Scheme::System, cx)))
        .child(words);
    option(Scheme::System, inside, commands, cx).h(dp(86.))
}

fn option(
    scheme: Scheme,
    inside: impl IntoElement,
    commands: UnboundedSender<Command>,
    cx: &App,
) -> Div {
    let chosen = look::chosen(cx) == scheme;
    let button = Button::new(SharedString::from(format!("theme-{}", scheme.name())))
        .ghost()
        .accessibility_label(words(scheme))
        .aria_selected(chosen)
        .size_full()
        .p(dp(7.))
        .rounded(cx.theme().radius_lg)
        .on_click(move |_, _, cx| {
            look::wear(scheme, cx);
            let _ = commands.send(Command::Theme(scheme));
        })
        .child(inside);
    // A button under the mouse has no border, and this one must be seen.
    div()
        .border_1()
        .border_color(match chosen {
            true => cx.theme().primary,
            false => cx.theme().border,
        })
        .rounded(cx.theme().radius_lg)
        .child(button)
}

fn name(scheme: Scheme, cx: &App) -> Div {
    let chosen = look::chosen(cx) == scheme;
    h_flex()
        .w_full()
        .justify_between()
        .font_weight(FontWeight::MEDIUM)
        .child(words(scheme))
        .when(chosen, |line| {
            line.child(Icon::from(IconName::Check).text_color(cx.theme().primary))
        })
}
