//! Asks how to call something and what it has to look like, and what to do with
//! it if it is there already.

use std::rc::Rc;

use aravan_protocol::{ChannelLook, MAX_NAME_BYTES};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, Entity, SharedString, Subscription, Window, div,
};

use super::{Board, Scenery, Sign, board_with, body, button, cancel, foot, show};
use crate::controls::Choice;
use crate::look::{self, dp, signs, with_words};
use crate::scene::{Landscape, Place, Vista};
use crate::words::group as say;
use crate::words::{look as called, signs as worn};

/// Whether the core would take such a name.
pub fn fits(name: &str, _: &mut App) -> bool {
    name.len() <= MAX_NAME_BYTES
}

/// What it may become.
#[derive(Clone)]
pub struct Kind {
    pub icon: IconName,
    /// The number of the icon that a new one has until another is chosen, or
    /// zero.
    pub suggests: u8,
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
    /// If one can choose what it looks like.
    pub dress: Option<Dress>,
}

pub struct Dress {
    pub look: ChannelLook,
    /// Where it is as long as nobody has chosen a place for it.
    pub usual: Place,
}

#[derive(Clone, PartialEq)]
pub enum Answer {
    Name {
        kind: usize,
        name: String,
        look: ChannelLook,
    },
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
    /// What has been chosen here so far.
    look: ChannelLook,
    /// What is outside there. The person may have another place outside the
    /// window for themselves.
    view: Option<(Entity<Landscape>, Subscription)>,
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
        let view = naming.dress.as_ref().map(|dress| {
            let place = signs::nth(&Place::ALL, dress.look.place).unwrap_or(dress.usual);
            let view = cx.new(|cx| {
                let hour = look::outside(cx).1;
                let mut view = Landscape::new(place, hour, window, cx);
                let taste = look::taste(cx).clone();
                view.weather(taste.weather, cx);
                view.pace(taste.motion, cx);
                view
            });
            let watching = cx.observe(&view, |_, _, cx| cx.notify());
            (view, watching)
        });
        Asked {
            look: naming
                .dress
                .as_ref()
                .map(|dress| dress.look)
                .unwrap_or_default(),
            naming,
            field,
            sure: false,
            then,
            view,
        }
    }

    /// What everybody will see.
    fn look(&self) -> ChannelLook {
        let icon = match self.look.icon {
            0 => self.naming.kinds[self.naming.chosen].suggests,
            chosen => chosen,
        };
        ChannelLook { icon, ..self.look }
    }

    fn place(&self) -> Option<Place> {
        let usual = self.naming.dress.as_ref()?.usual;
        Some(signs::nth(&Place::ALL, self.look.place).unwrap_or(usual))
    }

    fn go(&mut self, place: Place, cx: &mut Context<Self>) {
        let forward = self
            .place()
            .is_some_and(|old| place.number() > old.number());
        self.look.place = place.number();
        if let Some((view, _)) = &self.view {
            view.update(cx, |view, cx| view.go(place, forward, cx));
        }
        cx.notify();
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
        let look = self.look();
        let old = self.naming.dress.as_ref().map(|dress| dress.look);
        if self.naming.name.as_ref() != Some(&name) || old.is_some_and(|old| old != look) {
            (self.then)(Answer::Name { kind, name, look }, window, cx);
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

    fn scenery(&self) -> Option<Scenery> {
        let (landscape, _) = self.view.as_ref()?;
        let look = self.look();
        Some(Scenery {
            landscape: landscape.clone(),
            place: called::place(self.place()),
            paint: signs::tone(look.colour),
            worn: worn::worn(look.icon, look.colour),
        })
    }

    /// An icon, a colour and a place, one under another.
    fn dress(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(place) = self.place() else {
            return vec![];
        };
        let (look, kind) = (self.look(), &self.naming.kinds[self.naming.chosen]);
        // The usual one may be among them.
        let same = |number: &u8| signs::icon(*number, false) == kind.icon;
        let icon = match signs::icons().contains(&look.icon) {
            true => look.icon,
            false => signs::icons().find(same).unwrap_or(0),
        };
        let paint = signs::tone(look.colour).map(with_words);
        let theme = cx.theme();
        let paint = paint.unwrap_or((theme.primary, theme.primary_foreground));
        let choose = |set: fn(&mut ChannelLook, u8)| {
            let set = cx.listener(move |this, number: &u8, _, cx| {
                set(&mut this.look, *number);
                cx.notify();
            });
            move |number, window: &mut Window, cx: &mut App| set(&number, window, cx)
        };
        let (dye, wear) = (
            choose(|look, number| look.colour = number),
            choose(|look, number| look.icon = number),
        );
        let go = cx.listener(|this, place: &Place, _, cx| this.go(*place, cx));
        let icons = Choice::new(
            "icon",
            worn::ICON,
            icon,
            signs::icons(),
            |number| worn::icon(number).unwrap_or(worn::USUAL),
            wear,
        );
        let tones = Choice::new(
            "tone",
            worn::TONE,
            look.colour,
            signs::tones(),
            |number| worn::tone(number).unwrap_or(worn::USUAL),
            dye,
        );
        let places = Choice::new(
            "place",
            worn::PLACE,
            place,
            Place::ALL,
            |place| called::place(Some(place)),
            move |place, window, cx| go(&place, window, cx),
        );
        let hour = look::outside(cx).1;
        let name = look::air(cx).text;
        let views = Place::ALL.map(|place| {
            let view = Vista::new(place, hour).named();
            (view.into_any_element(), name)
        });
        let icon = |number| signs::icon(number, false);
        let icons = icons.icons(icon, paint, window, cx);
        let dot = |number| signs::tone(number).unwrap_or_default();
        let tones = tones.paints(dot, None, None, window, cx);
        let places = places.small_views(views, window, cx);
        [
            (worn::ICON, icons),
            (worn::TONE, tones),
            (worn::PLACE, places),
        ]
        .map(|(words, choice)| part(words, choice, cx))
        .into()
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
        let own = self.scenery();
        let known = signs::icons().contains(&self.look().icon);
        let sign = Sign {
            icon: match known {
                true => signs::icon(self.look().icon, false),
                false => kind.icon,
            },
            name: Some(on_sign),
            bad: false,
        };
        let choice = (kinds.len() > 1).then(|| {
            let turn = cx.listener(|this, kind: &usize, window, cx| this.turn(*kind, window, cx));
            Choice::new(
                "kind",
                say::KIND,
                self.naming.chosen,
                0..kinds.len(),
                |number| kinds[number].name,
                move |kind, window, cx| turn(&kind, window, cx),
            )
            .segments(window, cx)
        });
        let field = Input::new(&self.field)
            .id("name-field")
            .aria_label(kind.field)
            .large()
            .h(dp(46.));
        let field = part(kind.field, field.into_any_element(), cx);
        let dress = self.dress(window, cx);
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
        board_with(dialog, WIDE, sign, own, window, cx)
            .on_ok(move |_, window, cx| {
                entered(&(), window, cx);
                false
            })
            .child(body().children(choice).child(field).children(dress))
            .footer(v_flex().child(buttons).children(consequences))
    }
}

/// Something to fill in, and what it is over it.
fn part(words: &'static str, field: AnyElement, cx: &App) -> Div {
    let caption = div()
        .text_size(dp(14.))
        .line_height(dp(20.))
        .text_color(cx.theme().muted_foreground)
        .child(SharedString::from(words));
    v_flex().gap(dp(8.)).child(caption).child(field)
}
