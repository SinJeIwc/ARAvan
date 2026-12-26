//! A voice room: who is there and who speaks. It is a view of its own, because
//! it is drawn thirty times a second while somebody talks, and the messages
//! need not be.

mod guests;
mod hold;
mod meter;
mod picker;
mod sound;
mod stage;
mod tiles;
mod volume;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use aravan_protocol::{ChannelId, DeviceId, UserId};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, ElementId, Entity, EventEmitter, FocusHandle, Rems, SharedString, Subscription, Task,
    Window,
};
use tokio::sync::mpsc::UnboundedSender;

use self::guests::Guests;
use self::meter::Meter;
use self::picker::{Manner, Picker};
pub use self::sound::{Event as SoundEvent, SoundPanel};
pub use self::stage::{Event as StageEvent, Size, Stage};
pub use self::tiles::ground;
use self::volume::Knob;
use crate::faces::Faces;
use crate::guise::{Arena, Layer};
use crate::link::{Command, Group, Room, Seat, Sound, Update, Viewer, Voice};
use crate::look;
use crate::motion::{Moments, Motion};
use crate::scene::Landscape;
use crate::words;

/// Of the column beside the messages, and of the strip over them.
pub const WIDTH: f32 = 250.;
pub const STRIP: f32 = 96.;

/// In a narrower window the room is a strip.
const BESIDE: Rems = Rems(1000. / 15.);

pub fn is_beside(window: &Window) -> bool {
    window.viewport_size().width > BESIDE.to_pixels(window.rem_size())
}

/// As often as the landscape moves.
const FRAME: Duration = Duration::from_micros(33_400);

