//! A window without the rest of the program: the test plays the engine.
#![allow(dead_code)]

pub mod album;

use std::path::PathBuf;
use std::time::Duration;

use aravan_protocol::{ChannelId, ChannelLook, DeviceId, EventId, Hlc, Rights, Role, UserId};
use aravan_ui::link::{
    Channel, Command, Computer, Group, Link, Message, Part, Person, Room, Seat, Standing, Unread,
    Update, Voice,
};
use aravan_ui::{AppWindow, look};
use gpui_kit::base::{Root, ScrollbarMotion, Theme};
use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ElementId, ExternalPaths, FileDropEvent,
    InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point,
    ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, Window, point, px, size,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

pub const ME: u8 = 1;
pub const BORYA: u8 = 2;
/// 25 December 2026, noon in London.
pub const NOON: u64 = 1_798_200_000_000;

/// The settings, one under another as they stand in the list.
pub mod tab {
    pub const ME: usize = 0;
    pub const COMPUTERS: usize = 1;
    pub const LOOK: usize = 2;
    pub const SOUND: usize = 3;
    pub const SPACE: usize = 4;
    pub const FRIENDS: usize = 5;
    /// Only admins have it, and for them the next ones are further down.
    pub const ROLES: usize = 6;
    pub const WAYS: usize = 6;
    pub const ABOUT: usize = 7;
}

pub struct Desk<'a> {
    pub cx: &'a mut TestAppContext,
    pub window: AnyWindowHandle,
    pub updates: UnboundedSender<Update>,
    commands: UnboundedReceiver<Command>,
}

pub fn open(cx: &mut TestAppContext) -> Desk<'_> {
    cx.update(|cx| {
        look::init(cx);
    });
    let (commands, inbox) = unbounded_channel();
    let (updates, news) = unbounded_channel();
    let link = Link {
        commands,
        updates: news,
    };
    let window = cx.open_window(size(px(1000.), px(700.)), |window, cx| {
        let view = cx.new(|cx| AppWindow::new(link, window, cx));
        Root::new(view, window, cx)
    });
    let mut desk = Desk {
        cx,
        window: window.into(),
        updates,
        commands: inbox,
    };
    desk.at(|window, _| window.activate_window());
    desk
}

/// A window with a group and an empty channel before the eyes.
pub fn open_group(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open(cx);
    desk.hear(Update::Group(group()));
    desk.page(1, vec![], true);
    desk.orders();
    desk
}

