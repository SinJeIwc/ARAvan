//! The strip over a game: the same camels, over somebody else's window.
//!
//! A game takes the whole screen, and the main window is then somewhere
//! behind it. The strip is a second window that holds nothing but the
//! caravan, so a person who is playing still sees who of their friends is
//! talking. It is not a screen of the program: there is nothing to press on
//! it, and clicks go straight through to the game.

use std::collections::HashMap;

use aravan_protocol::{ChannelId, DeviceId, UserId};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, Entity, Global, Pixels, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, point, px, size,
};

use crate::guise::Guise;
use crate::link::{Person, Update, Voice};
use crate::scene::{Landscape, Walker};

/// By this name the program finds its own strip among the windows of the
/// system. The system is then asked to let clicks through it and to keep it
/// out of screen capture, and for that the window has to be found first.
pub const STRIP_TITLE: &str = "ARAvan strip";

/// Wide enough for a few camels and no taller than a line of notice.
const WIDE: f32 = 620.;
const TALL: f32 = 96.;
/// A hair above the very edge of the screen, so the strip does not look glued
/// to it.
const ABOVE_THE_EDGE: f32 = 8.;

/// Where the strip stands: along the bottom edge of the screen, in the middle
/// of it. The middle of the screen is where a game lives and where the
/// crosshair is, so the camels walk as low as they can: the strip is not a
/// thing to look at, it is a thing to glance at.
///
/// The screen comes in rather than being asked for here, so that the place
/// can be counted without one.
fn down_at_the_bottom(screen: Option<Bounds<Pixels>>) -> Bounds<Pixels> {
    let size = size(px(WIDE), px(TALL));
    // Without a screen there is nothing to measure against. The corner will do
    // until the system says otherwise: it is at least not the crosshair.
    let Some(screen) = screen else {
        return Bounds {
            origin: point(px(0.), px(0.)),
            size,
        };
    };
    let middle = screen.origin.x + (screen.size.width - size.width) / 2.;
    let bottom = screen.origin.y + screen.size.height - size.height - px(ABOVE_THE_EDGE);
    Bounds {
        origin: point(middle, bottom),
        size,
    }
}

pub fn strip_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(down_at_the_bottom(
            cx.primary_display().map(|display| display.bounds()),
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(STRIP_TITLE.into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        // A pop-up has no place among the windows a person switches between,
        // and it must never take the game's focus away.
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        show: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    }
}

/// What the program does to the strip once the system knows about it. On
/// Windows that is: let clicks through to the game, stay over everything and
/// keep out of screen capture. The screens know of no system, so the program
/// leaves this here when it starts, and the window only says when to do it.
#[derive(Clone, Copy)]
pub struct Dress(pub fn(&mut App));

impl Global for Dress {}

/// Whether there is anybody to dress the strip. Where there is not, the
/// strip is not opened at all: clicks would stop at it instead of reaching
/// the game, and friends would see it in a shown screen. So far only Windows
/// leaves a dresser here.
pub fn can_dress(cx: &App) -> bool {
    cx.has_global::<Dress>()
}

/// Asks the program to dress the strip. Does nothing where nobody left
/// anything here, which is every test and every system but Windows.
pub fn dress(cx: &mut App) {
    if let Some(dress) = cx.try_global::<Dress>().copied() {
        (dress.0)(cx);
    }
}

/// What the strip knows. It hears the same news the window does and keeps
/// only what the camels need.
pub struct Strip {
    landscape: Entity<Landscape>,
    /// Those of the group, with the colours they chose.
    people: Vec<Person>,
    /// The room this computer sits in, and who else is there.
    voice: Option<Voice>,
    /// Which computer belongs to whom, to turn loudness into a camel.
    whose: HashMap<DeviceId, UserId>,
}

impl Strip {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Strip {
        Strip {
            landscape: cx.new(|cx| Landscape::strip(window, cx)),
            people: Vec::new(),
            voice: None,
            whose: HashMap::new(),
        }
    }

    /// Which room this computer is in, or `None` when it is in none. The
    /// program opens and closes the strip by this.
    pub fn room(&self) -> Option<ChannelId> {
        Some(self.voice.as_ref()?.own()?.room)
    }

    pub fn hear(&mut self, update: &Update, cx: &mut Context<Self>) {
        match update {
            Update::Group(group) => {
                self.people.clone_from(&group.people);
                self.gather(cx);
            }
            Update::Voice(voice) => {
                self.voice = Some(voice.clone());
                self.whose = voice.seats.iter().map(|s| (s.device, s.user)).collect();
                self.gather(cx);
            }
            Update::Loud(voices) => {
                let whose = &self.whose;
                let said = |(device, loud): &(DeviceId, f32)| Some((*whose.get(device)?, *loud));
                let said: Vec<_> = voices.iter().filter_map(said).collect();
                self.landscape
                    .update(cx, |landscape, cx| landscape.speak(&said, cx));
            }
            _ => {}
        }
    }

    /// Only those who sit in the same room walk here: over a game the strip
    /// answers one question, and that is who is talking right now.
    fn gather(&mut self, cx: &mut Context<Self>) {
        let Some(voice) = &self.voice else { return };
        let Some(own) = voice.own() else {
            return self
                .landscape
                .update(cx, |landscape, cx| landscape.walk(Vec::new(), cx));
        };
        let here: Vec<_> = voice.seats.iter().filter(|s| s.room == own.room).collect();
        let walker = |seat: &&crate::link::Seat| {
            let person = self.people.iter().find(|p| p.id == seat.user)?;
            Some(Walker {
                id: person.id,
                name: person.name.clone(),
                rug: Guise::new(person.id, person.look.as_ref()).own(),
            })
        };
        let walkers: Vec<_> = here.iter().filter_map(walker).collect();
        self.landscape
            .update(cx, |landscape, cx| landscape.walk(walkers, cx));
    }
}

impl Render for Strip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.landscape.clone())
    }
}

