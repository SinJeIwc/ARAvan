//! Asks how to call an event, when it was and what is outside there.

use aravan_protocol::{EventId, StoryCard};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, SharedString, Subscription, Window, div};
use jiff::ZonedDateTime;
use tokio::sync::mpsc::UnboundedSender;

use super::when;
use crate::board::{
    Board, Scenery, Sign, about, board_with, body, button, cancel, consequences, delete, fits,
    foot, landscape, part, places, show,
};
use crate::controls::Choice;
use crate::link::Command;
use crate::look::dp;
use crate::scene::{Hour, Landscape, Place};
use crate::words::{group, look as called, stories as say};

/// What is asked about.
pub struct Asked {
    /// `None` is for a new one.
    pub story: Option<EventId>,
    pub card: StoryCard,
    /// What stands there as long as nobody has chosen anything.
    pub usual: (Place, Hour),
}

pub struct Carding {
    commands: UnboundedSender<Command>,
    asked: Asked,
    name: Entity<InputState>,
    day: Entity<InputState>,
    place: Place,
    hour: Hour,
    /// The person has touched them. A place that nobody has chosen stays so.
    is_placed: bool,
    is_timed: bool,
    view: Entity<Landscape>,
    /// The button that deletes has been pressed once.
    sure: bool,
    _watching: [Subscription; 3],
}

const WIDE: f32 = 480.;

impl Carding {
    pub fn ask(
        commands: UnboundedSender<Command>,
        asked: Asked,
        window: &mut Window,
        cx: &mut App,
    ) {
        let carding = cx.new(|cx| Carding::new(commands, asked, window, cx));
        let name = carding.read(cx).name.clone();
        show(carding, |_| (), window, cx);
        name.update(cx, |name, cx| {
            name.focus(window, cx);
            name.select_all(window, cx);
        });
    }

    fn new(
        commands: UnboundedSender<Command>,
        asked: Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Carding {
        let (place, hour) = asked.usual;
        let name = cx.new(|cx| {
            let field = InputState::new(window, cx).placeholder(say::NAME_EXAMPLE);
            field.validate(fits).default_value(asked.card.name.clone())
        });
        let day = cx.new(|cx| {
            let field = InputState::new(window, cx).placeholder(say::DAY_EXAMPLE);
            field.default_value(asked.card.day.map(when::day_written).unwrap_or_default())
        });
        let view = landscape(place, hour, window, cx);
        let typed = |this: &mut Self, _, event: &InputEvent, cx: &mut Context<Self>| {
            if let InputEvent::Change = event {
                this.sure = false;
                cx.notify();
            }
        };
        let watching = [
            cx.subscribe(&name, typed),
            cx.subscribe(&day, typed),
            cx.observe(&view, |_, _, cx| cx.notify()),
        ];
        Carding {
            commands,
            asked,
            name,
            day,
            place,
            hour,
            is_placed: false,
            is_timed: false,
            view,
            sure: false,
            _watching: watching,
        }
    }

    fn name(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_string()
    }

    /// `None` if what is written cannot be understood.
    fn day(&self, cx: &App) -> Option<Option<i32>> {
        let text = self.day.read(cx).value();
        let taken = when::parse(&text, ZonedDateTime::now().date())?;
        Some(taken.day())
    }

    /// `None` as long as something is missing.
    fn card(&self, cx: &App) -> Option<StoryCard> {
        let (name, day, old) = (self.name(cx), self.day(cx)?, &self.asked.card);
        let is_new = self.asked.story.is_none();
        let number = |is_chosen, number, old| match is_chosen || is_new {
            true => number,
            false => old,
        };
        let card = StoryCard {
            name,
            day,
            place: number(self.is_placed, self.place.number(), old.place),
            hour: number(self.is_timed, self.hour.number(), old.hour),
        };
        (!card.name.is_empty()).then_some(card)
    }

    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.card(cx) else {
            return;
        };
        window.close_dialog(cx);
        let command = match self.asked.story {
            None => Command::AddStory(card),
            Some(_) if card == self.asked.card => return,
            Some(story) => Command::ChangeStory { story, card },
        };
        let _ = self.commands.send(command);
    }

