//! The group: channels and friends on the left, messages on the right.

mod calling;
mod cargo;
mod composer;
mod dialogs;
mod enclose;
mod faces;
mod feed;
mod gallery;
mod messages;
mod moments;
mod reactions;
mod sidebar;
mod text;
mod typing;
mod viewer;

use std::collections::HashMap;

use aravan_protocol::{ChannelId, UserId};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::h_flex;
use gpui_kit::component::input::Escape;
use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, ElementId, Entity, ExternalPaths, Focusable as _, ListAlignment, Rems,
    SharedString, StyleRefinement, Subscription, Task, Window, div, px,
};
use tokio::sync::mpsc::UnboundedSender;

use self::cargo::Cargo;
use self::composer::Composer;
use self::faces::Faces;
use self::feed::{Change, Feed};
use self::gallery::Gallery;
use self::moments::Moment;
use self::reactions::Choosing;
use self::typing::Typing;
use self::viewer::Viewer;
use crate::link::{Channel, Command, Group, Part, Person, Unread, Update};
use crate::look::{self, GAP, Look, dp};
use crate::motion::Moments;
use crate::scene::{Landscape, Walker, rug};
use crate::secret::Secret;
use crate::tune::{self, Tune};
use crate::words;

/// In a narrower window the panel lies over the messages.
const ROOMY: Rems = Rems(1080. / 15.);

pub struct GroupScreen {
    commands: UnboundedSender<Command>,
    landscape: Entity<Landscape>,
    group: Group,
    /// `None` until the program has told.
    unread: Option<HashMap<ChannelId, Unread>>,
    faces: Faces,
    channel: Option<ChannelId>,
    feed: Feed,
    rows: Entity<MessageScrollerState>,
    composer: Composer,
    moments: Moments<Moment>,
    cargo: Cargo,
    gallery: Gallery,
    viewer: Option<Viewer>,
    choosing: Option<Choosing>,
    typing: Typing,
    /// Something is drawn that moves together with the landscape.
    lively: bool,
    /// Where the open channel is from the one before it: 1 is below, and -1 is
    /// above.
    side: f32,
    /// The channel whose end the person has before their eyes.
    seen: Option<ChannelId>,
    secret: Option<Entity<Secret>>,
    /// Lives on when it is closed: a picture may still be prepared there.
    tune: Option<Entity<Tune>>,
    tuning: bool,
    /// The picture that friends will see next to the name.
    preparing: Option<Task<()>>,
    /// `None` where it cannot be changed.
    autostart: Option<bool>,
    _watching: Vec<Subscription>,
    #[cfg(test)]
    pub(crate) drawn: usize,
}

