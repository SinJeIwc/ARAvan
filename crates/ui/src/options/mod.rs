//! The settings, all in one place. The tabs stand where the channels were, and
//! what is behind them lies where the messages were. A new tab needs a name in
//! [`Tab`] and a [`Page`](page::Page).

mod about;
mod computers;
mod friends;
mod look;
mod me;
mod oath;
mod page;
pub mod parts;
mod roles;
mod sound;
mod space;
mod unsaved;
mod ways;

use std::path::PathBuf;
use std::rc::Rc;

use aravan_protocol::{Right, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, EventEmitter, FontWeight, Point, Rems, ScrollHandle,
    SpringConfig, Subscription, Window, div,
};
use tokio::sync::mpsc::UnboundedSender;

use self::about::AboutPage;
use self::computers::ComputersPage;
use self::friends::FriendsPage;
use self::look::LookPage;
use self::me::MePage;
use self::page::Leaf;
use self::roles::RolesPage;
use self::sound::SoundPage;
use self::space::SpacePage;
use self::unsaved::{ROOM, Unsaved};
use self::ways::WaysPage;
use crate::controls::Choice;
use crate::faces::Faces;
use crate::guise::Layer;
use crate::link::{Command, Group, Update};
use crate::look::dp;
use crate::motion::{Moments, sprung};
use crate::rows::caption;
use crate::words::options as say;

/// Longer lines are hard to read.
const WIDEST: f32 = 760.;
const TURN: SpringConfig = SpringConfig::new(230., 26., 1.);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Me,
    Computers,
    Look,
    Sound,
    Space,
    Friends,
    Roles,
    Ways,
    About,
}

impl Tab {
    /// As they stand in the list.
    const ALL: [Tab; 9] = [
        Tab::Me,
        Tab::Computers,
        Tab::Look,
        Tab::Sound,
        Tab::Space,
        Tab::Friends,
        Tab::Roles,
        Tab::Ways,
        Tab::About,
    ];

    /// Whether it is there for somebody who has these rights.
    fn is_for(self, group: &Group) -> bool {
        self != Tab::Roles || group.may(Right::Judge)
    }

    fn id(self) -> &'static str {
        match self {
            Tab::Me => "me-tab",
            Tab::Computers => "computers-tab",
            Tab::Look => "look-tab",
            Tab::Sound => "sound-tab",
            Tab::Space => "space-tab",
            Tab::Friends => "friends-tab",
            Tab::Roles => "roles-tab",
            Tab::Ways => "ways-tab",
            Tab::About => "about-tab",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Tab::Me => IconName::UserRound,
            Tab::Computers => IconName::Laptop,
            Tab::Look => IconName::Palette,
            Tab::Sound => IconName::AudioLines,
            Tab::Space => IconName::HardDrive,
            Tab::Friends => IconName::UsersRound,
            Tab::Roles => IconName::BadgeCheck,
            Tab::Ways => IconName::Waypoints,
            Tab::About => IconName::Info,
        }
    }

    /// What stands over it in the list, and how high that is.
    fn above(self, cx: &App) -> Option<(f32, AnyElement)> {
        let words = match self {
            Tab::Me => say::YOU,
            Tab::Look => say::PROGRAM,
            Tab::Friends => say::GROUP,
            Tab::About => return Some((12., div().into_any_element())),
            _ => return None,
        };
        Some((42., caption(words, cx).into_any_element()))
    }
}

fn tabs(group: &Group) -> Vec<Tab> {
    let all = Tab::ALL.into_iter();
    all.filter(|tab| tab.is_for(group)).collect()
}

pub enum Event {
    /// The person wants a link for a friend.
    Invite,
}

#[derive(PartialEq, Eq, Hash)]
enum Moment {
    Turned,
    /// The bar that saves is there.
    Changed,
}

