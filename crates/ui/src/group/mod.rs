//! The group: channels and friends on the left, messages on the right.

mod barred;
mod calling;
mod cargo;
mod channels;
mod composer;
mod dialogs;
mod enclose;
mod feed;
mod gallery;
mod messages;
mod moments;
mod reactions;
mod search;
mod sidebar;
mod text;
mod typing;
mod viewer;
mod voice;
mod way;

use std::collections::HashMap;

use aravan_protocol::{ChannelId, UserId};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::h_flex;
use gpui_kit::component::input::{self, Escape};
use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyView, App, Context, ElementId, Entity, EventEmitter, ExternalPaths, FocusHandle,
    Focusable as _, ListAlignment, ListOffset, Rems, SharedString, StyleRefinement, Subscription,
    Task, Window, div, px,
};
use tokio::sync::mpsc::UnboundedSender;

use self::cargo::Cargo;
use self::composer::Composer;
use self::feed::{Change, Feed};
use self::gallery::Gallery;
use self::moments::Moment;
use self::reactions::Choosing;
use self::search::Search;
use self::typing::Typing;
use self::viewer::Viewer;
use self::way::Way;
use crate::faces::Faces;
use crate::guise::Layer;
use crate::household::{self, Household};
use crate::link::{Channel, Command, Group, Person, Question, Unread, Update, Voice};
use crate::look::{self, GAP, Look, dp};
use crate::motion::Moments;
use crate::room::{self, SoundPanel};
use crate::scene::{Landscape, Walker};
use crate::secret::Secret;
use crate::tune::{self, Tune};
use crate::words;

/// In a narrower window the panel lies over the messages.
const ROOMY: Rems = Rems(1080. / 15.);

/// The channels and the friends.
pub const SIDEBAR: f32 = 232.;

/// What may be to the right of the messages.
#[derive(Clone, Copy, PartialEq)]
pub enum Panel {
    Tune,
    Sound,
    Search,
    Household,
}

pub enum Event {
    /// The person wants to see this voice room.
    Room(ChannelId),
    /// And to be heard there.
    Enter(ChannelId),
    /// And the messages, whatever lies in their place.
    Talk,
}

