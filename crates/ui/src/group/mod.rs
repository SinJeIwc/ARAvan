//! The group: channels and friends on the left, messages on the right.

mod barred;
mod bot;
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
mod mosaic;
mod news;
mod reactions;
mod search;
mod sidebar;
mod text;
pub mod title;
mod typing;
mod viewer;
mod voice;
mod way;

use std::collections::HashMap;
use std::path::PathBuf;

use aravan_protocol::{ChannelId, EventId, Right, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::h_flex;
use gpui_kit::component::input::{self, Escape};
use gpui_kit::component::message_scroller::MessageScrollerState;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, EventEmitter, ExternalPaths, FocusHandle,
    KeyDownEvent, ListAlignment, Rems, SharedString, StyleRefinement, Subscription, Window, div,
    px,
};
use tokio::sync::mpsc::UnboundedSender;

use self::bot::Note;
use self::cargo::Cargo;
use self::composer::Composer;
pub use self::enclose::drop_here;
use self::feed::Feed;
pub use self::feed::local;

use self::moments::Moment;
use self::reactions::Choosing;
use self::search::Search;
use self::typing::Typing;
use self::viewer::Viewer;
use self::way::Way;
use crate::faces::Faces;
use crate::guise::Layer;
use crate::link::{Channel, Command, File, Group, Person, Unread, Voice};
use crate::look::{self, GAP, Look, dp};
use crate::motion::Moments;
use crate::options::{self, Options, Tab};
use crate::pictures::Pictures;
use crate::room;
use crate::scene::{Hour, Landscape, Place, Walker};
use crate::secret::Secret;
use crate::stories::{self, Stories};

/// The panel to the right of the messages, where one searches.
const PANEL: f32 = 348.;
/// In a narrower window it lies over the messages.
const ROOMY: Rems = Rems(1080. / 15.);

/// The channels and the friends.
pub const SIDEBAR: f32 = 232.;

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

/// What is outside the window.
pub struct Spot {
    pub place: Place,
    /// `None` is as the person has it.
    pub hour: Option<Hour>,
    /// Where it is on the way: the stories, the channels and the rooms go one
    /// after another.
    pub at: (usize, usize),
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
    /// The room that the person has turned to since they looked at a channel.
    in_room: Option<ChannelId>,
    feed: Feed,
    rows: Entity<MessageScrollerState>,
    composer: Composer,
    moments: Moments<Moment>,
    cargo: Cargo,
    pictures: Entity<Pictures>,
    viewer: Option<Viewer>,
    /// The picture that was pressed last with the right button, and its
    /// message.
    pointed: Option<(EventId, File)>,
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
    /// While they are open, there are no channels and no messages.
    options: Entity<Options>,
    /// While they are open, there are no messages.
    stories: Entity<Stories>,
    /// What the bot has been asked and what it said. Nothing of it is kept:
    /// it goes away with the window.
    note: Option<Note>,
    /// Remembers what was found last.
    search: Option<Entity<Search>>,
    /// The panel is there.
    searches: bool,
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
        let options = {
            let (group, commands, faces) = (group.clone(), commands.clone(), faces.clone());
            cx.new(|cx| Options::new(group, commands, faces, window, cx))
        };
        let stories = {
            let (group, commands, faces) = (group.clone(), commands.clone(), faces.clone());
            cx.new(|cx| Stories::new(commands, group, landscape.clone(), faces, cx))
        };
        let pictures = cx.new(|_| Pictures::new(commands.clone()));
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
            cx.observe(&options, |_, _, cx| cx.notify()),
            cx.observe(&stories, |_, _, cx| cx.notify()),
            cx.observe(&pictures, |_, _, cx| cx.notify()),
            cx.subscribe_in(&options, window, |this, _, event, window, cx| match event {
                options::Event::Invite => this.invite(window, cx),
            }),
            cx.subscribe_in(&stories, window, |this, _, event, window, cx| match event {
                stories::Event::View(photo) => this.view_photo(*photo, window, cx),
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
            voice: None,
            around: Around::default(),
            unread: None,
            faces,
            channel: None,
            in_room: None,
            feed: Feed::default(),
            rows,
            composer,
            moments: Moments::default(),
            cargo: Cargo::default(),
            pictures,
            viewer: None,
            pointed: None,
            choosing: None,
            typing: Typing::default(),
            way: Way::default(),
            lively: false,
            side: 0.,
            seen: None,
            secret: None,
            options,
            stories,
            note: None,
            search: None,
            searches: false,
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
            self.options.update(cx, |options, cx| options.close(cx));
            if !self.searches {
                // The field is not there, and the shortcuts have to work.
                window.focus(&self.focus, cx);
            }
        } else if before.covered && !around.covered && !self.searches {
            self.write(window, cx);
        }
        self.look(window, cx);
        cx.notify();
    }