pub struct Options {
    pages: Vec<(Tab, Box<dyn Leaf>)>,
    me: Entity<MePage>,
    friends: Entity<FriendsPage>,
    faces: Entity<Faces>,
    /// Those that the person may open.
    tabs: Vec<Tab>,
    is_open: bool,
    /// The same one is there next time.
    tab: Tab,
    moments: Moments<Moment>,
    /// Whether there was something to save when it was drawn.
    is_changed: bool,
    /// Where the tab is from the one before it: 1 is below, and -1 is above.
    side: f32,
    scroll: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl EventEmitter<Event> for Options {}

impl Options {
    /// `level` is how loud the person is while they are in a voice room.
    pub fn new(
        group: Group,
        commands: UnboundedSender<Command>,
        faces: Entity<Faces>,
        level: Entity<Option<f32>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Options {
        let scroll = ScrollHandle::new();
        let friends = {
            let (group, commands, faces) = (group.clone(), commands.clone(), faces.clone());
            cx.new(|_| FriendsPage::new(group, commands, faces))
        };
        let me = cx.new(|cx| MePage::new(faces.clone(), scroll.clone(), window, cx));
        let computers = cx.new(|_| ComputersPage::new(group.clone(), commands.clone()));
        let look = cx.new(|cx| LookPage::new(commands.clone(), window, cx));
        let sound = cx.new(|cx| SoundPage::new(commands.clone(), level, window, cx));
        let space = cx.new(|_| SpacePage::new(commands.clone()));
        let roles = {
            let (group, commands, faces) = (group.clone(), commands.clone(), faces.clone());
            cx.new(|cx| RolesPage::new(group, commands, faces, window, cx))
        };
        let tabs = tabs(&group);
        let ways = cx.new(|_| WaysPage::new(group, commands.clone(), faces.clone()));
        let about = cx.new(|_| AboutPage::new(commands));
        let pages = Tab::ALL.map(|tab| -> (Tab, Box<dyn Leaf>) {
            let page: Box<dyn Leaf> = match tab {
                Tab::Me => Box::new(me.clone()),
                Tab::Computers => Box::new(computers.clone()),
                Tab::Look => Box::new(look.clone()),
                Tab::Sound => Box::new(sound.clone()),
                Tab::Space => Box::new(space.clone()),
                Tab::Friends => Box::new(friends.clone()),
                Tab::Roles => Box::new(roles.clone()),
                Tab::Ways => Box::new(ways.clone()),
                Tab::About => Box::new(about.clone()),
            };
            (tab, page)
        });
        let watching = vec![
            cx.observe(&faces, |_, _, cx| cx.notify()),
            cx.subscribe(&friends, |_, _, event: &friends::Event, cx| match event {
                friends::Event::Invite => cx.emit(Event::Invite),
            }),
        ];
        Options {
            pages: pages.into(),
            me,
            friends,
            faces,
            tabs,
            is_open: false,
            tab: Tab::Me,
            moments: Moments::default(),
            is_changed: false,
            side: 0.,
            scroll,
            _watching: watching,
        }
    }

    fn page(&self) -> &dyn Leaf {
        let mut pages = self.pages.iter();
        let page = pages.find(|(tab, _)| *tab == self.tab);
        &*page.expect("every tab has a page").1
    }

    /// The one before the eyes.
    pub fn shown(&self) -> Option<Tab> {
        self.is_open.then_some(self.tab)
    }

    /// `None` is the one that was there last.
    pub fn show(&mut self, tab: Option<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        let tab = tab.unwrap_or(self.tab);
        if self.shown() == Some(tab) {
            return;
        }
        if self.is_open {
            self.page().end(cx);
        }
        let place = |tab| Tab::ALL.iter().position(|own| *own == tab);
        self.side = match self.is_open && place(tab) < place(self.tab) {
            true => -1.,
            false => 1.,
        };
        self.moments.begin(Moment::Turned, cx);
        (self.is_open, self.tab) = (true, tab);
        self.scroll.set_offset(Point::default());
        self.page().begin(window, cx);
        cx.notify();
    }

    /// What would be lost, if the person has changed something here.
    pub fn unsaved(&self, cx: &App) -> Option<Unsaved> {
        self.page().unsaved(cx).filter(|_| self.is_open)
    }

    /// Does it right now, or when the person has decided what to do with what
    /// is not saved. They may as well stay.
    pub fn leave<V: 'static>(
        options: &Entity<Options>,
        view: &mut V,
        then: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
        window: &mut Window,
        cx: &mut Context<V>,
    ) {
        if options.read(cx).unsaved(cx).is_none() {
            return then(view, window, cx);
        }
        let view = cx.weak_entity();
        let then = move |window: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |view, cx| then(view, window, cx));
        };
        unsaved::ask(options.clone(), Rc::new(then), window, cx);
    }

    /// The person will look like that if they save it.
    pub fn try_picture(&self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.me
            .update(cx, |me, cx| me.take_picture(file, window, cx));
    }

    /// More about this one, on the tab of the friends.
    pub fn show_friend(&self, friend: UserId, cx: &mut Context<Self>) {
        self.friends
            .update(cx, |friends, cx| friends.look_at(Some(friend), cx));
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.is_open {
            self.is_open = false;
            self.page().end(cx);
            cx.notify();
        }
    }

    /// Whatever key is pressed now does nothing in the window.
    pub fn keeps_keys(&self, cx: &App) -> bool {
        self.is_open && self.page().keeps_keys(cx)
    }

    pub fn regroup(&mut self, group: &Group, window: &mut Window, cx: &mut Context<Self>) {
        for (_, page) in &self.pages {
            page.regroup(group, cx);
        }
        self.tabs = tabs(group);
        if !self.tabs.contains(&self.tab) {
            match self.is_open {
                true => self.show(Some(Tab::Friends), window, cx),
                false => self.tab = Tab::Friends,
            }
        }
        cx.notify();
    }

    pub fn hear(&self, update: &Update, window: &mut Window, cx: &mut Context<Self>) {
        for (_, page) in &self.pages {
            page.hear(update, window, cx);
        }
    }

    /// The tabs one under another, for the landscape. `turn` opens one of them.
    pub fn list(
        options: &Entity<Options>,
        turn: impl Fn(Tab, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let Options { tab, tabs, .. } = options.read(cx);
        let (chosen, tabs) = (*tab, tabs.clone());
        let rows = tabs.iter().map(|tab| (tab.icon(), tab.above(cx)));
        let rows: Vec<_> = rows.collect();
        let tabs = Choice::new("tab", say::TITLE, chosen, tabs, say::tab, turn);
        tabs.list(rows, window, cx)
    }

    fn head(&self, cx: &App) -> impl IntoElement + use<> {
        let name = say::tab(self.tab);
        v_flex()
            .id("tab-title")
            .test_support()
            .aria_label(name)
            .child(
                div()
                    .text_size(dp(28.))
                    .line_height(dp(36.))
                    .font_weight(FontWeight::BOLD)
                    .child(name),
            )
            .child(
                div()
                    .line_height(dp(22.))
                    .text_color(cx.theme().muted_foreground)
                    .child(self.page().lead(cx)),
            )
    }
}