impl Desk<'_> {
    pub fn at<R>(&mut self, act: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx.run_until_parked();
        let done = self.cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            let done = act(window, cx);
            window.render_frame(cx);
            done
        });
        self.cx.run_until_parked();
        done.unwrap()
    }

    /// The same, but whatever is being done in the background has to wait.
    pub fn meanwhile<R>(&mut self, act: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let done = self.cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            act(window, cx)
        });
        done.unwrap()
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        self.cx
            .simulate_window_resize(self.window, size(px(width), px(height)));
        self.at(|_, _| ());
    }

    pub fn hear(&mut self, update: Update) {
        assert!(self.updates.send(update).is_ok());
        self.settle();
    }

    /// Everything that moves gets where it is going.
    pub fn settle(&mut self) {
        self.at(|_, _| ());
        self.cx.executor().advance_clock(Duration::from_secs(3));
        self.at(|window, cx| window.simulate_next_frame(cx));
    }

    /// Lets the time go as it does before a screen, and counts how many times
    /// the window has asked for the next frame.
    pub fn wait(&mut self, ms: u64) -> usize {
        const FRAME: u64 = 20;
        // It goes away by the real clock, so on a slow computer its frames
        // would be taken for ours.
        self.at(|_, cx| {
            let bar = &mut Theme::global_mut(cx).scrollbar;
            let at_once = ScrollbarMotion::default().with_idle(Duration::ZERO);
            *bar = bar.clone().with_motion(at_once.with_exit(Duration::ZERO));
        });
        let mut asked = 0;
        for _ in 0..ms / FRAME {
            self.cx
                .executor()
                .advance_clock(Duration::from_millis(FRAME));
            let frames = self.at(|window, cx| window.simulate_next_frame(cx));
            asked += usize::from(frames > 0);
        }
        asked
    }

    pub fn page(&mut self, channel: u8, messages: Vec<Message>, whole: bool) {
        self.hear(Update::Page {
            channel: channel_id(channel),
            messages,
            whole,
            part: Part::Last,
        });
    }

    pub fn message(&mut self, message: Message) {
        let channel = channel_id(1);
        self.hear(Update::Message {
            channel,
            message,
            new: true,
        });
    }

    /// Everything the window has asked for since the last time.
    /// Without telling the friends that the person types: that comes with
    /// almost every key.
    pub fn orders(&mut self) -> Vec<Command> {
        let mut orders = self.all_orders();
        orders.retain(|order| !matches!(order, Command::Typing(_) | Command::Monitor(_)));
        orders
    }

    pub fn all_orders(&mut self) -> Vec<Command> {
        self.cx.run_until_parked();
        std::iter::from_fn(|| self.commands.try_recv().ok()).collect()
    }

    pub fn click(&mut self, id: impl Into<ElementId>) {
        self.at(|window, cx| window.click(id, cx));
    }

    /// Goes down the page of the settings until the whole of this is seen, and
    /// presses it.
    pub fn reach(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        for _ in 0..20 {
            let end = self.see("options").unwrap().bounds().bottom();
            let found = self.see(id.clone()).expect("it is not on this page");
            if found.bounds().bottom() < end {
                return self.click(id);
            }
            self.at(|window, cx| {
                let wheel = ScrollEvent {
                    position: window.find("options").bounds().center(),
                    delta: ScrollDelta::Pixels(point(px(0.), px(-150.))),
                    ..Default::default()
                };
                window.dispatch_event(wheel.to_platform_input(), cx);
            });
        }
        panic!("the page has no end: {id:?}");
    }

    /// Opens the settings if they are not before the eyes yet.
    pub fn open_tab(&mut self, tab: usize) {
        if self.see("options").is_none() {
            self.click("settings");
            self.settle();
        }
        self.click(("tab", tab));
        self.settle();
    }

    /// As somebody does who is used to opening files this way.
    pub fn double_click(&mut self, id: impl Into<ElementId>) {
        let place = self.see(id).expect("not drawn").bounds().center();
        self.click_at(place, 1);
        self.click_at(place, 2);
    }

    /// `count` is 2 for the second one of a double click.
    pub fn click_at(&mut self, position: Point<Pixels>, click_count: usize) {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        let mut window = VisualTestContext::from_window(self.window, self.cx);
        window.simulate_event(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        });
        window.simulate_event(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        });
        self.at(|_, _| ());
    }

    pub fn hover(&mut self, id: impl Into<ElementId>) {
        self.at(|window, cx| window.hover(id, cx));
    }

    pub fn right_click(&mut self, id: impl Into<ElementId>) {
        self.at(|window, cx| window.right_click(id, cx));
        self.at(|_, _| ());
    }

    /// Moves the mouse there and does not press.
    pub fn point(&mut self, x: f32, y: f32) {
        VisualTestContext::from_window(self.window, self.cx).simulate_mouse_move(
            point(px(x), px(y)),
            None,
            Modifiers::default(),
        );
        self.at(|_, _| ());
    }

    /// Turns the wheel over it. More than zero is away from the person.
    pub fn wheel(&mut self, id: impl Into<ElementId>, lines: f32) {
        self.at(|window, cx| {
            let wheel = ScrollEvent {
                position: window.find(id).bounds().center(),
                delta: ScrollDelta::Lines(point(0., lines)),
                ..Default::default()
            };
            window.dispatch_event(wheel.to_platform_input(), cx);
        });
    }

    /// Presses, moves so far to the right and lets go.
    pub fn pull(&mut self, from: Point<Pixels>, right: f32) {
        let to = point(from.x + px(right), from.y);
        let (left, modifiers) = (MouseButton::Left, Modifiers::default());
        let mut window = VisualTestContext::from_window(self.window, self.cx);
        window.simulate_mouse_down(from, left, modifiers);
        for part in [0.3, 0.7, 1.] {
            let on_the_way = point(from.x + px(right * part), from.y);
            window.simulate_mouse_move(on_the_way, left, modifiers);
        }
        window.simulate_mouse_up(to, left, modifiers);
        self.at(|_, _| ());
    }

    /// Presses one thing and lets it go over another.
    pub fn carry(&mut self, what: impl Into<ElementId>, there: impl Into<ElementId>) {
        let place = |desk: &mut Self, id| desk.see(id).expect("not drawn").bounds().center();
        let from = place(self, what.into());
        let to = place(self, there.into());
        let (left, modifiers) = (MouseButton::Left, Modifiers::default());
        let mut window = VisualTestContext::from_window(self.window, self.cx);
        window.simulate_mouse_down(from, left, modifiers);
        for part in [0.3, 0.7, 1.] {
            let on_the_way = point(
                from.x + (to.x - from.x) * part,
                from.y + (to.y - from.y) * part,
            );
            window.simulate_mouse_move(on_the_way, left, modifiers);
        }
        window.simulate_mouse_up(to, left, modifiers);
        self.at(|_, _| ());
    }

    /// Drops files from another program on it.
    pub fn drop_files(&mut self, id: impl Into<ElementId>, files: &[&str]) {
        let position = self.see(id).expect("not drawn").bounds().center();
        let paths = ExternalPaths(files.iter().map(PathBuf::from).collect());
        let mut window = VisualTestContext::from_window(self.window, self.cx);
        window.simulate_event(FileDropEvent::Entered { position, paths });
        window.simulate_event(FileDropEvent::Submit { position });
        self.at(|_, _| ());
    }

    /// Whether it cannot be pressed now.
    pub fn is_off(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        Some(self.see(id)?.disabled().unwrap_or(false))
    }

    /// Clicks a menu item or a field by what is written on it.
    pub fn click_label(&mut self, label: &str) {
        let place = self.at(|window, _| {
            // A menu lies over buttons that say the same.
            let mut found = window.find_all_by_label(label).into_iter();
            let found = found.rfind(|found| found.visible());
            found.expect("nothing says that").bounds().center()
        });
        VisualTestContext::from_window(self.window, self.cx)
            .simulate_click(place, Modifiers::default());
    }

    pub fn write(&mut self, text: &str) {
        self.at(|window, cx| window.input(text, cx));
    }

    pub fn press(&mut self, key: &str) {
        self.at(|window, cx| window.press(key, cx));
    }

    pub fn see(&mut self, id: impl Into<ElementId>) -> Option<ElementSnapshot> {
        self.at(|window, _| window.try_find(id))
    }

    pub fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let found = self.see(id)?;
        found.label().map(ToString::to_string)
    }

    pub fn sees_label(&mut self, label: &str) -> bool {
        self.at(|window, _| window.try_find_by_label(label).is_some())
    }

    /// Whether this one of several is chosen.
    pub fn is_chosen(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        self.see(id)?.selected()
    }

    /// What is written in the field for messages.
    pub fn field(&mut self) -> String {
        self.at(|window, _| {
            let field = window.find_by_label("Сообщение");
            field.value().unwrap_or_default().to_string()
        })
    }
}