impl GroupScreen {
    pub fn new(
        group: Group,
        commands: UnboundedSender<Command>,
        landscape: Entity<Landscape>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> GroupScreen {
        let rows = cx.new(|cx| {
            MessageScrollerState::new(0, cx)
                .with_alignment(ListAlignment::Bottom)
                // For the scrollbar, until the rows have been drawn.
                .with_uniform_item_height(px(44.))
        });
        let composer = Composer::new(window, cx);
        let watching = vec![
            cx.observe_window_activation(window, |this, window, cx| this.look(window, cx)),
            cx.observe_in(&rows, window, |this, _, window, cx| {
                this.look(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(composer.field(), window, |this, _, event, window, cx| {
                this.typed(event, window, cx);
            }),
            cx.observe(&landscape, |this, _, cx| {
                if this.lively {
                    cx.notify();
                }
            }),
        ];
        let first = group.channels.first().map(|channel| channel.id);
        let mut screen = GroupScreen {
            commands,
            landscape,
            group,
            unread: None,
            faces: Faces::default(),
            channel: None,
            feed: Feed::default(),
            rows,
            composer,
            moments: Moments::default(),
            cargo: Cargo::default(),
            gallery: Gallery::default(),
            viewer: None,
            choosing: None,
            typing: Typing::default(),
            lively: false,
            side: 0.,
            seen: None,
            secret: None,
            tune: None,
            tuning: false,
            preparing: None,
            autostart: None,
            _watching: watching,
            #[cfg(test)]
            drawn: 0,
        };
        screen.faces.meet(&screen.group.people, window, cx);
        screen.gather_the_caravan(cx);
        if let Some(first) = first {
            screen.open(first, window, cx);
        }
        screen
    }

    pub fn name(&self) -> SharedString {
        self.group.name.clone().into()
    }

    /// The open channel and which one it is from the top.
    pub fn open_channel(&self) -> Option<(ChannelId, usize)> {
        let id = self.channel?;
        let all = &self.group.channels;
        let at = all.iter().position(|channel| channel.id == id)?;
        Some((id, at))
    }

    fn toggle_tune(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tuning {
            return self.close_tune(window, cx);
        }
        let tune = match self.tune.clone() {
            Some(tune) => tune,
            None => self.make_tune(window, cx),
        };
        tune.update(cx, |tune, cx| tune.follow(window, cx));
        window.focus(&tune.focus_handle(cx), cx);
        self.tuning = true;
        self.moments.begin(Moment::PanelOpened, cx);
        cx.notify();
    }

    fn make_tune(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Tune> {
        let tune = cx.new(|cx| Tune::new(window, cx));
        cx.subscribe_in(&tune, window, |this, _, event, window, cx| match event {
            tune::Event::Close => this.close_tune(window, cx),
            tune::Event::Picture(picture) => this.send(Command::Picture(picture.clone())),
        })
        .detach();
        self.tune = Some(tune.clone());
        tune
    }

    fn close_tune(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tuning = false;
        self.composer
            .field()
            .update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }

    fn person(&self, id: UserId) -> Option<&Person> {
        self.group.people.iter().find(|person| person.id == id)
    }

    fn name_of(&self, id: UserId) -> SharedString {
        let person = self.person(id);
        person.map_or(words::group::UNKNOWN.into(), |person| {
            person.name.clone().into()
        })
    }

    fn am_admin(&self) -> bool {
        self.person(self.group.me).is_some_and(|me| me.admin)
    }

    fn current(&self) -> Option<&Channel> {
        let id = self.channel?;
        self.group.channels.iter().find(|channel| channel.id == id)
    }

    fn is_muted(&self, id: ChannelId) -> bool {
        let mut channels = self.group.channels.iter();
        channels.any(|channel| channel.id == id && channel.muted)
    }

    /// Everybody who is online, and the person themselves in front.
    fn gather_the_caravan(&self, cx: &mut Context<Self>) {
        let me = self.group.me;
        let mut online: Vec<_> = self.group.people.iter().collect();
        online.retain(|person| person.id == me || person.online && !person.suspended);
        online.sort_by_key(|person| person.id != me);
        let walkers = online.iter().map(|person| Walker {
            id: person.id,
            rug: rug(person.id),
        });
        let walkers = walkers.collect();
        self.landscape
            .update(cx, |landscape, cx| landscape.walk(walkers, cx));
    }

    // ---------- news ----------

    pub fn regroup(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        self.faces.meet(&group.people, window, cx);
        self.group = group;
        self.gather_the_caravan(cx);
        if self.current().is_none()
            && let Some(first) = self.group.channels.first().map(|channel| channel.id)
        {
            self.open(first, window, cx);
        }
        // The names in the feed may have changed.
        self.rows.update(cx, |rows, cx| rows.remeasure(cx));
        cx.notify();
    }

    pub fn hear(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        if let Update::Message {
            message, new: true, ..
        } = &update
        {
            let author = message.author;
            self.landscape
                .update(cx, |landscape, cx| landscape.hop(author, cx));
        }
        match update {
            Update::Unread(unread) => self.count(unread, cx),
            Update::Stale => self.reload(),
            Update::Page {
                channel,
                messages,
                whole,
                part,
            } if Some(channel) == self.channel => {
                if !self.feed.loaded && self.side != 0. {
                    self.moments.begin(Moment::Turned, cx);
                }
                let changes = match part {
                    Part::Older => vec![self.feed.load_older(messages, whole)],
                    _ => self.feed.load(messages, whole),
                };
                for change in changes {
                    self.apply(change, cx);
                }
                self.look(window, cx);
            }
            Update::Message {
                channel, message, ..
            } if Some(channel) == self.channel => {
                let (id, deleted) = (message.id, message.text.is_none());
                let old = self.feed.get(id);
                let had_text = old.is_some_and(|old| old.text.is_some());
                if let Some(old) = old.map(|old| old.reactions.clone()) {
                    self.notice_reactions(&old, &message, cx);
                }
                let change = self.feed.put(message);
                match change {
                    Change::Added(_) => self.moments.begin(Moment::Arrived(id), cx),
                    _ if deleted && had_text => self.moments.begin(Moment::Deleted(id), cx),
                    _ => {}
                }
                self.apply(change, cx);
            }
            Update::Files(files) => self.deliver(files, cx),
            Update::Seen { picture, bytes } => {
                if let Some(bytes) = &bytes {
                    self.view_whole(picture, bytes.clone(), window, cx);
                }
                self.seen(picture, bytes, cx);
            }
            Update::Saved { folder } => {
                let saved = Notification::success(words::files::saved(&folder));
                window.push_notification(saved, cx);
            }
            Update::Sent { draft } => self.composer.sent(draft),
            Update::Failed {
                draft: Some(draft),
                text,
            } => self.not_sent(draft, text, window, cx),
            Update::Failed { draft: None, text } => {
                window.push_notification(Notification::error(text), cx);
            }
            Update::Trouble(text) => window.push_notification(Notification::warning(text), cx),
            Update::Secret(question, answer) => {
                if let Some(secret) = &self.secret
                    && secret.read(cx).question == question
                {
                    secret.update(cx, |secret, cx| secret.answer(answer, cx));
                }
            }
            Update::Typing(who) => self.hear_typing(who, cx),
            Update::Autostart(on) => self.autostart = Some(on),
            Update::Show(channel) => self.open(channel, window, cx),
            // Pages and messages of other channels, and what the window
            // itself takes care of.
            _ => return,
        }
        cx.notify();
    }

    fn count(&mut self, unread: HashMap<ChannelId, Unread>, cx: &App) {
        // What was there before the window is no news.
        if let Some(old) = &self.unread {
            for (channel, count) in &unread {
                let old = old.get(channel).copied().unwrap_or_default();
                let is_more = match self.is_muted(*channel) {
                    true => count.mentions > old.mentions,
                    false => count.messages > old.messages,
                };
                if is_more {
                    self.moments.begin(Moment::Counted(*channel), cx);
                }
            }
        }
        self.unread = Some(unread);
    }

    fn apply(&mut self, change: Change, cx: &mut Context<Self>) {
        let all = self.feed.messages().len();
        self.rows.update(cx, |rows, cx| {
            // A row may lose its name or its date to the new one above.
            let changed = match change {
                Change::None => return,
                Change::Changed(row) => row,
                Change::Added(row) => {
                    rows.splice(row..row, 1, cx);
                    row + 1
                }
                Change::Before(added) => {
                    rows.prepend(added, cx);
                    added
                }
                Change::All => return rows.reset(all, cx),
            };
            if changed < rows.item_count() {
                rows.remeasure_items(changed..changed + 1, cx);
            }
        });
    }

    // ---------- channels ----------

    fn open(&mut self, channel: ChannelId, window: &mut Window, cx: &mut Context<Self>) {
        if self.channel == Some(channel) {
            return;
        }
        self.keep_draft(cx);
        let old = self.open_channel();
        self.channel = Some(channel);
        self.side = match (old, self.open_channel()) {
            (Some((_, old)), Some((_, new))) => {
                if new > old {
                    1.
                } else {
                    -1.
                }
            }
            _ => 0.,
        };
        self.feed = Feed::default();
        self.rows.update(cx, |rows, cx| rows.reset(0, cx));
        self.reload();
        self.bring_draft(window, cx);
        self.look(window, cx);
        cx.notify();
    }

    fn reload(&self) {
        if let Some(channel) = self.channel {
            let count = self.feed.messages().len();
            self.send(Command::Load { channel, count });
        }
    }

    /// Tells what the person sees, so that it counts as read.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at_the_end = self.feed.loaded && !self.rows.read(cx).is_scrolled_up();
        let sees = at_the_end && window.is_window_active();
        let seen = self.channel.filter(|_| sees);
        if self.seen != seen {
            self.seen = seen;
            self.send(Command::Look(seen));
        }
    }
}

impl Render for GroupScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.drawn += 1;
        }
        self.moments.go_on(window, cx);
        self.cargo.begin_frame();
        self.forget_pictures(window);
        self.lively = false;
        self.load_older(cx);
        let round = cx.theme().radius_lg;
        let chat = v_flex()
            .id("chat")
            .test_support()
            .flex_1()
            .min_w_0()
            .rounded_t(round)
            .overflow_hidden()
            .bg(cx.theme().panel())
            .group("chat")
            .relative()
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                if let Some(channel) = this.channel {
                    this.attach_files(channel, files.paths().to_vec(), window, cx);
                }
            }))
            .child(self.header(cx))
            .child(self.messages(cx))
            .child(self.aside(cx))
            .child(self.composer(cx))
            .child(enclose::drop_here(cx));
        let wide = window.viewport_size().width > ROOMY.to_pixels(window.rem_size());
        let tune = self.tune.clone().filter(|_| self.tuning).map(|tune| {
            let panel = div().h_full().w(dp(tune::WIDTH)).flex_none();
            // The cursor in the field blinks, and the pictures in the panel
            // need not be drawn anew for that.
            let tune = div()
                .size_full()
                .child(tune.cached(StyleRefinement::default().size_full()));
            let panel = panel.child(self.panel_opening(tune, cx));
            match wide {
                true => panel,
                false => panel
                    .absolute()
                    .right(GAP)
                    .top_0()
                    .bottom_0()
                    .rounded_t(round)
                    .shadow(vec![look::shade(cx)]),
            }
        });
        h_flex()
            .relative()
            .on_action(
                cx.listener(|this, _: &Escape, window, cx| match this.tuning {
                    true => this.close_tune(window, cx),
                    false => cx.propagate(),
                }),
            )
            .size_full()
            .items_stretch()
            .gap(GAP)
            .px(GAP)
            .child(self.sidebar(window, cx).w(dp(232.)).flex_none())
            .child(chat)
            .children(tune)
            .children(self.viewer(window, cx))
    }
}

/// A stable name for an element that shows something with a hash.
fn id(kind: &'static str, hash: &[u8; 32]) -> ElementId {
    let mut start = [0; 8];
    start.copy_from_slice(&hash[..8]);
    (kind, u64::from_be_bytes(start)).into()
}