pub enum Event {
    /// Another room is open, or none.
    Moved,
    /// The person wants to see the settings of sound.
    Sound,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Moment {
    Opened,
    Came(DeviceId),
    Left(DeviceId),
}

struct Tile {
    seat: Seat,
    /// They have left, and the others take their place.
    gone: bool,
}

pub struct RoomView {
    commands: UnboundedSender<Command>,
    faces: Entity<Faces>,
    landscape: Entity<Landscape>,
    me: UserId,
    names: HashMap<UserId, SharedString>,
    guests: Guests,
    rooms: Vec<Room>,
    voice: Option<Voice>,
    open: Option<ChannelId>,
    /// We are on the way there: it takes time to wake a headset.
    entering: Option<ChannelId>,
    tiles: Vec<Tile>,
    meters: HashMap<DeviceId, Meter>,
    volumes: HashMap<UserId, f32>,
    knob: Option<Knob>,
    /// The person chooses what to show.
    picker: Option<Entity<Picker>>,
    manner: Manner,
    viewers: Vec<Viewer>,
    /// Whose screen we watch.
    watched: Option<DeviceId>,
    /// That screen, when it is small.
    stage: Option<Entity<Stage>>,
    chosen: Option<Sound>,
    sound: Entity<SoundPanel>,
    /// The button to talk is held.
    talks: bool,
    focus: FocusHandle,
    moments: Moments<Moment>,
    /// Runs while somebody speaks.
    clock: Option<Task<()>>,
    before: Instant,
    _watching: Vec<Subscription>,
    #[cfg(test)]
    pub(crate) drawn: usize,
}

impl EventEmitter<Event> for RoomView {}

impl RoomView {
    pub fn new(
        commands: UnboundedSender<Command>,
        faces: Entity<Faces>,
        landscape: Entity<Landscape>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> RoomView {
        let focus = cx.focus_handle().tab_stop(true);
        let watching = vec![
            // Whoever has the focus now hears that the key is let go, not we.
            cx.on_blur(&focus, window, |this, _, cx| this.talk(false, cx)),
            cx.observe(&faces, |_, _, cx| cx.notify()),
            // In the same frames, or the window would be drawn twice as often.
            cx.observe(&landscape, |this, _, cx| {
                if this.clock.is_some() {
                    this.step(cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                // The mouse may be let go over another window.
                if !window.is_window_active() {
                    this.talk(false, cx);
                    this.sound.read(cx).stop_asking();
                }
            }),
        ];
        let sound = cx.new(|cx| SoundPanel::new(commands.clone(), cx));
        RoomView {
            commands,
            faces,
            landscape,
            me: UserId([0; 32]),
            names: HashMap::new(),
            guests: Guests::default(),
            rooms: vec![],
            voice: None,
            open: None,
            entering: None,
            tiles: vec![],
            meters: HashMap::new(),
            volumes: HashMap::new(),
            knob: None,
            picker: None,
            manner: Manner::default(),
            viewers: vec![],
            watched: None,
            stage: None,
            chosen: None,
            sound,
            talks: false,
            focus,
            moments: Moments::default(),
            clock: None,
            before: cx.background_executor().now(),
            _watching: watching,
            #[cfg(test)]
            drawn: 0,
        }
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }

    fn name_of(&self, user: UserId) -> SharedString {
        let name = self.names.get(&user).cloned();
        name.unwrap_or_else(|| words::group::UNKNOWN.into())
    }

    /// The room in which this computer sits.
    pub fn own(&self) -> Option<ChannelId> {
        Some(self.voice.as_ref()?.own()?.room)
    }

    /// The room before the eyes.
    pub fn shown(&self) -> Option<ChannelId> {
        self.open
    }

    /// Who shows a screen that we may watch, and whether it has sound.
    pub fn show_of(&self, device: DeviceId) -> Option<(SharedString, bool)> {
        let voice = self.voice.as_ref()?;
        let own = voice.own()?.room;
        let mut seats = voice.seats.iter();
        let seat = seats.find(|seat| seat.device == device && seat.room == own)?;
        Some((self.name_of(seat.user), seat.shows?.sound))
    }

    /// A small screen has its place here.
    pub fn give_stage(
        &mut self,
        watched: Option<DeviceId>,
        small: Option<Entity<Stage>>,
        cx: &mut Context<Self>,
    ) {
        (self.watched, self.stage) = (watched, small);
        cx.notify();
    }

    pub fn sound(&self) -> &Entity<SoundPanel> {
        &self.sound
    }

    // ---------- news ----------

    pub fn regroup(&mut self, group: &Group, cx: &mut Context<Self>) {
        self.me = group.me;
        let names = group.people.iter();
        let names = names.map(|person| (person.id, person.name.clone().into()));
        self.names = names.collect();
        self.guests.meet(group, cx.background_executor().now());
        self.rooms.clone_from(&group.rooms);
        if self.open.is_some_and(|open| !self.is_room(open)) {
            self.show(self.own().filter(|own| self.is_room(*own)), cx);
        }
        cx.notify();
    }

    fn is_room(&self, id: ChannelId) -> bool {
        self.rooms.iter().any(|room| room.id == id)
    }

    pub fn hear(&mut self, update: &Update, cx: &mut Context<Self>) {
        self.sound.update(cx, |sound, cx| sound.hear(update, cx));
        match update {
            Update::Sound { chosen, .. } => {
                self.chosen = Some(chosen.clone());
                self.let_go(cx);
            }
            Update::Voice(voice) => self.seat(voice.clone(), cx),
            Update::Loud(voices) => self.listen(voices, cx),
            Update::Volumes(volumes) => self.volumes.clone_from(volumes),
            Update::Viewers(viewers) => self.viewers.clone_from(viewers),
            Update::Screens(found) => {
                if let Some(picker) = &self.picker {
                    picker.update(cx, |picker, cx| picker.hear(found.clone(), cx));
                }
                return;
            }
            Update::Failed { draft: None, .. } => self.entering = None,
            _ => return,
        }
        cx.notify();
    }

    fn seat(&mut self, voice: Voice, cx: &mut Context<Self>) {
        let before = self.own();
        let last = self.voice.replace(voice);
        let first = last.is_none();
        if let Some(last) = last {
            let now = cx.background_executor().now();
            self.guests.remember(&last.seats, now);
        }
        let own = self.own();
        if own.is_some() && own == self.entering {
            self.entering = None;
        }
        if own.is_some() && own != before {
            self.show(own, cx);
        } else if first && self.open.is_none() {
            self.show(self.liveliest(), cx);
        }
        self.arrange(cx);
        let seats = self.voice.iter().flat_map(|voice| &voice.seats);
        let ours = seats.filter(|seat| Some(seat.room) == own);
        let heard: Vec<_> = ours.map(|seat| seat.device).collect();
        self.meters.retain(|device, _| heard.contains(device));
        self.let_go(cx);
        self.show_level(cx);
        self.tell_the_caravan(cx);
    }

    /// The button may be gone while it is held.
    fn let_go(&mut self, cx: &mut Context<Self>) {
        if !self.has_to_hold() {
            self.talk(false, cx);
        }
    }

    fn show_level(&self, cx: &mut Context<Self>) {
        let own = self.voice.as_ref().filter(|voice| voice.own().is_some());
        let level = own.map(|voice| self.loudness(voice.device));
        self.sound
            .update(cx, |sound, cx| sound.show_level(level, cx));
    }

    /// Where friends are already.
    fn liveliest(&self) -> Option<ChannelId> {
        let seats = &self.voice.as_ref()?.seats;
        let crowd = |room: &Room| seats.iter().filter(|seat| seat.room == room.id).count();
        let rooms = self.rooms.iter().filter(|room| crowd(room) > 0);
        // The first of equals, as the list has them.
        rooms
            .rev()
            .max_by_key(|room| crowd(room))
            .map(|room| room.id)
    }

    fn seats_in(&self, room: Option<ChannelId>) -> Vec<Seat> {
        let seats = self.voice.iter().flat_map(|voice| &voice.seats);
        seats
            .filter(|seat| Some(seat.room) == room)
            .cloned()
            .collect()
    }

    /// Whoever was here keeps their place, and the new ones come after them.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let mut seats = self.seats_in(self.open);
        let mut came = vec![];
        for tile in &mut self.tiles {
            let device = tile.seat.device;
            match seats.iter().position(|seat| seat.device == device) {
                Some(at) => {
                    let seat = seats.remove(at);
                    tile.seat = seat;
                    if std::mem::take(&mut tile.gone) {
                        came.push(tile.seat.clone());
                    }
                }
                None if !tile.gone => {
                    tile.gone = true;
                    self.moments.begin(Moment::Left(device), cx);
                }
                None => {}
            }
        }
        for seat in seats {
            came.push(seat.clone());
            self.tiles.push(Tile { seat, gone: false });
        }
        let faces = self.faces.read(cx);
        let now = cx.background_executor().now();
        for seat in came {
            self.moments.begin(Moment::Came(seat.device), cx);
            if self.guests.is_new(&seat, now) {
                let (guise, arena) = (faces.guise(seat.user), Arena::Tile(seat.device));
                faces.finery().plays().greet(arena, &guise, cx);
            }
        }
        self.forget_the_gone(cx);
    }

    fn forget_the_gone(&mut self, cx: &Context<Self>) {
        let moments = &self.moments;
        self.tiles.retain(|tile| {
            let left = Moment::Left(tile.seat.device);
            !tile.gone || moments.since(&left, cx).is_some()
        });
    }

    // ---------- which one ----------

    pub fn open(&mut self, room: ChannelId, cx: &mut Context<Self>) {
        self.show(Some(room), cx);
    }

    /// The own one cannot be lost out of sight.
    fn close(&mut self, cx: &mut Context<Self>) {
        self.show(self.own().filter(|own| Some(*own) != self.open), cx);
    }

    fn show(&mut self, room: Option<ChannelId>, cx: &mut Context<Self>) {
        if self.open == room {
            return;
        }
        if self.open.is_none() {
            self.moments.begin(Moment::Opened, cx);
        }
        self.open = room;
        self.let_go(cx);
        self.knob = None;
        let seats = self.seats_in(room).into_iter();
        self.tiles = seats.map(|seat| Tile { seat, gone: false }).collect();
        cx.emit(Event::Moved);
        cx.notify();
    }

    pub fn enter(&mut self, room: ChannelId, cx: &mut Context<Self>) {
        if self.own() != Some(room) && self.entering != Some(room) {
            self.entering = Some(room);
            self.send(Command::Enter(room));
            cx.notify();
        }
    }

    fn leave(&mut self) {
        self.entering = None;
        self.send(Command::Leave);
    }

    // ---------- who speaks ----------

    fn listen(&mut self, voices: &[(DeviceId, f32)], cx: &mut Context<Self>) {
        let still = self.motion(cx) == Motion::Still;
        for (device, loudness) in voices {
            let meter = self.meters.entry(*device).or_default();
            meter.hear(*loudness);
            if still {
                meter.arrive();
            }
        }
        match still {
            true => self.show_level(cx),
            false => self.wake(cx),
        }
    }

    fn motion(&self, cx: &Context<Self>) -> Motion {
        look::taste(cx).motion.allowed(cx)
    }

    fn loudness(&self, device: DeviceId) -> f32 {
        self.meters.get(&device).map_or(0., Meter::value)
    }

    fn wake(&mut self, cx: &mut Context<Self>) {
        if self.clock.is_some() || self.meters.values().all(Meter::is_quiet) {
            return;
        }
        self.before = cx.background_executor().now();
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(FRAME).await;
                if !this.update(cx, Self::tick).unwrap_or(false) {
                    return;
                }
            }
        }));
    }

    /// Returns whether to go on.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        // Otherwise the landscape has called already.
        if !self.landscape.read(cx).is_moving() {
            self.step(cx);
        }
        let goes_on = !self.meters.values().all(Meter::is_quiet);
        if !goes_on {
            self.clock = None;
        }
        goes_on
    }

    fn step(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let passed = (now - self.before).min(FRAME * 4).as_secs_f32();
        self.before = now;
        for meter in self.meters.values_mut() {
            meter.step(passed);
        }
        self.show_level(cx);
        self.tell_the_caravan(cx);
        if self.open.is_some() && self.open == self.own() {
            cx.notify();
        }
    }

    fn tell_the_caravan(&self, cx: &mut Context<Self>) {
        let seats = self.voice.iter().flat_map(|voice| &voice.seats);
        let voices = seats.map(|seat| (seat.user, self.loudness(seat.device)));
        let voices: Vec<_> = voices.filter(|(_, loudness)| *loudness > 0.).collect();
        self.landscape
            .update(cx, |landscape, cx| landscape.speak(&voices, cx));
    }
}

/// A stable name for an element that belongs to a computer.
fn id(kind: &'static str, hash: &[u8; 32]) -> ElementId {
    let mut start = [0; 8];
    start.copy_from_slice(&hash[..8]);
    (kind, u64::from_be_bytes(start)).into()
}

impl Render for RoomView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.drawn += 1;
        }
        self.moments.go_on(window, cx);
        self.faces.read(cx).finery().begin(Layer::Room, true);
        self.forget_the_gone(cx);
        match is_beside(window) {
            true => self.column(window, cx),
            false => self.strip(window, cx),
        }
    }
}