    /// Whether what is written in the channel is in the middle of the window.
    fn is_talking(&self, cx: &App) -> bool {
        !self.around.covered && !self.is_tuned(cx) && self.stories.read(cx).shown().is_none()
    }

    fn write(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_write() || !self.is_talking(cx) {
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
        match self.searches && self.is_roomy(window) {
            true => dp(PANEL) + GAP,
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

    /// What the group is called, for the bar over the window.
    pub fn title(&self, cx: &App) -> AnyElement {
        title::title(&self.group, &self.commands, cx)
    }

    pub fn outside(&self, cx: &App) -> Option<Spot> {
        let in_room = self.in_room.filter(|_| self.in_room == self.around.room);
        let mut rooms = self.group.rooms.iter().enumerate();
        if let Some((at, room)) = rooms.find(|(_, room)| Some(room.id) == in_room) {
            return Some(Spot {
                place: Place::of(&room.id, room.look),
                hour: None,
                at: (2, at),
            });
        }
        let stories = self.stories.read(cx);
        if stories.shown().is_some() {
            let (place, hour, at) = stories.spot();
            return Some(Spot {
                place,
                hour,
                at: (0, at),
            });
        }
        let (id, at) = self.open_channel()?;
        Some(Spot {
            place: Place::of(&id, self.group.channels[at].look),
            hour: None,
            at: (1, at),
        })
    }

    /// The open channel and which one it is from the top.
    pub fn open_channel(&self) -> Option<(ChannelId, usize)> {
        let id = self.channel?;
        let all = &self.group.channels;
        let at = all.iter().position(|channel| channel.id == id)?;
        Some((id, at))
    }

    pub fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.searches {
            true => self.close_search(window, cx),
            false => self.open_search(window, cx),
        }
    }

    fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_tuned(cx) {
            return self.leave_options(Self::open_search, window, cx);
        }
        // Only messages can be found.
        self.close_stories(cx);
        self.close_viewer(window, cx);
        if !self.searches {
            self.moments.begin(Moment::PanelOpened, cx);
        }
        self.searches = true;
        let search = match self.search.clone() {
            Some(search) => search,
            None => self.make_search(window, cx),
        };
        self.search_here(cx);
        search.update(cx, |search, cx| {
            search.focus(window, cx);
            search.select(cx);
        });
        cx.notify();
    }

    fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.searches = false;
        self.write(window, cx);
        cx.notify();
    }

    // ---------- stories ----------

    /// The person wants to see them.
    fn open_stories(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_tuned(cx) {
            return self.leave_options(Self::open_stories, window, cx);
        }
        self.close_viewer(window, cx);
        self.come_back(cx);
        self.searches = false;
        self.stories.update(cx, Stories::open);
        self.write(window, cx);
        self.look(window, cx);
        cx.emit(Event::Talk);
        cx.notify();
    }

    pub(super) fn show_story(
        &mut self,
        story: EventId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.stories.read(cx).has(Some(story)) {
            return;
        }
        self.open_stories(window, cx);
        self.stories
            .update(cx, |stories, cx| stories.open_event(Some(story), cx));
    }

    fn close_stories(&self, cx: &mut Context<Self>) {
        if self.stories.read(cx).shown().is_some() {
            self.stories.update(cx, Stories::close);
        }
    }

    // ---------- settings ----------

    fn is_tuned(&self, cx: &App) -> bool {
        self.options.read(cx).shown().is_some()
    }