/// How far what is on the sheet stays from its edges.
fn margin(window: &Window) -> Rems {
    let width = window.viewport_size().width / dp(1.).to_pixels(window.rem_size());
    dp((18. + (width - 720.) * 30. / 460.).clamp(18., 48.))
}

impl Render for Options {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.faces.read(cx).finery().begin(Layer::Panel, true);
        let unsaved = self.unsaved(cx);
        if unsaved.is_some() && !self.is_changed {
            self.moments.begin(Moment::Changed, cx);
        }
        self.is_changed = unsaved.is_some();
        self.moments.go_on(window, cx);
        let since = |what| self.moments.since(&what, cx);
        let way = |seconds: Option<f32>| seconds.map_or(1., |seconds| sprung(TURN, seconds));
        let aside = 1. - way(since(Moment::Turned));
        let up = way(since(Moment::Changed));
        let bar = unsaved.map(|unsaved| unsaved::bar(unsaved, up, cx));
        let room = if bar.is_some() { ROOM } else { 0. };
        let content = v_flex()
            .relative()
            .top(dp(26. * self.side * aside))
            .opacity((1. - aside).clamp(0., 1.))
            .w_full()
            .max_w(dp(WIDEST))
            .min_h_full()
            .child(self.head(cx))
            .child(self.page().view());
        let theme = cx.theme();
        div()
            .id("options")
            .test_support()
            .relative()
            .size_full()
            .rounded_t(theme.radius_lg)
            .overflow_hidden()
            // Round corners are painted over with this colour, so nothing may
            // shine through.
            .bg(theme.background)
            .child(
                div()
                    .id(self.tab.id())
                    .test_support()
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(margin(window))
                    .pt(dp(26.))
                    .pb(dp(36. + room))
                    .child(content),
            )
            .vertical_scrollbar(&self.scroll)
            .children(bar)
    }
}
