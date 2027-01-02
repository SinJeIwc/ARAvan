//! The root of the window: decides which screen to show and passes news to it.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::apply_system_reduce_motion;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, TitleBar, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Context, Entity, Focusable as _, Rems, SharedString,
    StyleRefinement, Subscription, Task, Window, WindowBounds, WindowOptions, div, px, size,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::faces::{self, Faces};
use crate::group::{self, Around, GroupScreen, Side, Spot};
use crate::guise::Layer;
use crate::link::{Command, Film, Group, Link, News, Update};
use crate::look::{self, BAR, GAP, dp};
use crate::news::{self, Version};
use crate::options::Tab;
use crate::paper::{Done, Paper};
use crate::room::{self, RoomView, Size, Stage, StageEvent};
use crate::scene::{Badge, Hour, Landscape, Picture, Place, look_out};
use crate::strip::{self, Strip, strip_options};
use crate::welcome::Welcome;
use crate::words;

/// How often to look at the clock on the wall.
const MINUTE: Duration = Duration::from_secs(60);

pub fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(1180.), px(760.)), cx)),
        window_min_size: Some(size(px(720.), px(480.))),
        // By this name Linux finds the icon, see pack/linux/aravan.desktop.
        app_id: Some("aravan".into()),
        ..TitleBar::window_options()
    }
}

/// Where the road begins, before there is any channel.
const START: Place = Place::Dunes;

pub struct AppWindow {
    commands: UnboundedSender<Command>,
    faces: Entity<Faces>,
    screen: Screen,
    /// The person still has to write down their 24 words.
    paper: Option<Entity<Paper>>,
    landscape: Entity<Landscape>,
    /// Beside the messages or over them, when it is open.
    room: Entity<RoomView>,
    /// The camels over a game, while the person sits in a room and works
    /// somewhere else. `None` when there is nothing to show them over.
    strip: Option<(AnyWindowHandle, Entity<Strip>)>,
    /// A window takes a moment to open, and meanwhile nobody may ask for a
    /// second one.
    opening: Option<Task<()>>,
    /// The room this computer sits in, as the strip needs to know it.
    seated: bool,
    /// The screen of a friend.
    stage: Option<(Entity<Stage>, Subscription)>,
    badge: Entity<Badge>,
    /// There is a newer version of the program.
    news: Option<News>,
    /// Where the caravan last set off from.
    stop: (usize, usize),
    /// Opens the person's own picture.
    unpacking: Option<Task<()>>,
    _listening: Task<()>,
    _clock: Task<()>,
    _system: Subscription,
    _taste: Subscription,
    _room: Subscription,
}

/// Now, and whenever the window moves to another one.
fn tell_about_the_monitor(commands: UnboundedSender<Command>, window: &mut Window, cx: &mut App) {
    let mut told = None;
    let mut tell = move |window: &mut Window, cx: &mut App| {
        let fps = window.refresh_interval(cx);
        let fps = fps.map(|time| (1. / time.as_secs_f64()).round() as u32);
        if told.replace(fps) != Some(fps) {
            let _ = commands.send(Command::Monitor(fps));
        }
    };
    tell(window, cx);
    window.observe_window_display(tell).detach();
}

enum Screen {
    Waiting,
    Welcome(Entity<Welcome>),
    Group(Entity<GroupScreen>),
    Broken(SharedString),
}

impl AppWindow {
    pub fn new(link: Link, window: &mut Window, cx: &mut Context<Self>) -> AppWindow {
        window.set_window_title(words::APP);
        look::system_is(window.appearance(), cx);
        let system = cx.observe_window_appearance(window, |_, window, cx| {
            look::system_is(window.appearance(), cx);
        });
        tell_about_the_monitor(link.commands.clone(), window, cx);
        let taste = look::taste(cx).clone();
        let (place, hour) = (
            taste.place.unwrap_or(START),
            taste.hour.unwrap_or_else(Hour::now),
        );
        look::overlook(place, hour, cx);
        // The person may have changed it since the last window.
        apply_system_reduce_motion(cx);
        cx.on_release(|_, cx| {
            // It takes as much memory as all the rest, and the program may
            // stay for days without a window.
            drop(look::hang(None, cx));
        })
        .detach();
        let landscape = cx.new(|cx| Landscape::new(place, hour, window, cx));
        look_out(&landscape, cx);
        landscape.update(cx, |landscape, cx| {
            landscape.weather(taste.weather, cx);
            landscape.pace(taste.motion, cx);
        });
        let faces = cx.new(|_| Faces::default());
        cx.subscribe(&faces, |this, _, event, _| {
            let _ = this.commands.send(match event {
                faces::Event::Look(look) => Command::Wear(look.clone()),
                faces::Event::Name(name) => Command::SetName(name.clone()),
                faces::Event::Picture(picture) => Command::Avatar(picture.clone()),
            });
        })
        .detach();
        let room = {
            let (commands, faces) = (link.commands.clone(), faces.clone());
            let landscape = landscape.clone();
            cx.new(|cx| RoomView::new(commands, faces, landscape, window, cx))
        };
        AppWindow {
            commands: link.commands,
            faces,
            screen: Screen::Waiting,
            paper: None,
            strip: None,
            opening: None,
            seated: false,
            badge: cx.new(|cx| Badge::small(landscape.clone(), cx)),
            landscape,
            news: None,
            stop: (0, 0),
            unpacking: None,
            _listening: Self::listen(link.updates, window, cx),
            _clock: Self::watch_the_clock(cx),
            _system: system,
            _taste: look::on_change(cx, |this, cx| {
                let _ = this.commands.send(Command::Taste(look::taste(cx).clone()));
                this.look_around(cx);
                // Turned off, the strip goes at once: waiting for the next
                // piece of news would leave it standing over the game after
                // the person said they did not want it. Turned on, it opens
                // with that news, which in a room comes several times a
                // second.
                if !look::taste(cx).strip {
                    this.close_the_strip(cx);
                }
            }),
            _room: cx.subscribe_in(&room, window, |this, _, event, window, cx| match event {
                room::Event::Moved => this.arrange(window, cx),
                room::Event::Sound => {
                    if let Screen::Group(screen) = &this.screen {
                        screen.update(cx, |screen, cx| {
                            screen.toggle_options(Some(Tab::Sound), window, cx)
                        });
                    }
                }
            }),
            room,
            stage: None,
        }
    }

