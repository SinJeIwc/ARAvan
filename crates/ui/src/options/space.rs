//! Which files of the friends come by themselves, and how much of the disk they
//! may take.

use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, SharedString, Task, Window, div};
use tokio::sync::mpsc::UnboundedSender;

use super::page::Page;
use super::parts::title_and;
use crate::controls::Choice;
use crate::hint::hint;
use crate::link::{Automatic, Command, Space, Update};
use crate::look::dp;
use crate::words::files::size;
use crate::words::{household as say, options};

const EVERY: Duration = Duration::from_secs(2);

const GB: u64 = 1 << 30;
const AUTOMATIC: [Automatic; 3] = [Automatic::Nothing, Automatic::Pictures, Automatic::Small];
const SPACES: [u64; 6] = [2 * GB, 5 * GB, 10 * GB, 25 * GB, 50 * GB, 100 * GB];

pub struct SpacePage {
    commands: UnboundedSender<Command>,
    /// `None` until the program has told.
    space: Option<Space>,
    asking: Option<Task<()>>,
}

impl SpacePage {
    pub fn new(commands: UnboundedSender<Command>) -> SpacePage {
        SpacePage {
            commands,
            space: None,
            asking: None,
        }
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }
}

impl Page for SpacePage {
    fn lead(&self) -> SharedString {
        options::SPACE_LEAD.into()
    }

    /// Files come all the time, so it is asked again and again, but only while
    /// somebody looks.
    fn begin(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.asking = Some(cx.spawn(async move |this, cx| {
            while this
                .update(cx, |this, _| this.send(Command::AskSpace))
                .is_ok()
            {
                cx.background_executor().timer(EVERY).await;
            }
        }));
    }

    fn end(&mut self, _: &mut Context<Self>) {
        self.asking = None;
    }

    fn hear(&mut self, update: &Update, _: &mut Window, cx: &mut Context<Self>) {
        if let Update::Space(space) = update {
            self.space = Some(*space);
            cx.notify();
        }
    }
}

impl Render for SpacePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(space) = self.space else {
            return v_flex();
        };
        let Space {
            taken,
            limit,
            automatic,
            ..
        } = space;
        let this = cx.weak_entity();
        let come = Choice::new(
            "automatic",
            say::AUTOMATIC,
            automatic,
            AUTOMATIC,
            say::automatic,
            move |what, _, cx| {
                let _ = this.update(cx, |this, _| this.send(Command::LoadByItself(what)));
            },
        );
        let about = hint(
            "about-automatic",
            say::AUTOMATIC_MORE,
            say::AUTOMATIC_ABOUT,
            cx,
        );
        let this = cx.weak_entity();
        let choice = Choice::new(
            "space",
            say::SPACE,
            limit,
            SPACES,
            size,
            move |bytes, _, cx| {
                let _ = this.update(cx, |this, _| this.send(Command::GiveSpace(bytes)));
            },
        );
        let taken = say::taken(taken);
        let taken = div()
            .id("taken")
            .test_support()
            .aria_label(taken.clone())
            .pt(dp(10.))
            .text_size(dp(13.))
            .text_color(cx.theme().muted_foreground)
            .child(taken);
        let more = hint("about-space", say::SPACE_MORE, say::SPACE_ABOUT, cx);
        v_flex()
            .child(title_and(say::AUTOMATIC, about))
            .child(come.segments(window, cx))
            .child(title_and(say::SPACE, more))
            .child(choice.pills(window, cx))
            .child(taken)
    }
}
