//! The root of the window: decides which screen to show and passes news to it.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::apply_system_reduce_motion;
use gpui_kit::component::{ActiveTheme as _, Disableable, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, SharedString, StyleRefinement, Subscription, Task, Window,
    WindowBounds, WindowOptions, div, px, size,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::group::GroupScreen;
use crate::link::{Command, Link, Question, Update};
use crate::look::{self, BAR, dp};
use crate::scene::{Badge, Hour, Landscape, Picture, Place};
use crate::secret::Secret;
use crate::welcome::Welcome;
use crate::words;

/// How often to look at the clock on the wall.
const MINUTE: Duration = Duration::from_secs(60);

pub fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(1180.), px(760.)), cx)),
        window_min_size: Some(size(px(720.), px(480.))),
        ..TitleBar::window_options()
    }
}

/// Where the road begins, before there is any channel.
const START: Place = Place::Dunes;

pub struct AppWindow {
    commands: UnboundedSender<Command>,
    screen: Screen,
    /// The person has just got their 24 words and has to write them down.
    words: Option<Entity<Secret>>,
    landscape: Entity<Landscape>,
    badge: Entity<Badge>,
    /// Which channel from the top was open when the caravan last set off.
    stop: usize,
    /// Opens the person's own picture.
    unpacking: Option<Task<()>>,
    _listening: Task<()>,
    _clock: Task<()>,
    _system: Subscription,
    _taste: Subscription,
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
        let taste = look::taste(cx).clone();
        let (place, hour) = (
            taste.place.unwrap_or(START),
            taste.hour.unwrap_or_else(Hour::now),
        );
        look::overlook(place, hour, cx);
        // The person may have changed it since the last window.
        apply_system_reduce_motion(cx);
        // It takes as much memory as all the rest, and the program may stay
        // for days without a window.
        cx.on_release(|_, cx| drop(look::hang(None, cx))).detach();
        let landscape = cx.new(|cx| Landscape::new(place, hour, window, cx));
        landscape.update(cx, |landscape, cx| {
            landscape.weather(taste.weather, cx);
            landscape.pace(taste.motion, cx);
        });
        AppWindow {
            commands: link.commands,
            screen: Screen::Waiting,
            words: None,
            badge: cx.new(|cx| Badge::small(landscape.clone(), cx)),
            landscape,
            stop: 0,
            unpacking: None,
            _listening: Self::listen(link.updates, window, cx),
            _clock: Self::watch_the_clock(cx),
            _system: system,
            _taste: look::on_change(cx, |this, cx| {
                let _ = this.commands.send(Command::Taste(look::taste(cx).clone()));
                this.look_around(cx);
            }),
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

    fn hear(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Outside { trouble } => {
                let welcome = self.welcome(window, cx);
                welcome.update(cx, |welcome, cx| welcome.stop(trouble, cx));
            }
            Update::Busy => {
                let welcome = self.welcome(window, cx);
                welcome.update(cx, |welcome, cx| welcome.wait(cx));
            }
            Update::Broken(why) => self.screen = Screen::Broken(why.into()),
            Update::Picture(file) => self.hang(file, window, cx),
            Update::Group(group) => match &self.screen {
                Screen::Group(screen) => {
                    screen.update(cx, |screen, cx| screen.regroup(group, window, cx));
                }
                old => {
                    if matches!(old, Screen::Welcome(welcome) if welcome.read(cx).made_keys()) {
                        self.show_words(cx);
                    }
                    let (commands, landscape) = (self.commands.clone(), self.landscape.clone());
                    let screen =
                        cx.new(|cx| GroupScreen::new(group, commands, landscape, window, cx));
                    cx.observe(&screen, |this, _, cx| this.look_around(cx))
                        .detach();
                    self.screen = Screen::Group(screen);
                }
            },
            Update::Secret(Question::Phrase, words) if self.words.is_some() => {
                if let Some(secret) = &self.words {
                    secret.update(cx, |secret, cx| secret.answer(words, cx));
                }
            }
            update => {
                if let Screen::Group(screen) = &self.screen {
                    screen.update(cx, |screen, cx| screen.hear(update, window, cx));
                }
            }
        }
        self.look_around(cx);
        cx.notify();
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

    fn welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Welcome> {
        if let Screen::Welcome(welcome) = &self.screen {
            return welcome.clone();
        }
        let (commands, landscape) = (self.commands.clone(), self.landscape.clone());
        let welcome = cx.new(|cx| Welcome::new(commands, landscape, window, cx));
        self.screen = Screen::Welcome(welcome.clone());
        welcome
    }

    fn show_words(&mut self, cx: &mut Context<Self>) {
        let _ = self.commands.send(Command::Ask(Question::Phrase));
        self.words = Some(cx.new(|_| Secret::new(Question::Phrase)));
    }

    /// Every channel is another place on the road.
    fn look_around(&mut self, cx: &mut Context<Self>) {
        let channel = match &self.screen {
            Screen::Group(screen) if self.words.is_none() => screen.read(cx).open_channel(),
            _ => None,
        };
        let taste = look::taste(cx).clone();
        let stop = channel.map_or(self.stop, |(_, stop)| stop);
        let forward = stop >= self.stop;
        self.stop = stop;
        let place = channel.map_or(START, |(channel, _)| Place::of(&channel));
        let (place, hour) = (
            taste.place.unwrap_or(place),
            taste.hour.unwrap_or_else(Hour::now),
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

    fn words(&self, secret: &Entity<Secret>, cx: &mut Context<Self>) -> AnyElement {
        use crate::welcome::{card, submit, title};
        card(cx)
            .child(title(
                words::welcome::WORDS,
                words::welcome::WORDS_ABOUT,
                cx,
            ))
            .child(secret.clone())
            .child(
                submit("written", words::welcome::WRITTEN)
                    .disabled(!secret.read(cx).is_answered())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.words = None;
                        this.look_around(cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}

impl Render for AppWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::base::TestSupportExt as _;

        let whole = StyleRefinement::default().size_full();
        let middle = || v_flex().size_full().items_center().justify_center();
        let (name, screen) = match (&self.words, &self.screen) {
            (Some(secret), _) => (
                None,
                middle().child(self.words(secret, cx)).into_any_element(),
            ),
            (None, Screen::Waiting) => (None, div().into_any_element()),
            (None, Screen::Welcome(welcome)) => {
                (None, middle().child(welcome.clone()).into_any_element())
            }
            (None, Screen::Group(group)) => (
                Some(group.read(cx).name()),
                // The landscape moves all the time, and the messages behind
                // which it does need not be drawn anew.
                group.clone().cached(whole.clone()).into_any_element(),
            ),
            (None, Screen::Broken(why)) => {
                let why = div()
                    .id("broken")
                    .test_support()
                    .aria_label(why.clone())
                    .child(why.clone());
                let card = crate::welcome::card(cx).child(why);
                (None, middle().child(card).into_any_element())
            }
        };
        let first = matches!(self.screen, Screen::Welcome(_)) && self.words.is_none();
        // Left to itself, the bar adds a gradient of its own.
        let clear = cx.theme().title_bar;
        let air = look::air(cx);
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
                    .children(name.map(|name| div().truncate().text_color(air.muted).child(name))),
            );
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
    }
}

#[cfg(test)]
mod tests {
    use aravan_protocol::{ChannelId, EventId, Hlc, UserId};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;
    use crate::link::{Channel, Group, Message, Person};
    use crate::motion::Motion;
    use crate::scene::Weather;

    fn channel(n: u8) -> Channel {
        Channel {
            id: ChannelId(EventId([n; 32])),
            name: format!("{n}"),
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

    fn person(n: u8, online: bool) -> Person {
        Person {
            id: UserId([n; 32]),
            name: format!("{n}"),
            admin: false,
            suspended: false,
            online,
            avatar: None,
        }
    }

    fn group(channels: u8, people: Vec<Person>) -> Group {
        Group {
            name: "Наши".into(),
            me: UserId([1; 32]),
            channels: (1..=channels).map(channel).collect(),
            people,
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
        assert_eq!(place(cx), Place::of(&channel(1).id));
        updates.send(Update::Show(channel(2).id)).unwrap();
        cx.run_until_parked();
        assert_eq!(place(cx), Place::of(&channel(2).id));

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
        };
        let channel = channel(1).id;
        updates.send(Update::Message { channel, message }).unwrap();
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
