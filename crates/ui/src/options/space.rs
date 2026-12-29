//! Which files of the friends come by themselves, and how much of the disk they
//! may take.

use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Hsla, SharedString, Task, Window, div};
use tokio::sync::mpsc::UnboundedSender;

use super::page::Page;
use super::parts::title_and;
use crate::controls::{Choice, toggle};
use crate::hint::hint;
use crate::link::{AlbumSpace, Automatic, Command, Space, Update};
use crate::look::dp;
use crate::words::files::size;
use crate::words::{household as say, options, stories};

const EVERY: Duration = Duration::from_secs(2);

const GB: u64 = 1 << 30;
const AUTOMATIC: [Automatic; 3] = [Automatic::Nothing, Automatic::Pictures, Automatic::Small];
const SPACES: [u64; 6] = [2 * GB, 5 * GB, 10 * GB, 25 * GB, 50 * GB, 100 * GB];

pub struct SpacePage {
    commands: UnboundedSender<Command>,
    /// `None` until the program has told.
    space: Option<Space>,
    has_album: bool,
    asking: Option<Task<()>>,
}

impl SpacePage {
    pub fn new(commands: UnboundedSender<Command>) -> SpacePage {
        SpacePage {
            commands,
            space: None,
            has_album: false,
            asking: None,
        }
    }

    /// Of the shared photos. They are not counted in the limit above.
    fn album(&self, size: AlbumSpace, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let keep = Choice::new(
            "originals",
            stories::STORIES,
            size.originals,
            [true, false],
            stories::keep,
            move |originals, _, cx| {
                let _ = this.update(cx, |this, _| this.send(Command::KeepOriginals(originals)));
            },
        );
        let more = hint("about-album", stories::KEEP_MORE, stories::KEEP_ABOUT, cx);
        let coming = if size.originals { size.coming } else { 0 };
        let (muted, plain) = (cx.theme().muted_foreground, cx.theme().foreground);
        let taken = stories::taken_here(size.taken, coming);
        let taken = line("album-taken", taken, muted);
        let tight = (size.is_tight).then(|| line("tight", stories::TIGHT.into(), plain));
        v_flex()
            .child(title_and(stories::STORIES, more))
            .child(keep.segments(window, cx))
            .child(taken)
            .children(tight)
            .into_any_element()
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
        match update {
            Update::Space(space) => self.space = Some(*space),
            Update::Album(album) => self.has_album = album.is_some(),
            _ => return,
        }
        cx.notify();
    }
}

fn line(id: &'static str, words: String, colour: Hsla) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .aria_label(words.clone())
        .pt(dp(10.))
        .text_size(dp(13.))
        .line_height(dp(19.))
        .text_color(colour)
        .child(words)
        .into_any_element()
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
            washes,
            album,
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
        let taken = line("taken", say::taken(taken), cx.theme().muted_foreground);
        let more = hint("about-space", say::SPACE_MORE, say::SPACE_ABOUT, cx);
        let album = (self.has_album).then(|| self.album(album, window, cx));
        let this = cx.weak_entity();
        let wash = toggle(
            "washes",
            stories::WASH,
            Some(hint(
                "about-washes",
                stories::WASH,
                stories::WASH_ALWAYS_ABOUT,
                cx,
            )),
            washes,
            Some(move |on, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, _| this.send(Command::Wash(on)));
            }),
            cx,
        );
        v_flex()
            .child(title_and(say::AUTOMATIC, about))
            .child(come.segments(window, cx))
            .child(title_and(say::SPACE, more))
            .child(choice.pills(window, cx))
            .child(taken)
            .children(album)
            .child(div().pt(dp(22.)).child(wash))
    }
}