pub fn id(kind: &'static str, hash: [u8; 32]) -> ElementId {
    (kind, u64::from_be_bytes(hash[..8].try_into().unwrap())).into()
}

pub fn user(n: u8) -> UserId {
    UserId([n; 32])
}

pub fn channel_id(n: u8) -> ChannelId {
    ChannelId(EventId([n; 32]))
}

pub fn person(n: u8, name: &str) -> Person {
    Person {
        id: user(n),
        name: name.into(),
        role: Role::Member,
        suspended: false,
        online: true,
        avatar: None,
        look: None,
        is_under_us: false,
    }
}

pub fn group() -> Group {
    let channel = |n, name: &str| Channel {
        id: channel_id(n),
        name: name.into(),
        look: ChannelLook::default(),
        muted: false,
    };
    Group {
        name: "Наши".into(),
        me: user(ME),
        channels: vec![channel(1, "общий"), channel(2, "игры")],
        rooms: vec![],
        people: vec![person(ME, "Аня"), person(BORYA, "Боря")],
        standing: Standing::Member,
        gone: vec![],
        can: Rights::OF_EVERYONE,
        roles: vec![],
        everyone: Rights::OF_EVERYONE,
        founder: None,
        computers: vec![Computer {
            is_this: true,
            is_online: true,
            ..computer(ME, "Windows")
        }],
    }
}

