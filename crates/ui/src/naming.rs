//! Asks how to call something.

use aravan_protocol::MAX_NAME_BYTES;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Window, px};

use crate::look::{dp, gives_way};
use crate::words::group as say;

/// Whether the core would take such a name.
pub fn fits(name: &str, _: &mut App) -> bool {
    name.len() <= MAX_NAME_BYTES
}

pub struct Naming {
    pub title: &'static str,
    pub label: &'static str,
    /// Its id and what is written on it.
    pub button: (&'static str, &'static str),
    /// How it is called now, if it is there.
    pub name: String,
}

impl Naming {
    pub fn ask(
        self,
        then: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Naming {
            title,
            label,
            button: (button, act),
            name: before,
        } = self;
        let name = cx.new(|cx| {
            let field = InputState::new(window, cx).placeholder(label);
            field.validate(fits).default_value(before.clone())
        });
        let done = {
            let name = name.clone();
            move |window: &mut Window, cx: &mut App| {
                let name = name.read(cx).value().trim().to_string();
                if name.is_empty() {
                    return;
                }
                window.close_dialog(cx);
                if name != before {
                    then(name, window, cx);
                }
            }
        };
        let entered = done.clone();
        window
            .subscribe(&name, cx, move |_, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    entered(window, cx);
                }
            })
            .detach();
        name.update(cx, |name, cx| {
            name.focus(window, cx);
            name.select_all(window, cx);
        });
        window.open_dialog(cx, move |dialog, _, _| {
            let done = done.clone();
            dialog.title(title).w(px(400.)).p(dp(24.)).child(
                v_flex()
                    .pt(dp(4.))
                    .gap(dp(16.))
                    .child(
                        Input::new(&name)
                            .id("name-field")
                            .aria_label(label)
                            .large()
                            .h(dp(44.)),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap(dp(8.))
                            .child(
                                Button::new("cancel")
                                    .active(gives_way)
                                    .ghost()
                                    .h(dp(40.))
                                    .px(dp(16.))
                                    .label(say::CANCEL)
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                Button::new(button)
                                    .active(gives_way)
                                    .primary()
                                    .h(dp(40.))
                                    .px(dp(16.))
                                    .label(act)
                                    .on_click(move |_, window, cx| done(window, cx)),
                            ),
                    ),
            )
        });
    }
}