    fn listen(
        mut updates: UnboundedReceiver<Update>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(update) = updates.recv().await {
                let heard = this.update_in(cx, |this, window, cx| this.hear(update, window, cx));
                if heard.is_err() {
                    return;
                }
            }
        })
    }

    fn watch_the_clock(cx: &Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(MINUTE).await;
                if this.update(cx, Self::look_around).is_err() {
                    return;
                }
            }
        })
    }

    /// The strip hears the same news the window does, and comes and goes
    /// with the room.
    fn strip_hears(&mut self, update: &Update, window: &mut Window, cx: &mut Context<Self>) {
        if let Update::Voice(voice) = update {
            self.seated = voice.own().is_some();
        }
        if let Some((_, strip)) = &self.strip {
            strip.update(cx, |strip, cx| strip.hear(update, cx));
        }
        self.look_after_the_strip(window, cx);
    }

    /// The strip is for a person who is in a room and looking at something
    /// else. With our own window in front it would only cover it, and the
    /// person may want nothing of ours over their game at all.
    fn look_after_the_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.seated
            && !window.is_window_active()
            && look::taste(cx).strip
            && strip::can_dress(cx);
        match (wanted, self.strip.is_some()) {
            (true, false) => self.open_the_strip(cx),
            (false, true) => self.close_the_strip(cx),
            _ => {}
        }
    }

    /// Takes the strip off the screen. Closing needs no window of ours, so
    /// this is also what answers the switch in the settings.
    fn close_the_strip(&mut self, cx: &mut Context<Self>) {
        if let Some((strip, _)) = self.strip.take() {
            let _ = strip.update(cx, |_, window, _| window.remove_window());
        }
    }

    fn open_the_strip(&mut self, cx: &mut Context<Self>) {
        if self.opening.is_some() {
            return;
        }
        let app = &mut **cx;
        let opening = gpui_kit::open_window(strip_options(app), app, |window, cx| {
            cx.new(|cx| Strip::new(window, cx))
        });
        self.opening = Some(cx.spawn(async move |this, cx| {
            let opened = opening.await;
            let _ = this.update(cx, |this, cx| {
                this.opening = None;
                let Ok(strip) = opened else { return };
                this.strip = Some(strip);
                // The system learns of a window a moment after it opens, so
                // the program looks for it itself, and more than once.
                strip::dress(cx);
            });
        }));
    }

    fn hear(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        self.strip_hears(&update, window, cx);
        match update {
            Update::Outside { trouble, has_group } => {
                self.leave_the_group(window, cx);
                let welcome = self.welcome(window, cx);
                welcome.update(cx, |welcome, cx| welcome.stop(trouble, has_group, cx));
            }
            Update::Busy => {
                self.leave_the_group(window, cx);
                let welcome = self.welcome(window, cx);
                welcome.update(cx, |welcome, cx| welcome.wait(cx));
            }
            Update::Broken(why) => {
                self.landscape
                    .update(cx, |landscape, cx| landscape.empty(cx));
                self.screen = Screen::Broken(why.into());
            }
            Update::Picture(file) => self.hang(file, window, cx),
            Update::Sets(sets) => look::keep_sets(sets, cx),
            Update::News(news) => {
                self.news = Some(news);
                cx.notify();
            }
            Update::Version(version) => cx.set_global(Version(version.into())),
            Update::ProfileFailed(why) => {
                self.faces.update(cx, |faces, cx| faces.refused(cx));
                // One for the name, the look and the picture together.
                let why = Notification::error(words::me::not_saved(&why)).id::<Faces>();
                window.push_notification(why, cx);
            }
            Update::Group(group) => self.regroup(group, window, cx),
            Update::Words(words) => self.show_words(words, cx),
            Update::Film(film) => self.watch(film, window, cx),
            update => {
                self.room.update(cx, |room, cx| room.hear(&update, cx));
                self.look_after_the_stage(window, cx);
                if let Screen::Group(screen) = &self.screen {
                    screen.update(cx, |screen, cx| screen.hear(update, window, cx));
                }
            }
        }
        self.look_around(cx);
        cx.notify();
    }

    fn regroup(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        self.faces
            .update(cx, |faces, cx| faces.meet(&group, window, cx));
        self.room.update(cx, |room, cx| room.regroup(&group, cx));
        if let Screen::Group(screen) = &self.screen {
            screen.update(cx, |screen, cx| screen.regroup(group, window, cx));
            return;
        }
        let (commands, landscape) = (self.commands.clone(), self.landscape.clone());
        let faces = self.faces.clone();
        let screen = cx.new(|cx| GroupScreen::new(group, commands, faces, landscape, window, cx));
        cx.observe(&screen, |this, _, cx| this.look_around(cx))
            .detach();
        cx.subscribe_in(&screen, window, |this, _, event, window, cx| match event {
            group::Event::Room(id) => this.room.update(cx, |room, cx| room.open(*id, cx)),
            group::Event::Enter(id) => this.room.update(cx, |room, cx| room.enter(*id, cx)),
            group::Event::Talk => {
                if let Some((stage, _)) = &this.stage {
                    stage.update(cx, |stage, cx| stage.resize(Size::Small, window, cx));
                }
            }
        })
        .detach();
        self.screen = Screen::Group(screen);
        self.arrange(window, cx);
    }

    /// Where the voice room is, next to the messages.
    fn side(&self, window: &Window, cx: &App) -> Side {
        let has_group = matches!(self.screen, Screen::Group(_)) && self.paper.is_none();
        match self.room.read(cx).shown().filter(|_| has_group) {
            None => Side::None,
            Some(_) if room::is_beside(window) => Side::Right,
            Some(_) => Side::Top,
        }
    }

    fn room_beside(&self, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
        let place = div().absolute().top_0().right(GAP);
        let place = match self.side(window, cx) {
            Side::None => return None,
            Side::Right => place.bottom_0().w(dp(room::WIDTH)),
            Side::Top => place.left(dp(group::SIDEBAR) + GAP * 2.).h(dp(room::STRIP)),
        };
        // It is drawn when somebody speaks and not when the landscape moves.
        let whole = StyleRefinement::default().size_full();
        Some(place.child(self.room.clone().cached(whole)))
    }

    /// It is painted together with the landscape, over everything else.
    fn finery(&self, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let finery = self.faces.read(cx).finery();
        if finery.plays().is_playing(cx) {
            window.request_animation_frame();
        }
        let (mut layers, is_viewing) = match &self.screen {
            Screen::Group(group) if self.paper.is_none() => {
                let group = group.read(cx);
                (group.finery(cx), group.is_viewing())
            }
            _ => (vec![], false),
        };
        if self.side(window, cx) != Side::None && !is_viewing {
            layers.push(Layer::Room);
        }
        let landscape = self.landscape.read(cx);
        let time = landscape.time() * f64::from(landscape.motion(cx).pace());
        finery.over(layers, time)
    }

    /// Everybody gets their place in the window.
    fn arrange(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (room, side) = (self.room.read(cx).shown(), self.side(window, cx));
        if room.is_none() {
            self.landscape
                .update(cx, |landscape, cx| landscape.hall(None, cx));
        }
        let stage = self.stage.as_ref().map(|(stage, _)| stage.clone());
        let size = stage.as_ref().map(|stage| stage.read(cx).size());
        let of = stage.as_ref().map(|stage| stage.read(cx).of());
        let small = stage.clone().filter(|_| size == Some(Size::Small));
        self.room
            .update(cx, |room, cx| room.give_stage(of, small, cx));
        if let Screen::Group(screen) = &self.screen {
            let around = Around {
                room,
                side,
                covered: matches!(size, Some(Size::Large | Size::Whole)),
            };
            screen.update(cx, |screen, cx| screen.give_room(around, window, cx));
        }
        if let Some(stage) = stage.filter(|_| size == Some(Size::Whole)) {
            window.focus(&stage.focus_handle(cx), cx);
        }
        cx.notify();
    }

    // ---------- the screen of a friend ----------

    fn watch(&mut self, film: Film, window: &mut Window, cx: &mut Context<Self>) {
        self.take_the_stage_away(window, cx);
        // They may have stopped, or we may have left, while the answer came.
        let Some((name, has_sound)) = self.room.read(cx).show_of(film.of) else {
            let _ = self.commands.send(Command::Watch(None));
            return self.arrange(window, cx);
        };
        let commands = self.commands.clone();
        let stage = cx.new(|cx| Stage::new(film, name, has_sound, commands, window, cx));
        let hearing = cx.subscribe_in(&stage, window, |this, _, event, window, cx| {
            if let StageEvent::Over = event {
                this.take_the_stage_away(window, cx);
            }
            this.arrange(window, cx);
        });
        self.stage = Some((stage, hearing));
        self.arrange(window, cx);
    }

    fn take_the_stage_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((stage, _)) = self.stage.take() {
            stage.update(cx, |stage, _| stage.free_the_monitor(window));
        }
    }

    fn stop_watching(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stage.is_some() {
            let _ = self.commands.send(Command::Watch(None));
            self.take_the_stage_away(window, cx);
            self.arrange(window, cx);
        }
    }

    /// Only those who are in the room see what is shown there.
    fn look_after_the_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let of = self.stage.as_ref().map(|(stage, _)| stage.read(cx).of());
        if of.is_some_and(|of| self.room.read(cx).show_of(of).is_none()) {
            self.stop_watching(window, cx);
        }
    }

    /// In place of the messages. Lies under the group, so that a panel in a
    /// narrow window is over it.
    fn large_stage(
        &self,
        group: &GroupScreen,
        window: &Window,
    ) -> Option<impl IntoElement + use<>> {
        let (stage, _) = self.stage.as_ref()?;
        let around = group.around();
        if !around.covered {
            return None;
        }
        let (top, right) = match around.side {
            Side::None => (Rems(0.), Rems(0.)),
            Side::Right => (Rems(0.), dp(room::WIDTH) + GAP),
            Side::Top => (dp(room::STRIP) + GAP, Rems(0.)),
        };
        let place = div()
            .absolute()
            .bottom_0()
            .top(top)
            .left(dp(group::SIDEBAR) + GAP * 2.)
            .right(right + GAP + group.panel_width(window));
        Some(place.child(stage.clone()))
    }

    fn hang(&mut self, file: Arc<[u8]>, window: &Window, cx: &mut Context<Self>) {
        let picture = cx
            .background_executor()
            .spawn(async move { Picture::read(&file).map(Arc::new) });
        self.unpacking = Some(cx.spawn_in(window, async move |this, cx| {
            let picture = picture.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(old) = look::hang(picture, cx) {
                    // Otherwise it would stay in the memory of the video card.
                    for image in old.images() {
                        let _ = window.drop_image(image);
                    }
                }
                this.look_around(cx);
            });
        }));
    }

    fn leave_the_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_watching(window, cx);
        self.landscape
            .update(cx, |landscape, cx| landscape.empty(cx));
        // Somebody may have been typing the 24 words into one of them.
        if let Screen::Group(_) = self.screen {
            window.close_all_dialogs(cx);
        }
    }

    fn welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Welcome> {
        if let Screen::Welcome(welcome) = &self.screen {
            return welcome.clone();
        }
        let (commands, landscape) = (self.commands.clone(), self.landscape.clone());
        let welcome = cx.new(|cx| Welcome::new(commands, landscape, window, cx));
        self.screen = Screen::Welcome(welcome.clone());
        welcome
    }

    fn show_words(&mut self, words: String, cx: &mut Context<Self>) {
        let paper = cx.new(|_| Paper::new(words));
        cx.subscribe(&paper, |this, _, done, cx| {
            let written = matches!(done, Done::Written);
            let _ = this.commands.send(Command::WordsSeen { written });
            this.paper = None;
            this.look_around(cx);
            cx.notify();
        })
        .detach();
        self.paper = Some(paper);
    }

    /// Every channel is another place on the road, and so is every room.
    fn look_around(&mut self, cx: &mut Context<Self>) {
        let spot = match &self.screen {
            Screen::Group(screen) if self.paper.is_none() => screen.read(cx).outside(cx),
            _ => None,
        };
        let spot = spot.unwrap_or(Spot {
            place: START,
            hour: None,
            at: self.stop,
        });
        let taste = look::taste(cx).clone();
        let forward = spot.at >= self.stop;
        self.stop = spot.at;
        let hour = taste.hour.or(spot.hour);
        let (place, hour) = (
            taste.place.unwrap_or(spot.place),
            hour.unwrap_or_else(Hour::now),
        );
        look::overlook(place, hour, cx);
        self.landscape.update(cx, |landscape, cx| {
            landscape.hang(look::worn_picture(cx), cx);
            landscape.go(place, forward, cx);
            landscape.turn_to(hour, cx);
            landscape.weather(taste.weather, cx);
            landscape.pace(taste.motion, cx);
        });
    }
}