/// It is not here, and it is not online.
pub fn computer(n: u8, name: &str) -> Computer {
    Computer {
        device: device(n),
        name: Some(name.into()),
        added_ms: NOON,
        is_this: false,
        is_online: false,
    }
}

/// Anya becomes an admin.
pub fn crown(group: &mut Group) {
    group.people[0].role = Role::Admin;
    group.can = Rights::ALL;
}

/// The same people, and Anya leads them.
pub fn led_by_me() -> Group {
    let mut group = group();
    crown(&mut group);
    group
}

/// Two voice rooms, and nobody is there yet.
pub fn open_rooms(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open_group(cx);
    desk.hear(Update::Group(with_rooms()));
    desk.hear(Update::Voice(voice(vec![])));
    desk.orders();
    desk
}

pub const FIRE: u8 = 11;
pub const GAMES: u8 = 12;
pub const VASYA: u8 = 3;

pub fn with_rooms() -> Group {
    let room = |n, name: &str| Room {
        id: channel_id(n),
        name: name.into(),
        look: ChannelLook::default(),
    };
    let mut group = group();
    group.rooms = vec![room(FIRE, "Костёр"), room(GAMES, "Рейд")];
    group.people.push(person(VASYA, "Вася"));
    group
}

/// The one of this person that has such a number.
pub fn device(n: u8) -> DeviceId {
    DeviceId([n; 32])
}

pub fn seat(room: u8, who: u8) -> Seat {
    Seat {
        room: channel_id(room),
        user: user(who),
        device: device(who),
        muted: false,
        deaf: false,
        shows: None,
    }
}

pub fn voice(seats: Vec<Seat>) -> Voice {
    Voice {
        device: device(ME),
        muted: false,
        deaf: false,
        seats,
    }
}

pub fn row(message: &Message) -> ElementId {
    id("message", message.id.0)
}

pub fn top(desk: &mut Desk, message: &Message) -> f32 {
    f32::from(desk.see(row(message)).expect("not drawn").bounds().top())
}

/// More than fits on the screen.
pub fn many(count: u64) -> Vec<Message> {
    (0..count)
        .map(|n| said(BORYA, n * 10, &format!("сообщение {n}")))
        .collect()
}

pub fn scroll(desk: &mut Desk, points: f32) {
    let delta = ScrollDelta::Pixels(point(px(0.), px(points)));
    desk.at(|window, cx| {
        let place = window.find("channel-name").bounds().center() + point(px(0.), px(300.));
        window.dispatch_event(
            ScrollEvent {
                position: place,
                delta,
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
    });
}

/// `minute` is counted from noon.
pub fn said(author: u8, minute: u64, text: &str) -> Message {
    let mut hash = [author; 32];
    hash[..8].copy_from_slice(&minute.to_be_bytes());
    Message {
        id: EventId(hash),
        author: user(author),
        at: Hlc {
            ms: NOON + minute * 60_000,
            c: 0,
        },
        text: Some(text.into()),
        edited: false,
        reply: None,
        files: vec![],
        reactions: vec![],
        names: vec![],
        to_me: false,
    }
}

pub fn unread(messages: usize) -> Unread {
    Unread {
        messages,
        mentions: 0,
    }
}

/// How many there are in the corner.
pub fn notices(desk: &mut Desk) -> usize {
    desk.at(|window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.notifications(cx).len()
    })
}