    /// Opens or closes them. Without a tab it is the one that was there last.
    pub fn toggle_options(
        &mut self,
        tab: Option<Tab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.options.read(cx).shown();
        match (shown, tab) {
            (None, None) => self.show_options(None, window, cx),
            (Some(shown), Some(tab)) if shown != tab => self.open_options(tab, window, cx),
            (None, Some(tab)) => self.open_options(tab, window, cx),
            (Some(_), _) => self.close_options(window, cx),
        }
    }

    fn open_options(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.options.read(cx).shown() != Some(tab) {
            let open = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.show_options(Some(tab), window, cx);
            };
            Options::leave(&self.options.clone(), self, open, window, cx);
        }
    }

    fn show_options(&mut self, tab: Option<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_viewer(window, cx);
        self.searches = false;
        self.options
            .update(cx, |options, cx| options.show(tab, window, cx));
        // The field is not there, and the shortcuts have to work.
        window.focus(&self.focus, cx);
        self.look(window, cx);
        cx.emit(Event::Talk);
        cx.notify();
    }

    fn close_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_options(|_, _, _| (), window, cx);
    }

    /// Closes them, and then does what the person wanted, unless they stay to
    /// save something.
    fn leave_options(
        &mut self,
        then: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let close = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.options.update(cx, |options, cx| options.close(cx));
            this.write(window, cx);
            this.look(window, cx);
            cx.notify();
            then(this, window, cx);
        };
        Options::leave(&self.options.clone(), self, close, window, cx);
    }

    /// Who this friend is and what may be done about them.
    fn show_friend(&mut self, friend: UserId, window: &mut Window, cx: &mut Context<Self>) {
        self.open_options(Tab::Friends, window, cx);
        self.options
            .update(cx, |options, cx| options.show_friend(friend, cx));
    }

    /// A file that was dropped on the person's own name.
    fn try_picture(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_options(Tab::Me, window, cx);
        self.options
            .update(cx, |options, cx| options.try_picture(file, window, cx));
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match (self.searches, self.is_tuned(cx)) {
            (true, _) => self.close_search(window, cx),
            (_, true) => self.close_options(window, cx),
            _ if self.has_stories(cx) => {
                let is_heard = { &self.stories }.update(cx, |it, cx| it.press("escape", cx));
                if !is_heard {
                    cx.propagate();
                }
            }
            // Before the field gives up replying: the note is on top of it.
            _ if self.has_note() => self.forget_the_bot(cx),
            _ => cx.propagate(),
        }
    }

    /// Whether they are before the eyes.
    fn has_stories(&self, cx: &App) -> bool {
        let is_covered = self.is_tuned(cx) || self.around.covered || self.viewer.is_some();
        !is_covered && self.stories.read(cx).shown().is_some()
    }

    fn press_in_stories(
        &self,
        event: &KeyDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let press = &event.keystroke;
        // A button that has the focus is pressed by this key itself.
        let is_taken = press.key == "enter" && !self.focus.is_focused(window);
        if press.modifiers.modified() || is_taken || !self.has_stories(cx) {
            return false;
        }
        { &self.stories }.update(cx, |stories, cx| stories.press(&press.key, cx))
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

    /// Whoever is not heard by the others cannot do anything at all.
    fn may(&self, right: Right) -> bool {
        self.may_write() && self.group.may(right)
    }

    fn current(&self) -> Option<&Channel> {
        let id = self.channel?;
        self.group.channels.iter().find(|channel| channel.id == id)
    }

    fn is_muted(&self, id: ChannelId, cx: &App) -> bool {
        let stories = self.stories.read(cx);
        if stories.is_here(id) {
            return stories.album().is_some_and(|album| album.muted);
        }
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

    // ---------- channels ----------

    /// The person wants to see it.
    fn visit(&mut self, channel: ChannelId, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_tuned(cx) {
            let visit = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.visit(channel, window, cx);
            };
            return self.leave_options(visit, window, cx);
        }
        if self.stories.read(cx).is_here(channel) {
            return self.open_stories(window, cx);
        }
        self.come_back(cx);
        if self.stories.read(cx).shown().is_some() {
            self.close_stories(cx);
            self.write(window, cx);
            self.look(window, cx);
        }
        self.open(channel, window, cx);
        cx.emit(Event::Talk);
    }

    /// From a room to the messages.
    fn come_back(&mut self, cx: &mut Context<Self>) {
        if self.in_room.take().is_some() {
            cx.notify();
        }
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
        self.come_back(cx);
        self.close_stories(cx);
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
        let seen = match self.stories.read(cx).shown() {
            Some(album) => Some(album),
            None => self.channel.filter(|_| at_the_end),
        };
        let is_there = !self.around.covered && !self.is_tuned(cx);
        let seen = seen.filter(|_| is_there && window.is_window_active());
        if self.seen != seen {
            self.seen = seen;
            self.send(Command::Look(seen));
            cx.notify();
        }
    }
}

