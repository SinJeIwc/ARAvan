//! Asks how to call something, and what to do with it if it is there already.

use std::rc::Rc;

use aravan_protocol::MAX_NAME_BYTES;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, SharedString, Window, div};

use super::{Board, Sign, board, body, button, cancel, foot, show};
use crate::controls::Choice;
use crate::look::dp;
use crate::words::group as say;

/// Whether the core would take such a name.
pub fn fits(name: &str, _: &mut App) -> bool {
    name.len() <= MAX_NAME_BYTES
}

/// What it may become.
#[derive(Clone)]
pub struct Kind {
    pub icon: IconName,
    /// On the button that chooses it.
    pub name: &'static str,
    /// On the sign, until it is called somehow.
    pub nameless: &'static str,
    /// Over the field, and in it while it is empty.
    pub field: &'static str,
    pub example: &'static str,
}

pub struct Naming {
    /// If there are several, one of them is chosen here.
    pub kinds: Vec<Kind>,
    pub chosen: usize,
    /// How it is called now, if it is there.
    pub name: Option<String>,
    /// On the button.
    pub act: &'static str,
    /// What happens if it is deleted, if that is allowed.
    pub delete: Option<&'static str>,
}

#[derive(Clone, PartialEq)]
pub enum Answer {
    Name { kind: usize, name: String },
    Delete,
}

type Then = Rc<dyn Fn(Answer, &mut Window, &mut App)>;

impl Naming {
    pub fn ask(
        self,
        then: impl Fn(Answer, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let asked = cx.new(|cx| Asked::new(self, Rc::new(then), window, cx));
        let field = asked.read(cx).field.clone();
        show(asked, |_| (), window, cx);
        field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }
}

struct Asked {
    naming: Naming,
    field: Entity<InputState>,
    /// The button that deletes has been pressed once.
    sure: bool,
    then: Then,
}

const WIDE: f32 = 480.;

impl Asked {
    fn new(naming: Naming, then: Then, window: &mut Window, cx: &mut Context<Self>) -> Asked {
        let field = cx.new(|cx| {
            let example = naming.kinds[naming.chosen].example;
            let field = InputState::new(window, cx).placeholder(example);
            let name = naming.name.clone().unwrap_or_default();
            field.validate(fits).default_value(name)
        });
        cx.subscribe(&field, |this, _, event, cx| {
            if let InputEvent::Change = event {
                this.sure = false;
                cx.notify();
            }
        })
        .detach();
        Asked {
            naming,
            field,
            sure: false,
            then,
        }
    }

    fn name(&self, cx: &App) -> String {
        self.field.read(cx).value().trim().to_string()
    }

    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, kind) = (self.name(cx), self.naming.chosen);
        if name.is_empty() {
            return;
        }
        window.close_dialog(cx);
        if self.naming.name.as_ref() != Some(&name) {
            (self.then)(Answer::Name { kind, name }, window, cx);
        }
    }

    fn delete(&mut self, press: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The second half of a double click is not an answer.
        if press.click_count() > 1 {
            return;
        }
        if self.sure {
            window.close_dialog(cx);
            (self.then)(Answer::Delete, window, cx);
        }
        self.sure = true;
        cx.notify();
    }

    fn turn(&mut self, kind: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.naming.chosen = kind;
        let example = self.naming.kinds[kind].example;
        self.field.update(cx, |field, cx| {
            field.set_placeholder(example, window, cx);
            field.focus(window, cx);
        });
        cx.notify();
    }
}

impl Board for Asked {
    fn board(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let kinds = &self.naming.kinds;
        let kind = kinds[self.naming.chosen].clone();
        let (name, old) = (self.name(cx), self.naming.name.clone());
        let on_sign = match &old {
            _ if !name.is_empty() => name.clone().into(),
            Some(old) => old.clone().into(),
            None => kind.nameless.into(),
        };
        let sign = Sign {
            icon: kind.icon,
            name: Some(on_sign),
            bad: false,
        };
        let choice = (kinds.len() > 1).then(|| {
            let turn = cx.listener(|this, kind: &usize, window, cx| this.turn(*kind, window, cx));
            Choice::new(
                "place",
                say::KIND,
                self.naming.chosen,
                0..kinds.len(),
                |number| kinds[number].name,
                move |kind, window, cx| turn(&kind, window, cx),
            )
            .segments(window, cx)
        });
        let field = v_flex().gap(dp(8.)).child(caption(kind.field, cx)).child(
            Input::new(&self.field)
                .id("name-field")
                .aria_label(kind.field)
                .large()
                .h(dp(46.)),
        );
        let delete = self.naming.delete.map(|_| {
            let label = if self.sure { say::SURE } else { say::DELETE };
            button("delete")
                .danger()
                .label(label)
                .on_click(cx.listener(Self::delete))
                .on_hover(cx.listener(|this, over: &bool, _, cx| {
                    if !over && this.sure {
                        this.sure = false;
                        cx.notify();
                    }
                }))
        });
        let buttons = foot()
            .children(delete)
            .child(div().flex_1())
            .child(cancel())
            .child(
                button("done")
                    .primary()
                    .label(self.naming.act)
                    .disabled(name.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.done(window, cx))),
            );
        // Below the button, or it would run away from the mouse.
        let consequences = self.naming.delete.filter(|_| self.sure).map(|words| {
            div()
                .id("consequences")
                .test_support()
                .aria_label(words)
                .mt(dp(-10.))
                .px(dp(super::SIDE))
                .pb(dp(super::SIDE))
                .line_height(dp(21.))
                .text_color(cx.theme().danger)
                .child(words)
        });
        let entered = cx.listener(|this, (): &(), window, cx| this.done(window, cx));
        board(dialog, WIDE, sign, window, cx)
            .on_ok(move |_, window, cx| {
                entered(&(), window, cx);
                false
            })
            .child(body().children(choice).child(field))
            .footer(v_flex().child(buttons).children(consequences))
    }
}

fn caption(words: &'static str, cx: &App) -> impl IntoElement + use<> {
    div()
        .text_size(dp(14.))
        .line_height(dp(20.))
        .text_color(cx.theme().muted_foreground)
        .child(SharedString::from(words))
}