#[cfg(test)]
mod tests {
    use aravan_protocol::Role;
    use gpui_kit::{TestAppContext, size};

    use super::*;
    use crate::link::Seat;

    fn user(n: u8) -> UserId {
        UserId([n; 32])
    }

    fn device(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    fn person(n: u8, name: &str) -> Person {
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

    fn seat(room: u8, who: u8) -> Seat {
        Seat {
            room: ChannelId(aravan_protocol::EventId([room; 32])),
            user: user(who),
            device: device(who),
            muted: false,
            deaf: false,
            shows: None,
        }
    }

    fn voice(seats: Vec<Seat>) -> Voice {
        Voice {
            device: device(1),
            muted: false,
            deaf: false,
            seats,
        }
    }

    struct Strung<'a> {
        cx: &'a mut TestAppContext,
        strip: Entity<Strip>,
    }

    fn strung(cx: &mut TestAppContext) -> Strung<'_> {
        let window = cx.open_window(size(px(WIDE), px(TALL)), Strip::new);
        let strip = window.root(cx).unwrap();
        Strung { cx, strip }
    }

    impl Strung<'_> {
        fn hear(&mut self, update: Update) {
            self.strip
                .update(self.cx, |strip, cx| strip.hear(&update, cx));
            self.cx.run_until_parked();
        }

        /// Who walks the strip.
        fn walking(&mut self) -> Vec<UserId> {
            self.strip.read_with(self.cx, |strip, cx| {
                let landscape = strip.landscape.read(cx);
                landscape
                    .caravan()
                    .camels
                    .iter()
                    .map(|one| one.id)
                    .collect()
            })
        }
    }

    /// Over a game the strip answers one question: who of those sitting with
    /// me is talking. Friends in other rooms have no business here.
    #[gpui_kit::test]
    fn only_the_room_walks(cx: &mut TestAppContext) {
        let mut strung = strung(cx);
        strung.strip.update(strung.cx, |strip, _| {
            strip.people = vec![person(1, "Я"), person(2, "Боря"), person(3, "Вася")];
        });
        strung.hear(Update::Voice(voice(vec![
            seat(7, 1),
            seat(7, 2),
            seat(8, 3),
        ])));
        let walking = strung.walking();
        assert!(walking.contains(&user(1)), "я сижу здесь");
        assert!(walking.contains(&user(2)), "и Боря здесь");
        assert!(!walking.contains(&user(3)), "а Вася в другой комнате");
    }

    /// The middle of the screen is the crosshair, and the strip used to open
    /// right on it. It belongs at the bottom edge, where it covers nothing
    /// that is played.
    #[test]
    fn the_strip_stands_at_the_bottom_of_the_screen() {
        // A second screen to the right of the first one, so that a place
        // counted from zero instead of from the screen would be caught.
        for origin in [point(px(0.), px(0.)), point(px(1920.), px(-120.))] {
            let screen = Bounds {
                origin,
                size: size(px(1920.), px(1080.)),
            };
            let bounds = down_at_the_bottom(Some(screen));
            assert_eq!(bounds.size, size(px(WIDE), px(TALL)), "as wide as planned");
            let gap = screen.origin.y + screen.size.height - (bounds.origin.y + bounds.size.height);
            assert_eq!(gap, px(ABOVE_THE_EDGE), "it lies on the bottom edge");
            let left = bounds.origin.x - screen.origin.x;
            let right = screen.origin.x + screen.size.width - (bounds.origin.x + bounds.size.width);
            assert_eq!(left, right, "and in the middle from side to side");
            let middle = screen.origin.y + screen.size.height / 2.;
            assert!(bounds.origin.y > middle, "nowhere near the crosshair");
        }
        // Nothing is known about the screen, and the place is still a place.
        assert_eq!(down_at_the_bottom(None).size, size(px(WIDE), px(TALL)));
    }

    /// Sitting nowhere, there is nothing to show.
    #[gpui_kit::test]
    fn out_of_a_room_nobody_walks(cx: &mut TestAppContext) {
        let mut strung = strung(cx);
        strung.strip.update(strung.cx, |strip, _| {
            strip.people = vec![person(2, "Боря")];
        });
        strung.hear(Update::Voice(voice(vec![seat(7, 2)])));
        assert!(strung.walking().is_empty(), "этот компьютер не в комнате");
        assert_eq!(strung.strip.read_with(strung.cx, |s, _| s.room()), None);
    }
}