impl EventEmitter<Event> for GroupScreen {}

impl GroupScreen {
    /// Whether a picture is over the whole window.
    pub fn is_viewing(&self) -> bool {
        self.viewer.is_some()
    }

    /// Where faces are seen now. The large picture lies over all of them.
    pub fn finery(&self, cx: &App) -> Vec<Layer> {
        match (&self.viewer, self.is_tuned(cx)) {
            (Some(_), _) => vec![],
            (None, true) => vec![Layer::Group, Layer::Panel],
            (None, false) => vec![Layer::Group],
        }
    }

    /// The open channel: what is written there and the field to write.
    fn chat(&mut self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .id("chat")
            .test_support()
            .size_full()
            .rounded_t(cx.theme().radius_lg)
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
                let sign = (IconName::Paperclip, crate::words::files::DROP);
                let finery = self.faces.read(cx).finery();
                chat.child(enclose::drop_here("chat", sign, finery, cx))
            })
            .into_any_element()
    }

    /// What is in the middle of the window, if the screen of a friend is not.
    fn sheet(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.around.covered {
            return None;
        }
        // The cursor in a field blinks, and the rest need not be drawn anew for
        // that.
        let whole = StyleRefinement::default().size_full();
        Some(match self.is_tuned(cx) {
            true => self.options.clone().cached(whole).into_any_element(),
            false if self.stories.read(cx).shown().is_some() => {
                self.stories.clone().cached(whole).into_any_element()
            }
            false => self.chat(cx),
        })
    }

    fn panel(&self, window: &Window, cx: &App) -> Option<AnyElement> {
        let search = self.search.clone().filter(|_| self.searches)?;
        let panel = div()
            .id("panel")
            .test_support()
            .h_full()
            .w(dp(PANEL))
            .flex_none();
        let whole = StyleRefinement::default().size_full();
        let content = div().size_full().child(search.cached(whole));
        let content = self.panel_opening(content, cx);
        let panel = match self.is_roomy(window) {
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
                .rounded_t(cx.theme().radius_lg)
                .shadow(vec![look::shade(cx)]),
        };
        Some(panel.into_any_element())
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
        self.pictures.update(cx, |all, _| all.begin_frame(window));
        self.lively = false;
        self.load_older(cx);
        let sheet = self.sheet(cx);
        let has_field = self.may_write() && self.is_talking(cx);
        let keeps_keys = self.options.read(cx).keeps_keys(cx);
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
            .child(div().flex_1().min_w_0().children(sheet))
            .children(self.panel(window, cx));
        h_flex()
            .relative()
            // Otherwise every click beside the field would take the cursor out
            // of it.
            .when(!has_field, |all| all.track_focus(&self.focus))
            .when(keeps_keys, |all| {
                all.capture_key_down(|_, _, cx| cx.stop_propagation())
                    .capture_key_up(|_, _, cx| cx.stop_propagation())
            })
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.escape(window, cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.escape(window, cx);
                } else if this.press_in_stories(event, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &input::Search, window, cx| {
                this.open_search(window, cx);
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
pub(crate) fn id(kind: &'static str, hash: &[u8; 32]) -> ElementId {
    let mut start = [0; 8];
    start.copy_from_slice(&hash[..8]);
    (kind, u64::from_be_bytes(start)).into()
}
