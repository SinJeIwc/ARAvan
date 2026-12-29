//! Asks when a photo was taken and which event it belongs to.

use aravan_protocol::{EventId, Taken};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, SharedString, Subscription, Window, div};
use jiff::ZonedDateTime;
use tokio::sync::mpsc::UnboundedSender;

use super::when;
use crate::board::{Board, Sign, about, board, body, button, cancel, foot, part, show};
use crate::controls::Choice;
use crate::link::{Command, PhotoChange};
use crate::look::dp;
use crate::words::{group, stories as say};

pub struct Fixing {
    commands: UnboundedSender<Command>,
    /// The same one, if several friends have added it.
    photos: Vec<EventId>,
    /// As it is now.
    taken: Taken,
    story: Option<EventId>,
    /// As it will be.
    chosen: Option<EventId>,
    stories: Vec<(Option<EventId>, SharedString)>,
    field: Entity<InputState>,
    _typing: Subscription,
}

const WIDE: f32 = 480.;

impl Fixing {
    pub fn ask(
        commands: UnboundedSender<Command>,
        photos: Vec<EventId>,
        (taken, story): (Taken, Option<EventId>),
        stories: Vec<(Option<EventId>, SharedString)>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let fixing = cx.new(|cx| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(say::TAKEN_EXAMPLE)
                    .default_value(when::written(taken))
            });
            let typing = cx.subscribe(&field, |_, _, event, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            });
            Fixing {
                commands,
                photos,
                taken,
                story,
                chosen: story,
                stories,
                field,
                _typing: typing,
            }
        });
        let field = fixing.read(cx).field.clone();
        show(fixing, |_| (), window, cx);
        field.update(cx, |field, cx| field.focus(window, cx));
    }

    /// `None` if what is written cannot be understood.
    fn wanted(&self, cx: &App) -> Option<Taken> {
        let text = self.field.read(cx).value();
        // The seconds are not in the field, and they have to stay.
        if text.trim() == when::written(self.taken) {
            return Some(self.taken);
        }
        when::parse(&text, ZonedDateTime::now().date())
    }

    fn done(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(taken) = self.wanted(cx) else {
            return;
        };
        window.close_dialog(cx);
        if (taken, self.chosen) == (self.taken, self.story) {
            return;
        }
        let photos = self.photos.iter();
        let changes = photos.map(|photo| PhotoChange {
            photo: *photo,
            story: self.chosen,
            taken,
        });
        let _ = self.commands.send(Command::ChangePhotos(changes.collect()));
    }
}

impl Board for Fixing {
    fn board(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let sign = Sign {
            icon: IconName::Calendar,
            name: Some(say::PHOTO.into()),
            bad: false,
        };
        let is_clear = self.wanted(cx).is_some();
        let field = Input::new(&self.field)
            .id("taken")
            .aria_label(say::TAKEN)
            .large()
            .h(dp(46.));
        let told = match is_clear {
            true => about(say::TAKEN_ABOUT, cx).into_any_element(),
            false => div()
                .id("wrong-date")
                .test_support()
                .aria_label(say::TAKEN_WRONG)
                .line_height(dp(22.))
                .text_color(cx.theme().danger)
                .child(say::TAKEN_WRONG)
                .into_any_element(),
        };
        let choose = cx.listener(|this, story: &Option<EventId>, _, cx| {
            this.chosen = *story;
            cx.notify();
        });
        let name = |story| {
            let known = self.stories.iter().find(|(id, _)| *id == story);
            known.map(|(_, name)| name.clone()).unwrap_or_default()
        };
        let stories = Choice::new(
            "photo-story",
            say::BELONGS,
            self.chosen,
            self.stories.iter().map(|(story, _)| *story),
            name,
            move |story, window, cx| choose(&story, window, cx),
        );
        // There may be a lot of them.
        let stories = div()
            .id("photo-stories")
            .max_h(dp(170.))
            .overflow_y_scroll()
            .child(stories.pills(window, cx));
        let entered = cx.listener(|this, (): &(), window, cx| this.done(window, cx));
        board(dialog, WIDE, sign, window, cx)
            .on_ok(move |_, window, cx| {
                entered(&(), window, cx);
                false
            })
            .child(
                body()
                    .child(part(say::TAKEN, field.into_any_element(), cx).child(told))
                    .child(part(say::BELONGS, stories.into_any_element(), cx)),
            )
            .footer(
                foot().child(cancel()).child(
                    button("done")
                        .primary()
                        .label(group::SAVE)
                        .disabled(!is_clear)
                        .on_click(cx.listener(|this, _, window, cx| this.done(window, cx))),
                ),
            )
    }
}