    fn delete(&mut self, story: EventId, window: &mut Window, cx: &mut Context<Self>) {
        if self.sure {
            window.close_dialog(cx);
            let _ = self.commands.send(Command::DeleteStory(story));
        }
        self.sure = true;
        cx.notify();
    }

    fn go(&mut self, place: Place, cx: &mut Context<Self>) {
        let forward = place.number() > self.place.number();
        (self.place, self.is_placed) = (place, true);
        self.view.update(cx, |view, cx| view.go(place, forward, cx));
        cx.notify();
    }

    fn turn_to(&mut self, hour: Hour, cx: &mut Context<Self>) {
        (self.hour, self.is_timed) = (hour, true);
        self.view.update(cx, |view, cx| view.turn_to(hour, cx));
        cx.notify();
    }
}

impl Board for Carding {
    fn board(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let (name, story) = (self.name(cx), self.asked.story);
        let on_sign: SharedString = match (name.is_empty(), story) {
            (false, _) => name.into(),
            (true, None) => say::NEW_EVENT.into(),
            (true, Some(_)) => self.asked.card.name.clone().into(),
        };
        let sign = Sign {
            icon: IconName::Camera,
            name: Some(on_sign),
            bad: false,
        };
        let own = Scenery {
            landscape: self.view.clone(),
            place: called::place(Some(self.place)),
            paint: None,
            worn: say::EVENT.into(),
            over: None,
        };
        let field = |id: &'static str, words, field: &Entity<InputState>| {
            let field = Input::new(field).id(id).aria_label(words);
            field.large().h(dp(46.)).into_any_element()
        };
        let (name, day) = (
            field("name-field", say::NAME, &self.name),
            field("story-day", say::DAY, &self.day),
        );
        let told = match self.day(cx) {
            Some(_) => about(say::DAY_ABOUT, cx).into_any_element(),
            None => div()
                .id("wrong-date")
                .test_support()
                .aria_label(say::DAY_WRONG)
                .line_height(dp(22.))
                .text_color(cx.theme().danger)
                .child(say::DAY_WRONG)
                .into_any_element(),
        };
        let go = cx.listener(|this, place: &Place, _, cx| this.go(*place, cx));
        let go = move |place, window: &mut Window, cx: &mut App| go(&place, window, cx);
        let places = places(say::PLACE, (self.place, self.hour), go, window, cx);
        let turn = cx.listener(|this, hour: &Hour, _, cx| this.turn_to(*hour, cx));
        let hours = Choice::new(
            "story-hour",
            say::HOUR,
            self.hour,
            Hour::ALL,
            |hour| called::hour(Some(hour)),
            move |hour, window, cx| turn(&hour, window, cx),
        );
        let hours = hours.segments(window, cx);
        let delete = story.map(|story| {
            let press = cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.delete(story, window, cx);
            });
            let calm = cx.listener(|this, (): &(), _, cx| {
                this.sure = false;
                cx.notify();
            });
            delete(self.sure, press, move |window, cx| calm(&(), window, cx))
        });
        let act = match story {
            Some(_) => group::SAVE,
            None => group::CREATE,
        };
        let buttons = foot()
            .children(delete)
            .child(div().flex_1())
            .child(cancel())
            .child(
                button("done")
                    .primary()
                    .label(act)
                    .disabled(self.card(cx).is_none())
                    .on_click(cx.listener(|this, _, window, cx| this.done(window, cx))),
            );
        let gone = self.sure.then(|| consequences(say::DELETE_EVENT_ABOUT, cx));
        let entered = cx.listener(|this, (): &(), window, cx| this.done(window, cx));
        board_with(dialog, WIDE, sign, Some(own), window, cx)
            .on_ok(move |_, window, cx| {
                entered(&(), window, cx);
                false
            })
            .child(
                body()
                    .child(part(say::NAME, name, cx))
                    .child(part(say::DAY, day, cx).child(told))
                    .child(part(say::PLACE, places, cx))
                    .child(part(say::HOUR, hours, cx)),
            )
            .footer(v_flex().child(buttons).children(gone))
    }
}