/// In the middle of the window, or under its top edge if the window is too low.
fn middle(card: impl IntoElement) -> AnyElement {
    use gpui_kit::base::TestSupportExt as _;

    let card = v_flex()
        .min_h_full()
        .flex_none()
        .items_center()
        .justify_center()
        .py(dp(12.))
        .child(card);
    div()
        .id("middle")
        .test_support()
        .size_full()
        .overflow_y_scroll()
        .child(card)
        .into_any_element()
}

impl Render for AppWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::base::TestSupportExt as _;

        if let Some((stage, _)) = &self.stage
            && stage.read(cx).size() == Size::Whole
        {
            return div().size_full().child(stage.clone());
        }
        let whole = StyleRefinement::default().size_full();
        let (name, screen) = match (&self.paper, &self.screen) {
            (Some(paper), _) => (None, middle(paper.clone())),
            (None, Screen::Waiting) => (None, div().into_any_element()),
            (None, Screen::Welcome(welcome)) => (None, middle(welcome.clone())),
            (None, Screen::Group(group)) => {
                let name = group.read(cx).title(cx);
                if self.side(window, cx) != group.read(cx).around().side {
                    cx.defer_in(window, Self::arrange);
                }
                // The landscape moves all the time, and the messages behind
                // which it does need not be drawn anew.
                let stage = self.large_stage(group.read(cx), window);
                let is_viewing = group.read(cx).is_viewing();
                let group = group.clone().cached(whole.clone());
                let room = self.room_beside(window, cx);
                let both = div().relative().size_full().children(stage);
                let both = match is_viewing {
                    true => both.children(room).child(group),
                    false => both.child(group).children(room),
                };
                (Some(name), both.into_any_element())
            }
            (None, Screen::Broken(why)) => {
                let why = div()
                    .id("broken")
                    .test_support()
                    .aria_label(why.clone())
                    .child(why.clone());
                let card = crate::welcome::card(cx).child(why);
                (None, middle(card))
            }
        };
        let first = matches!(self.screen, Screen::Welcome(_)) && self.paper.is_none();
        // Left to itself, the bar adds a gradient of its own.
        let clear = cx.theme().title_bar;
        let air = look::air(cx);
        let news = self.news.as_ref().map(|news| {
            let (room, group) = (
                self.room.clone(),
                match &self.screen {
                    Screen::Group(group) => Some(group.clone()),
                    _ => None,
                },
            );
            let cost = move |cx: &App| news::Cost {
                call: room.read(cx).own().is_some(),
                words: group.as_ref().is_some_and(|it| it.read(cx).has_unsent(cx)),
                profile: group.as_ref().is_some_and(|it| it.read(cx).has_unsaved(cx)),
            };
            news::sign(news, cost, &self.commands, cx)
        });
        let bar = TitleBar::new()
            .bg(clear)
            .h(BAR)
            .pl(dp(20.))
            .text_color(air.text)
            .child(
                h_flex()
                    .min_w_0()
                    .gap(dp(16.))
                    // The first screen has a large one.
                    .children((!first).then(|| self.badge.clone()))
                    .children(name),
            )
            .children(news);
        v_flex()
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(self.landscape.clone().cached(whole)),
            )
            .child(bar)
            .child(div().flex_1().min_h_0().w_full().child(screen))
            .child(self.finery(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use aravan_protocol::{ChannelId, ChannelLook, DeviceId, EventId, Hlc, Rights, Role, UserId};
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use tokio::sync::mpsc::unbounded_channel;
    use tokio::sync::watch;

    use super::*;
    use crate::link::{Channel, Message, Part, Person, Room, Seat, Shows, Standing, Voice};
    use crate::motion::Motion;
    use crate::scene::Weather;

    fn channel(n: u8) -> Channel {
        Channel {
            id: ChannelId(EventId([n; 32])),
            name: format!("{n}"),
            look: ChannelLook::default(),
            muted: false,
        }
    }

    /// Every setting of the window goes the same way.
    #[gpui_kit::test]
    fn window_follows_the_taste(cx: &mut TestAppContext) {
        cx.update(|cx| {
            look::init(cx);
            look::change(cx, |taste| taste.place = Some(Place::Forest));
        });
        let ((commands, mut orders), (_updates, news)) = (unbounded_channel(), unbounded_channel());
        let link = Link {
            commands,
            updates: news,
        };
        let window = cx.open_window(size(px(900.), px(600.)), |window, cx| {
            AppWindow::new(link, window, cx)
        });
        let root = window.root(cx).unwrap();
        let landscape = |cx: &mut TestAppContext| {
            root.read_with(cx, |root, cx| root.landscape.read(cx).order(cx))
        };
        let clock = Hour::now();
        assert_eq!(
            landscape(cx),
            (Place::Forest, clock, Weather::Fireflies, Motion::All)
        );
        assert!(matches!(orders.try_recv(), Ok(Command::Monitor(_))));
        assert!(orders.try_recv().is_err(), "the program knows it already");

        cx.update(|cx| {
            look::change(cx, |taste| {
                taste.place = None;
                taste.hour = Some(Hour::Night);
                taste.weather = Some(Weather::Rain);
                taste.motion = Motion::Calm;
            });
        });
        cx.run_until_parked();
        assert_eq!(
            landscape(cx),
            (Place::Dunes, Hour::Night, Weather::Rain, Motion::Calm)
        );
        let Ok(Command::Taste(kept)) = orders.try_recv() else {
            panic!("nobody has told the program");
        };
        assert_eq!(kept, cx.update(|cx| look::taste(cx).clone()));
        cx.update(|cx| look::change(cx, |taste| taste.motion = Motion::Calm));
        cx.run_until_parked();
        assert!(orders.try_recv().is_err(), "nothing has changed");
    }

    /// A friend chooses a place for everybody, and whoever likes another one
    /// more chooses it for themselves.
    #[gpui_kit::test]
    fn own_place_is_stronger_than_the_shared_one(cx: &mut TestAppContext) {
        cx.update(look::init);
        let ((commands, _orders), (updates, news)) = (unbounded_channel(), unbounded_channel());
        let link = Link {
            commands,
            updates: news,
        };
        let mut root = None;
        let window = cx.open_window(size(px(1200.), px(800.)), |window, cx| {
            let view = cx.new(|cx| AppWindow::new(link, window, cx));
            root = Some(view.clone());
            Root::new(view, window, cx)
        });
        let root = root.unwrap();
        let place = |cx: &mut TestAppContext| {
            cx.run_until_parked();
            root.read_with(cx, |root, cx| root.landscape.read(cx).order(cx).0)
        };
        let click = |id: gpui_kit::ElementId, cx: &mut TestAppContext| {
            VisualTestContext::from_window(window.into(), cx)
                .update(|window, cx| window.click(id, cx));
        };
        let wears = |place: Place| ChannelLook {
            place: place.number(),
            ..ChannelLook::default()
        };
        let mut group = group(2, vec![person(1, true)]);
        group.rooms = vec![Room {
            id: ChannelId(EventId([9; 32])),
            name: "Костёр".into(),
            look: wears(Place::Steppe),
        }];
        updates.send(Update::Group(group.clone())).unwrap();
        assert_eq!(place(cx), Place::Peaks, "nobody has chosen one");
        group.channels[0].look = wears(Place::Sea);
        updates.send(Update::Group(group)).unwrap();
        assert_eq!(place(cx), Place::Sea);

        // A room is a place too, until the person comes back to a channel.
        let (room, channel) = (group::id("room", &[9; 32]), || {
            group::id("channel", &[1; 32])
        });
        click(room, cx);
        assert_eq!(place(cx), Place::Steppe);
        click(channel(), cx);
        assert_eq!(place(cx), Place::Sea);

        cx.update(|cx| look::change(cx, |taste| taste.place = Some(Place::Dunes)));
        assert_eq!(place(cx), Place::Dunes);
        cx.update(|cx| look::change(cx, |taste| taste.place = None));
        assert_eq!(place(cx), Place::Sea);
    }

    fn person(n: u8, online: bool) -> Person {
        Person {
            id: UserId([n; 32]),
            name: format!("{n}"),
            role: Role::Member,
            is_under_us: false,
            suspended: false,
            online,
            avatar: None,
            look: None,
        }
    }

    fn group(channels: u8, people: Vec<Person>) -> Group {
        Group {
            name: "Наши".into(),
            me: UserId([1; 32]),
            channels: (1..=channels).map(channel).collect(),
            rooms: vec![],
            people,
            gone: vec![],
            standing: Standing::Member,
            can: Rights::OF_EVERYONE,
            roles: vec![],
            everyone: Rights::OF_EVERYONE,
            founder: None,
            computers: vec![],
        }
    }

    /// There are words above it and below it.
    #[gpui_kit::test]
    fn caravan_never_walks_over_the_words(cx: &mut TestAppContext) {
        cx.update(look::init);
        for (width, height, text, channels, friends) in [
            (720., 480., 18, 2, 2),
            (1000., 700., 15, 4, 10),
            (1360., 850., 15, 5, 8),
            (1920., 1080., 15, 12, 10),
            (1280., 1440., 13, 40, 10),
            (3840., 2160., 15, 2, 3),
        ] {
            cx.update(|cx| look::change(cx, |taste| taste.text = text));
            let ((commands, _orders), (updates, news)) = (unbounded_channel(), unbounded_channel());
            let link = Link {
                commands,
                updates: news,
            };
            let window = cx.open_window(size(px(width), px(height)), |window, cx| {
                AppWindow::new(link, window, cx)
            });
            let people = (1..=friends).map(|n| person(n, true)).collect();
            let group = group(channels, people);
            updates.send(Update::Group(group)).unwrap();
            cx.run_until_parked();
            let landscape = window.root(cx).unwrap();
            let landscape = landscape.read_with(cx, |root, _| root.landscape.clone());
            for place in Place::ALL {
                landscape.update(cx, |landscape, cx| landscape.go(place, true, cx));
                for _ in 0..100 {
                    cx.executor().advance_clock(Duration::from_millis(100));
                    cx.run_until_parked();
                    landscape.read_with(cx, |landscape, _| {
                        let ([top, bottom], camels) = landscape.on_the_road(height);
                        assert_eq!(camels.len(), usize::from(friends));
                        for [head, feet] in camels {
                            let (up, down) = (head - top, bottom - feet);
                            let place = format!("{width}x{height} {place:?}");
                            assert!(up >= 0. && down >= 0., "{place}: {up} {down}");
                        }
                    });
                }
            }
            VisualTestContext::from_window(window.into(), cx)
                .update(|window, _| window.remove_window());
        }
    }

    #[gpui_kit::test]
    fn talking_redraws_the_room_and_not_the_talk(cx: &mut TestAppContext) {
        cx.update(look::init);
        let ((commands, _orders), (updates, news)) = (unbounded_channel(), unbounded_channel());
        let link = Link {
            commands,
            updates: news,
        };
        let window = cx.open_window(size(px(1200.), px(700.)), |window, cx| {
            AppWindow::new(link, window, cx)
        });
        let root = window.root(cx).unwrap();
        VisualTestContext::from_window(window.into(), cx)
            .update(|window, _| window.activate_window());
        let fire = ChannelId(EventId([9; 32]));
        let mut group = group(1, vec![person(1, true), person(2, true)]);
        group.rooms = vec![Room {
            id: fire,
            name: "Костёр".into(),
            look: ChannelLook::default(),
        }];
        updates.send(Update::Group(group)).unwrap();
        let seat = |n| Seat {
            room: fire,
            user: UserId([n; 32]),
            device: DeviceId([n; 32]),
            muted: false,
            deaf: false,
            shows: None,
        };
        let voice = Voice {
            device: DeviceId([1; 32]),
            muted: false,
            deaf: false,
            seats: vec![seat(1), seat(2)],
        };
        updates.send(Update::Voice(voice)).unwrap();
        // How many times the talk, the room and the landscape were drawn, how
        // high the friend's camel was and how wide it has opened its mouth.
        let watch = |cx: &mut TestAppContext| {
            let drawn = |cx: &mut TestAppContext| {
                root.read_with(cx, |root, cx| {
                    let Screen::Group(group) = &root.screen else {
                        panic!("no group on the screen");
                    };
                    let landscape = root.landscape.read(cx).drawn;
                    [group.read(cx).drawn, root.room.read(cx).drawn, landscape]
                })
            };
            cx.run_until_parked();
            let before = drawn(cx);
            let (mut highest, mut widest) = (0_f32, 0_f32);
            for _ in 0..200 {
                cx.executor().advance_clock(Duration::from_millis(5));
                cx.run_until_parked();
                root.read_with(cx, |root, cx| {
                    let caravan = root.landscape.read(cx).caravan();
                    let mut camels = caravan.camels.iter();
                    let camel = camels.find(|camel| camel.id.0[0] == 2).unwrap();
                    highest = highest.max(camel.height());
                    widest = widest.max(camel.chew());
                });
            }
            let after = drawn(cx);
            let drawn = std::array::from_fn::<_, 3, _>(|k| after[k] - before[k]);
            (drawn, highest, widest)
        };
        watch(cx);
        let ([talk, room, landscape], highest, _) = watch(cx);
        assert!(landscape > 25, "{landscape}");
        assert!(talk <= 2 && room == 0 && highest == 0., "{talk} {room}");

        let loud = |loud| Update::Loud(vec![(DeviceId([2; 32]), loud)]);
        updates.send(loud(1.)).unwrap();
        let ([talk, room, landscape], highest, widest) = watch(cx);
        assert!(
            talk <= 2 && (25..=landscape + 2).contains(&room),
            "{talk} {room}"
        );
        assert!(highest > 6. && widest > 0.9, "{highest} {widest}");

        // The landscape rests when nobody looks, but a friend may be heard.
        VisualTestContext::from_window(window.into(), cx).deactivate_window();
        for _ in 0..8 {
            watch(cx);
        }
        let ([_, room, landscape], ..) = watch(cx);
        assert!(room > 25 && landscape == 0, "{room} {landscape}");

        updates.send(loud(0.)).unwrap();
        watch(cx);
        let ([talk, room, _], ..) = watch(cx);
        assert!(talk <= 2 && room == 0, "{talk} {room}: it is quiet again");
    }

    /// The frames around the faces live, and what they lie on is not drawn.
    #[gpui_kit::test]
    fn frames_do_not_redraw_the_talk(cx: &mut TestAppContext) {
        use crate::guise::Frame;
        cx.update(look::init);
        let ((commands, _orders), (updates, news)) = (unbounded_channel(), unbounded_channel());
        let link = Link {
            commands,
            updates: news,
        };
        let window = cx.open_window(size(px(1200.), px(700.)), |window, cx| {
            AppWindow::new(link, window, cx)
        });
        let root = window.root(cx).unwrap();
        VisualTestContext::from_window(window.into(), cx)
            .update(|window, _| window.activate_window());
        let fire = ChannelId(EventId([9; 32]));
        let dressed = |n, frame: Frame, online| Person {
            look: Some(aravan_protocol::Look {
                frame: frame.number(),
                shines: n > 1,
                ..Default::default()
            }),
            ..person(n, online)
        };
        let people = vec![
            dressed(1, Frame::Snow, true),
            dressed(2, Frame::Fire, true),
            dressed(3, Frame::Orbit, false),
        ];
        let mut group = group(1, people);
        group.rooms = vec![Room {
            id: fire,
            name: "Костёр".into(),
            look: ChannelLook::default(),
        }];
        updates.send(Update::Group(group)).unwrap();
        let seat = |n| Seat {
            room: fire,
            user: UserId([n; 32]),
            device: DeviceId([n; 32]),
            muted: false,
            deaf: false,
            shows: None,
        };
        let voice = Voice {
            device: DeviceId([1; 32]),
            muted: false,
            deaf: false,
            seats: vec![seat(1), seat(2)],
        };
        updates.send(Update::Voice(voice)).unwrap();
        cx.run_until_parked();
        // How many times the talk, the room and the frames were drawn.
        let watch = |cx: &mut TestAppContext| {
            let drawn = |cx: &mut TestAppContext| {
                root.read_with(cx, |root, cx| {
                    let Screen::Group(group) = &root.screen else {
                        panic!("no group on the screen");
                    };
                    let frames = root.faces.read(cx).finery().painted.get();
                    [group.read(cx).drawn, root.room.read(cx).drawn, frames]
                })
            };
            let before = drawn(cx);
            for _ in 0..200 {
                cx.executor().advance_clock(Duration::from_millis(5));
                cx.run_until_parked();
            }
            let after = drawn(cx);
            std::array::from_fn::<_, 3, _>(|k| after[k] - before[k])
        };
        let frames = |cx: &mut TestAppContext, layer| {
            root.read_with(cx, |root, cx| root.faces.read(cx).finery().frames(layer))
        };
        watch(cx);
        // The room has come from behind the edge of the window, but nobody
        // asks for frames in a test.
        root.update(cx, |root, cx| root.room.update(cx, |_, cx| cx.notify()));
        watch(cx);
        let [talk, room, painted] = watch(cx);
        assert!(
            painted > 25 && talk <= 2 && room == 0,
            "{talk} {room} {painted}"
        );
        // Whoever is away is hardly seen, and so there is no frame.
        assert_eq!(frames(cx, Layer::Group), [Frame::Fire, Frame::Snow]);
        assert_eq!(frames(cx, Layer::Room), [Frame::Snow, Frame::Fire]);

        // The light runs only over the names whose owners want it.
        let names = |cx: &mut TestAppContext| {
            root.read_with(cx, |root, cx| {
                root.faces.read(cx).finery().names(Layer::Group)
            })
        };
        assert_eq!(names(cx), ["2"]);

        // What the person tries on is only on the card in the settings until
        // they save it, and then it is on them everywhere at once.
        root.update(cx, |root, cx| {
            root.faces.update(cx, |faces, cx| {
                faces.try_on(|draft| draft.look.frame = Frame::Petals.number(), cx);
            });
        });
        cx.run_until_parked();
        let own = |frames: Vec<Frame>| frames.contains(&Frame::Petals);
        assert!(!own(frames(cx, Layer::Group)) && !own(frames(cx, Layer::Room)));
        root.update(cx, |root, cx| {
            root.faces.update(cx, |faces, cx| faces.save(cx));
        });
        cx.run_until_parked();
        assert!(own(frames(cx, Layer::Group)) && own(frames(cx, Layer::Room)));

        cx.update(|cx| look::change(cx, |taste| taste.motion = Motion::Still));
        watch(cx);
        let [.., painted] = watch(cx);
        assert!(painted <= 2, "{painted}: nothing moves");
        assert_eq!(names(cx), [""; 0]);
        assert_eq!(frames(cx, Layer::Group), [Frame::Fire, Frame::Petals]);
    }

    /// Nothing of the group is left there: no camels, no shade under the list of
    /// channels, no frames of those who are in a room.
    #[gpui_kit::test]
    fn first_screen_is_empty_after_a_group(cx: &mut TestAppContext) {
        cx.update(look::init);
        let ((commands, _orders), (updates, news)) = (unbounded_channel(), unbounded_channel());
        let link = Link {
            commands,
            updates: news,
        };
        let mut root = None;
        let window = cx.open_window(size(px(1200.), px(700.)), |window, cx| {
            let view = cx.new(|cx| AppWindow::new(link, window, cx));
            root = Some(view.clone());
            Root::new(view, window, cx)
        });
        let root = root.unwrap();
        let fire = ChannelId(EventId([9; 32]));
        let mut group = group(1, vec![person(1, true), person(2, true)]);
        group.rooms = vec![Room {
            id: fire,
            name: "Костёр".into(),
            look: ChannelLook::default(),
        }];
        let left = |cx: &mut TestAppContext| {
            cx.executor().advance_clock(Duration::from_secs(2));
            cx.run_until_parked();
            let has_room = window.update(cx, |_, window, cx| {
                root.read(cx).side(window, cx) != Side::None
            });
            root.read_with(cx, |root, cx| {
                let landscape = root.landscape.read(cx);
                let camels = landscape.caravan().camels.len();
                (has_room.unwrap(), landscape.has_road(), camels)
            })
        };
        updates.send(Update::Group(group.clone())).unwrap();
        cx.run_until_parked();
        root.update(cx, |root, cx| {
            root.room.update(cx, |room, cx| room.open(fire, cx));
        });
        assert_eq!(left(cx), (true, true, 2));
        let outside = Update::Outside {
            trouble: None,
            has_group: true,
        };
        updates.send(outside).unwrap();
        assert_eq!(left(cx), (false, false, 0));
        updates.send(Update::Group(group)).unwrap();
        assert_eq!(left(cx), (true, true, 2));
    }

    /// The frames are painted over the window, so whatever lies on the faces
    /// has to say so.
    #[gpui_kit::test]
    fn nothing_shines_through_what_lies_on_the_faces(cx: &mut TestAppContext) {
        use crate::guise::Frame;
        use gpui_kit::{ExternalPaths, FileDropEvent, point};
        cx.update(look::init);
        cx.update(|cx| look::change(cx, |taste| taste.talk = look::Talk::Bubbles));
        let ((commands, _orders), (updates, news)) = (unbounded_channel(), unbounded_channel());
        let link = Link {
            commands,
            updates: news,
        };
        let window = cx.open_window(size(px(900.), px(700.)), |window, cx| {
            AppWindow::new(link, window, cx)
        });
        let root = window.root(cx).unwrap();
        VisualTestContext::from_window(window.into(), cx)
            .update(|window, _| window.activate_window());
        let dressed = |n, frame: Frame| Person {
            look: Some(aravan_protocol::Look {
                frame: frame.number(),
                ..Default::default()
            }),
            ..person(n, true)
        };
        let people = vec![dressed(1, Frame::Snow), dressed(2, Frame::Fire)];
        updates.send(Update::Group(group(1, people))).unwrap();
        cx.run_until_parked();
        let frames = |cx: &mut TestAppContext| {
            cx.executor().advance_clock(Duration::from_secs(2));
            cx.run_until_parked();
            root.read_with(cx, |root, cx| {
                root.faces.read(cx).finery().frames(Layer::Group)
            })
        };
        let aside = [Frame::Fire, Frame::Snow];
        assert_eq!(frames(cx), aside, "only the list of friends");
        let said = |n: u8| Message {
            id: EventId([n; 32]),
            author: UserId([n; 32]),
            at: aravan_protocol::Hlc {
                ms: u64::from(n) * 3_600_000,
                c: 0,
            },
            text: Some("привет".into()),
            edited: false,
            reply: None,
            files: vec![],
            reactions: vec![],
            names: vec![],
            to_me: false,
        };
        let page = Update::Page {
            channel: channel(1).id,
            messages: vec![said(1), said(2)],
            whole: true,
            part: crate::link::Part::Last,
        };
        updates.send(page).unwrap();
        let mut all = frames(cx);
        assert_eq!(all.len(), 4);

        let toggle = |cx: &mut TestAppContext| {
            VisualTestContext::from_window(window.into(), cx).update(|window, cx| {
                root.update(cx, |root, cx| {
                    let Screen::Group(group) = &root.screen else {
                        panic!("no group on the screen");
                    };
                    group.update(cx, |group, cx| group.toggle_search(window, cx));
                });
            });
        };
        // In bubbles the own face is on the right.
        toggle(cx);
        let beside = frames(cx);
        let count = |frames: &[Frame], of| frames.iter().filter(|frame| **frame == of).count();
        assert_eq!(count(&beside, Frame::Snow), 1, "it lies under the panel");
        assert_eq!(count(&beside, Frame::Fire), 2, "and this one does not");
        toggle(cx);
        assert_eq!(frames(cx).len(), 4);

        let position = point(px(500.), px(400.));
        let paths = ExternalPaths(vec!["кот.png".into()].into());
        VisualTestContext::from_window(window.into(), cx)
            .simulate_event(FileDropEvent::Entered { position, paths });
        assert_eq!(frames(cx), aside, "files are held over the talk");
        VisualTestContext::from_window(window.into(), cx).simulate_event(FileDropEvent::Exited);
        let mut again = frames(cx);
        let number = |frame: &Frame| frame.number();
        all.sort_by_key(number);
        again.sort_by_key(number);
        assert_eq!(again, all);
    }

    #[gpui_kit::test]
    fn pictures_do_not_redraw_the_talk(cx: &mut TestAppContext) {
        cx.update(look::init);
        cx.update(|cx| look::change(cx, |taste| taste.motion = Motion::Still));
        let ((commands, _orders), (updates, news)) = (unbounded_channel(), unbounded_channel());
        let link = Link {
            commands,
            updates: news,
        };
        let window = cx.open_window(size(px(1200.), px(700.)), |window, cx| {
            AppWindow::new(link, window, cx)
        });
        let root = window.root(cx).unwrap();
        VisualTestContext::from_window(window.into(), cx)
            .update(|window, _| window.activate_window());
        let fire = ChannelId(EventId([9; 32]));
        let mut group = group(1, vec![person(1, true), person(2, true)]);
        group.rooms = vec![Room {
            id: fire,
            name: "Костёр".into(),
            look: ChannelLook::default(),
        }];
        updates.send(Update::Group(group)).unwrap();
        let of = DeviceId([2; 32]);
        let seat = |n| Seat {
            room: fire,
            user: UserId([n; 32]),
            device: DeviceId([n; 32]),
            muted: false,
            deaf: false,
            shows: (n == 2).then_some(Shows { sound: true }),
        };
        let voice = Voice {
            device: DeviceId([1; 32]),
            muted: false,
            deaf: false,
            seats: vec![seat(1), seat(2)],
        };
        updates.send(Update::Voice(voice)).unwrap();
        let (projector, pictures) = watch::channel(None);
        updates.send(Update::Film(Film { of, pictures })).unwrap();
        cx.run_until_parked();
        // How many times the talk, the room and the film were drawn.
        let watch = |cx: &mut TestAppContext| {
            let drawn = |cx: &mut TestAppContext| {
                root.read_with(cx, |root, cx| {
                    let Screen::Group(group) = &root.screen else {
                        panic!("no group on the screen");
                    };
                    let (stage, _) = root.stage.as_ref().unwrap();
                    let room = root.room.read(cx).drawn;
                    [group.read(cx).drawn, room, stage.read(cx).drawn]
                })
            };
            cx.executor().advance_clock(Duration::from_secs(3));
            cx.run_until_parked();
            let before = drawn(cx);
            for _ in 0..30 {
                let picture = Film::picture(16, 9, vec![9; 16 * 9 * 4]);
                projector.send(picture).unwrap();
                cx.executor().advance_clock(Duration::from_millis(16));
                cx.run_until_parked();
            }
            let after = drawn(cx);
            std::array::from_fn::<_, 3, _>(|k| after[k] - before[k])
        };
        let [talk, room, film] = watch(cx);
        assert!(film >= 30 && talk <= 1 && room <= 1, "{talk} {room} {film}");
        let stage = root.read_with(cx, |root, _| root.stage.as_ref().unwrap().0.clone());
        VisualTestContext::from_window(window.into(), cx).update(|window, cx| {
            stage.update(cx, |stage, cx| stage.resize(Size::Small, window, cx));
        });
        let [talk, _, film] = watch(cx);
        assert!(film >= 30 && talk <= 1, "{talk} {film}");
    }

    #[gpui_kit::test]
    fn camel_of_a_typing_friend_chews(cx: &mut TestAppContext) {
        cx.update(look::init);
        let ((commands, _orders), (updates, news)) = (unbounded_channel(), unbounded_channel());
        let link = Link {
            commands,
            updates: news,
        };
        let window = cx.open_window(size(px(900.), px(600.)), |window, cx| {
            AppWindow::new(link, window, cx)
        });
        let root = window.root(cx).unwrap();
        VisualTestContext::from_window(window.into(), cx)
            .update(|window, _| window.activate_window());
        let group = group(1, vec![person(1, true), person(2, true)]);
        updates.send(Update::Group(group)).unwrap();
        let (friend, here) = (UserId([2; 32]), channel(1).id);
        let page = Update::Page {
            channel: here,
            messages: vec![],
            whole: true,
            part: Part::Last,
        };
        updates.send(page).unwrap();
        // How wide the friend's camel has opened its mouth, whether anybody
        // has left the ground, and how many times the talk was drawn.
        let watch = |cx: &mut TestAppContext| {
            let drawn = |cx: &mut TestAppContext| {
                root.read_with(cx, |root, cx| match &root.screen {
                    Screen::Group(group) => group.read(cx).drawn,
                    _ => panic!("no group on the screen"),
                })
            };
            cx.run_until_parked();
            let before = drawn(cx);
            let (mut widest, mut hops) = (0_f32, false);
            for _ in 0..100 {
                cx.executor().advance_clock(Duration::from_millis(10));
                cx.run_until_parked();
                root.read_with(cx, |root, cx| {
                    let caravan = root.landscape.read(cx).caravan();
                    let mut camels = caravan.camels.iter();
                    let camel = camels.find(|camel| camel.id == friend).unwrap();
                    widest = widest.max(camel.chew());
                    hops |= camel.is_hopping();
                });
            }
            (widest, hops, drawn(cx) - before)
        };
        watch(cx);
        let message = Message {
            id: EventId([9; 32]),
            author: friend,
            at: Hlc { ms: 0, c: 0 },
            text: Some("а".into()),
            edited: false,
            reply: None,
            files: vec![],
            reactions: vec![],
            names: vec![],
            to_me: false,
        };
        let comes = |new| Update::Message {
            channel: here,
            message: message.clone(),
            new,
        };
        updates.send(comes(true)).unwrap();
        assert!(watch(cx).1, "the friend has said something");
        watch(cx);
        updates.send(comes(false)).unwrap();
        assert!(!watch(cx).1, "a reaction is not worth a hop");

        updates.send(Update::Typing(vec![(here, friend)])).unwrap();
        let (chews, hops, drawn) = watch(cx);
        assert!(chews > 0.9 && !hops && drawn > 20, "{chews} {drawn}");
        // The cursor in the field blinks twice.
        updates.send(Update::Typing(vec![])).unwrap();
        watch(cx);
        let (chews, _, drawn) = watch(cx);
        assert!(chews == 0. && drawn <= 2, "{chews} {drawn}");

        updates.send(Update::Typing(vec![(here, friend)])).unwrap();
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.update(|cx| look::change(cx, |taste| taste.motion = Motion::Still));
        watch(cx);
        let (chews, _, drawn) = watch(cx);
        assert!(chews == 0. && drawn <= 2, "{chews} {drawn}");
    }

    #[gpui_kit::test]
    fn landscape_lives_apart_from_the_messages(cx: &mut TestAppContext) {
        cx.update(look::init);
        let ((commands, _orders), (updates, news)) = (unbounded_channel(), unbounded_channel());
        let link = Link {
            commands,
            updates: news,
        };
        let window = cx.open_window(size(px(900.), px(600.)), |window, cx| {
            AppWindow::new(link, window, cx)
        });
        let root = window.root(cx).unwrap();
        VisualTestContext::from_window(window.into(), cx)
            .update(|window, _| window.activate_window());
        let people = vec![person(3, true), person(2, false), person(1, true)];
        let group = group(2, people);
        updates.send(Update::Group(group)).unwrap();
        cx.run_until_parked();

        let drawn = |cx: &mut TestAppContext| {
            root.read_with(cx, |root, cx| {
                let Screen::Group(group) = &root.screen else {
                    panic!("no group on the screen");
                };
                let badge = root.badge.read(cx).drawn;
                (root.landscape.read(cx).drawn, group.read(cx).drawn, badge)
            })
        };
        let wait = |cx: &mut TestAppContext| {
            for _ in 0..200 {
                cx.executor().advance_clock(Duration::from_millis(5));
                cx.run_until_parked();
            }
        };
        // The list measures its rows for a frame or two.
        wait(cx);
        let before = drawn(cx);
        wait(cx);
        let after = drawn(cx);
        assert!(after.0 > before.0 + 25, "{before:?} {after:?}");
        // The cursor in the field blinks twice a second.
        assert!(after.1 <= before.1 + 2, "{before:?} {after:?}");
        // The logo moves too, in the same frames as the landscape.
        let (landscape, badge) = (after.0 - before.0, after.2 - before.2);
        assert!(
            (landscape..=landscape + 2).contains(&badge),
            "{landscape} {badge}"
        );

        let place = |cx: &mut TestAppContext| {
            root.read_with(cx, |root, cx| root.landscape.read(cx).order(cx).0)
        };
        assert_eq!(place(cx), Place::Peaks);
        updates.send(Update::Show(channel(2).id)).unwrap();
        cx.run_until_parked();
        assert_eq!(place(cx), Place::Forest);

        // Those who are online walk, and whoever has written something hops.
        let caravan = |cx: &mut TestAppContext| {
            root.read_with(cx, |root, cx| {
                let caravan = root.landscape.read(cx).caravan();
                let camels = caravan.camels.iter();
                camels
                    .map(|camel| (camel.id.0[0], camel.is_hopping()))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(caravan(cx), [(1, false), (3, false)]);
        let message = Message {
            id: EventId([7; 32]),
            author: UserId([3; 32]),
            at: Hlc { ms: 1, c: 0 },
            text: Some("привет".into()),
            edited: false,
            reply: None,
            files: vec![],
            reactions: vec![],
            names: vec![],
            to_me: false,
        };
        let channel = channel(1).id;
        updates
            .send(Update::Message {
                channel,
                message,
                new: true,
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(caravan(cx), [(1, false), (3, true)]);

        // And it rests together with it.
        VisualTestContext::from_window(window.into(), cx).deactivate_window();
        for _ in 0..8 {
            wait(cx);
        }
        let before = drawn(cx);
        wait(cx);
        assert!(drawn(cx).2 <= before.2 + 2, "{before:?} {:?}", drawn(cx));
    }
}