/// What is beside the messages or over them, and not in this view.
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Around {
    pub room: Option<ChannelId>,
    pub side: Side,
    /// The screen of a friend is where the messages were.
    pub covered: bool,
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Side {
    #[default]
    None,
    Right,
    Top,
}

pub struct GroupScreen {
    commands: UnboundedSender<Command>,
    landscape: Entity<Landscape>,
    group: Group,
    voice: Option<Voice>,
    around: Around,
    /// `None` until the program has told.
    unread: Option<HashMap<ChannelId, Unread>>,
    faces: Entity<Faces>,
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
    way: Way,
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
    sound: Entity<SoundPanel>,
    /// Remembers what was found last.
    search: Option<Entity<Search>>,
    household: Entity<Household>,
    panel: Option<Panel>,
    /// The picture that friends will see next to the name.
    preparing: Option<Task<()>>,
    /// `None` where it cannot be changed.
    autostart: Option<bool>,
    focus: FocusHandle,
    _watching: Vec<Subscription>,
    #[cfg(test)]
    pub(crate) drawn: usize,
}

impl GroupScreen {
    pub fn new(
        group: Group,
        commands: UnboundedSender<Command>,
        faces: Entity<Faces>,
        landscape: Entity<Landscape>,
        sound: Entity<SoundPanel>,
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
        let household = {
            let (group, commands, faces) = (group.clone(), commands.clone(), faces.clone());
            cx.new(|cx| Household::new(group, commands, faces, cx))
        };
        let watching = vec![
            cx.observe_window_activation(window, |this, window, cx| this.look(window, cx)),
            cx.observe_in(&rows, window, |this, _, window, cx| {
                this.look(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(composer.field(), window, |this, _, event, window, cx| {
                this.typed(event, window, cx);
            }),
            cx.observe(&faces, |this, _, cx| {
                this.gather_the_caravan(cx);
                cx.notify();
            }),
            cx.subscribe_in(&sound, window, |this, _, event, window, cx| match event {
                room::SoundEvent::Close => this.close_panel(window, cx),
            }),
            cx.subscribe_in(
                &household,
                window,
                |this, _, event, window, cx| match event {
                    household::Event::Close => this.close_panel(window, cx),
                    household::Event::Invite => this.show_secret(Question::Invite, window, cx),
                },
            ),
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
            voice: None,
            around: Around::default(),
            unread: None,
            faces,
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
            way: Way::default(),
            lively: false,
            side: 0.,
            seen: None,
            secret: None,
            tune: None,
            sound,
            search: None,
            household,
            panel: None,
            preparing: None,
            autostart: None,
            focus: cx.focus_handle(),
            _watching: watching,
            #[cfg(test)]
            drawn: 0,
        };
        screen.gather_the_caravan(cx);
        if let Some(first) = first {
            screen.open(first, window, cx);
        }
        screen
    }

    pub fn give_room(&mut self, around: Around, window: &mut Window, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.around, around);
        if before == around {
            return;
        }
        if around.covered && !before.covered {
            self.close_viewer(window, cx);
            if self.panel.is_none() {
                // The field is not there, and the shortcuts have to work.
                window.focus(&self.focus, cx);
            }
        } else if before.covered && !around.covered && self.panel.is_none() {
            self.write(window, cx);
        }
        self.look(window, cx);
        cx.notify();
    }

    fn write(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_write() {
            // The field is not there, and the shortcuts have to work.
            window.focus(&self.focus, cx);
            return;
        }
        let field = self.composer.field();
        field.update(cx, |field, cx| field.focus(window, cx));
    }

    pub fn around(&self) -> Around {
        self.around
    }

    /// How much of the window the panel takes, if it has a place of its own.
    pub fn panel_width(&self, window: &Window) -> Rems {
        match self.panel.is_some() && self.is_roomy(window) {
            true => dp(tune::WIDTH) + GAP,
            false => Rems(0.),
        }
    }

    /// Whether the panel has a place of its own.
    fn is_roomy(&self, window: &Window) -> bool {
        let room = match self.around.side {
            Side::Right => dp(room::WIDTH) + GAP,
            _ => Rems(0.),
        };
        window.viewport_size().width > (ROOMY + room).to_pixels(window.rem_size())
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

    pub fn toggle(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        match self.panel == Some(panel) {
            true => self.close_panel(window, cx),
            false => self.open_panel(panel, window, cx),
        }
    }

    fn open_panel(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        self.close_viewer(window, cx);
        if self.panel.is_none() {
            self.moments.begin(Moment::PanelOpened, cx);
        }
        self.leave_panel(cx);
        self.panel = Some(panel);
        match panel {
            Panel::Sound => {
                self.sound.read(cx).begin();
                window.focus(&self.sound.focus_handle(cx), cx);
            }
            Panel::Household => {
                self.household
                    .update(cx, |household, cx| household.begin(cx));
                window.focus(&self.household.focus_handle(cx), cx);
            }
            Panel::Tune => {
                let tune = match self.tune.clone() {
                    Some(tune) => tune,
                    None => self.make_tune(window, cx),
                };
                tune.update(cx, |tune, cx| tune.follow(window, cx));
                window.focus(&tune.focus_handle(cx), cx);
            }
            Panel::Search => {
                let search = match self.search.clone() {
                    Some(search) => search,
                    None => self.make_search(window, cx),
                };
                self.search_here(cx);
                search.update(cx, |search, cx| {
                    search.focus(window, cx);
                    search.select(cx);
                });
            }
        }
        cx.notify();
    }

    fn make_tune(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Tune> {
        let faces = self.faces.clone();
        let tune = cx.new(|cx| Tune::new(faces, window, cx));
        cx.subscribe_in(&tune, window, |this, _, event, window, cx| match event {
            tune::Event::Close => this.close_panel(window, cx),
            tune::Event::Picture(picture) => this.send(Command::Picture(picture.clone())),
            tune::Event::Sets(sets) => this.send(Command::Sets(sets.clone())),
        })
        .detach();
        self.tune = Some(tune.clone());
        tune
    }

    fn show_me(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_panel(Panel::Tune, window, cx);
        if let Some(tune) = &self.tune {
            tune.update(cx, |tune, cx| tune.show(tune::Tab::Me, cx));
        }
    }

    /// Who this friend is and what may be done about them.
    fn show_friend(&mut self, friend: UserId, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel != Some(Panel::Household) {
            self.open_panel(Panel::Household, window, cx);
        }
        self.household
            .update(cx, |household, cx| household.look_at(Some(friend), cx));
    }

    fn leave_panel(&mut self, cx: &mut Context<Self>) {
        match self.panel.take() {
            Some(Panel::Sound) => self.sound.read(cx).stop_asking(),
            Some(Panel::Household) => self.household.update(cx, |household, cx| household.end(cx)),
            _ => {}
        }
    }

    fn close_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_panel(cx);
        match self.around.covered {
            true => window.focus(&self.focus, cx),
            false => self.write(window, cx),
        }
        cx.notify();
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }

    fn person(&self, id: UserId) -> Option<&Person> {
        self.group.person(id)
    }

    fn name_of(&self, id: UserId) -> SharedString {
        self.group.name_of(id)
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
        let faces = self.faces.read(cx);
        let walkers = online.iter().map(|person| Walker {
            id: person.id,
            rug: faces.guise(person.id).own(),
        });
        let walkers = walkers.collect();
        self.landscape
            .update(cx, |landscape, cx| landscape.walk(walkers, cx));
    }

    // ---------- news ----------

    pub fn regroup(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        self.household
            .update(cx, |household, cx| household.show_group(group.clone(), cx));
        let (wrote, at) = (self.may_write(), self.open_channel());
        self.group = group;
        if wrote != self.may_write() && self.panel.is_none() && !self.around.covered {
            self.write(window, cx);
        }
        self.gather_the_caravan(cx);
        if self.current().is_none() {
            self.go_beside(at.map_or(0, |(_, at)| at), window, cx);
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
        if let Update::Message {
            channel, message, ..
        } = &update
        {
            self.refresh_found(*channel, message, cx);
        }
        self.household
            .update(cx, |household, cx| household.hear(&update, window, cx));
        match update {
            Update::Unread(unread) => self.count(unread, cx),
            Update::Stale => self.reload(cx),
            Update::Page {
                channel,
                messages,
                whole,
                part,
            } if Some(channel) == self.channel => {
                if !self.feed.loaded && self.side != 0. {
                    self.moments.begin(Moment::Turned, cx);
                }
                self.turn_page(messages, whole, part, cx);
                self.look(window, cx);
            }
            Update::Found {
                words,
                channel,
                messages,
                more,
                first,
            } => self.found((words, channel), &messages, more, first, cx),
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
            Update::Voice(voice) => self.voice = Some(voice),
            Update::Typing(who) => self.hear_typing(who, cx),
            Update::Autostart(on) => self.autostart = Some(on),
            Update::Show(channel) if Some(channel) == self.channel => {
                self.close_viewer(window, cx);
                self.go_to_the_news(cx);
            }
            Update::Show(channel) => self.visit(channel, window, cx),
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
                Change::After(added) => {
                    let end = rows.item_count();
                    let mut top = rows.logical_scroll_top();
                    if top.item_ix >= end {
                        // The list would follow its new end, and the person
                        // has not read what is above it.
                        top = ListOffset {
                            item_ix: end.saturating_sub(1),
                            offset_in_item: px(0.),
                        };
                    }
                    rows.append(added, cx);
                    if added > 0 {
                        rows.scroll_to_offset(top, cx);
                    }
                    return;
                }
                Change::All => return rows.reset(all, cx),
            };
            if changed < rows.item_count() {
                rows.remeasure_items(changed..changed + 1, cx);
            }
        });
    }

    // ---------- channels ----------

    /// The person wants to see it.
    fn visit(&mut self, channel: ChannelId, window: &mut Window, cx: &mut Context<Self>) {
        self.open(channel, window, cx);
        cx.emit(Event::Talk);
    }

    fn open(&mut self, channel: ChannelId, window: &mut Window, cx: &mut Context<Self>) {
        if self.channel != Some(channel) {
            let end = Command::Load { channel, count: 0 };
            self.turn(channel, end, window, cx);
        }
    }

    /// `page` is what the person wants to see there first.
    fn turn(
        &mut self,
        channel: ChannelId,
        page: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stop_going();
        self.close_viewer(window, cx);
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
        self.send(page);
        self.search_here(cx);
        self.bring_draft(window, cx);
        self.look(window, cx);
        cx.notify();
    }

    /// Tells what the person sees, so that it counts as read.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at_the_end = self.feed.has_end() && !self.rows.read(cx).is_scrolled_up();
        let sees = at_the_end && window.is_window_active() && !self.around.covered;
        let seen = self.channel.filter(|_| sees);
        if self.seen != seen {
            self.seen = seen;
            self.send(Command::Look(seen));
            cx.notify();
        }
    }
}

impl EventEmitter<Event> for GroupScreen {}

impl GroupScreen {
    /// Where faces are seen now. The large picture lies over all of them.
    pub fn finery(&self) -> Vec<Layer> {
        match (&self.viewer, self.panel) {
            (Some(_), _) => vec![],
            (None, Some(Panel::Tune | Panel::Household)) => vec![Layer::Group, Layer::Panel],
            (None, _) => vec![Layer::Group],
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
        let lives = self.viewer.is_none();
        self.faces.read(cx).finery().begin(Layer::Group, lives);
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
                if let Some(channel) = this.channel.filter(|_| this.may_write()) {
                    this.attach_files(channel, files.paths().to_vec(), window, cx);
                }
            }))
            .child(self.header(cx))
            .child(self.messages(cx))
            .child(self.aside(cx))
            .child(self.below(cx))
            .when(self.may_write(), |chat| {
                chat.child(enclose::drop_here(self.faces.read(cx).finery(), cx))
            });
        let panel = self.panel.and_then(|panel| match panel {
            Panel::Tune => self.tune.clone().map(AnyView::from),
            Panel::Sound => Some(AnyView::from(self.sound.clone())),
            Panel::Search => self.search.clone().map(AnyView::from),
            Panel::Household => Some(AnyView::from(self.household.clone())),
        });
        let panel = panel.map(|content| {
            let panel = div()
                .id("panel")
                .test_support()
                .h_full()
                .w(dp(tune::WIDTH))
                .flex_none();
            // The cursor in the field blinks, and the pictures in the panel
            // need not be drawn anew for that.
            let content = div()
                .size_full()
                .child(content.cached(StyleRefinement::default().size_full()));
            let content = self.panel_opening(content, cx);
            match self.is_roomy(window) {
                true => panel.child(content),
                false => panel
                    .child(self.faces.read(cx).finery().cover(Layer::Group))
                    .child(content)
                    // Clicks would go through it to the messages.
                    .occlude()
                    .absolute()
                    .right_0()
                    .top_0()
                    .bottom_0()
                    .rounded_t(round)
                    .shadow(vec![look::shade(cx)]),
            }
        });
        let desk = h_flex()
            .relative()
            .flex_1()
            .min_w_0()
            .items_stretch()
            .gap(GAP)
            // The panel comes from under the room.
            .when(self.around.side == Side::Right, |desk| {
                desk.overflow_hidden().mr(dp(room::WIDTH) + GAP)
            })
            .when(self.around.side == Side::Top, |desk| {
                desk.mt(dp(room::STRIP) + GAP)
            })
            .child(match self.around.covered {
                true => div().flex_1().into_any_element(),
                false => chat.into_any_element(),
            })
            .children(panel);
        h_flex()
            .relative()
            // Otherwise every click beside the field would take the cursor out
            // of it.
            .when(self.around.covered || !self.may_write(), |all| {
                all.track_focus(&self.focus)
            })
            .on_action(
                cx.listener(|this, _: &Escape, window, cx| match this.panel {
                    Some(_) => this.close_panel(window, cx),
                    None => cx.propagate(),
                }),
            )
            .on_action(cx.listener(|this, _: &input::Search, window, cx| {
                this.open_panel(Panel::Search, window, cx);
            }))
            .size_full()
            .items_stretch()
            .gap(GAP)
            .px(GAP)
            .child(self.sidebar(window, cx).w(dp(SIDEBAR)).flex_none())
            .child(desk)
            .children(self.viewer(window, cx))
    }
}

/// A stable name for an element that shows something with a hash.
pub fn id(kind: &'static str, hash: &[u8; 32]) -> ElementId {
    let mut start = [0; 8];
    start.copy_from_slice(&hash[..8]);
    (kind, u64::from_be_bytes(start)).into()
}
