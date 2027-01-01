//! Friends who are online walk across the landscape one after another.

use std::f32::consts::TAU;

use aravan_protocol::UserId;
use gpui_kit::{Hsla, rgb};

/// Measures here are in pixels.
pub(super) const LARGEST: f32 = 34.;
const MARGIN: f32 = 4.;
/// How fast a camel starts to hop and what pulls it back.
const LEAP: f32 = 150.;
const GRAVITY: f32 = 700.;
/// How long it takes to chew once.
const BITE: f32 = 0.3;
/// How long the name over a camel takes to come out and to go away again.
const NAMING: f32 = 0.2;
/// How high the loudest voice lifts a camel, and from where on it is speech.
const SPEECH: f32 = 7.;
const SPEAKS: f32 = 0.12;

pub struct Walker {
    pub id: UserId,
    pub name: String,
    pub rug: Hsla,
}

/// All friends see a person's rug in the same colour.
pub fn rug(user: UserId) -> Hsla {
    const RUGS: [u32; 8] = [
        0xff7aa8, 0x6f9bff, 0xff9a4c, 0x46c7b2, 0xb79cff, 0x3fcf9f, 0xff9fb8, 0x5fd6ea,
    ];
    rgb(RUGS[usize::from(user.0[0]) % RUGS.len()]).into()
}

#[derive(Default)]
pub(crate) struct Caravan {
    /// The first of them leads and is on the right.
    pub(crate) camels: Vec<Camel>,
    left: f32,
    width: f32,
}

pub(crate) struct Camel {
    pub(crate) id: UserId,
    /// What the friend is called, to write over the camel while they talk.
    name: String,
    /// How far the name has come out, from 0 to 1.
    shown: f32,
    pub(super) rug: Hsla,
    pub(super) x: f32,
    pub(super) step: f32,
    /// How high it is and how fast it goes up.
    height: f32,
    speed: f32,
    /// Seconds left to chew.
    chewing: f32,
    /// The friend is typing, so it goes on chewing.
    busy: bool,
    /// How loud the friend speaks.
    loud: f32,
    /// The friend has left, so the camel falls behind.
    leaving: bool,
}

impl Camel {
    pub(crate) fn height(&self) -> f32 {
        self.height + SPEECH * self.loud
    }

    fn is_busy(&self) -> bool {
        self.busy || self.loud > SPEAKS
    }

    /// The name belongs over a camel whose friend talks, and nowhere else.
    fn naming(&self) -> f32 {
        match self.is_busy() {
            true => 1.,
            false => 0.,
        }
    }

    /// What to write over the camel, and how far the name has come out.
    pub(crate) fn name(&self) -> Option<(&str, f32)> {
        (self.shown > 0.).then_some((self.name.as_str(), self.shown))
    }

    pub(crate) fn is_hopping(&self) -> bool {
        self.height > 0. || self.speed != 0.
    }

    pub(crate) fn chew(&self) -> f32 {
        match self.chewing > 0. {
            true => 0.5 - 0.5 * (self.chewing * TAU / BITE).cos(),
            false => 0.,
        }
    }

    /// Everybody blinks at their own time.
    pub(super) fn blinks(&self, time: f64) -> bool {
        let own = f64::from(self.id.0[1]) / 40.;
        (time + own) % (3.4 + own / 4.) < 0.14
    }

    fn fly(&mut self, seconds: f32) {
        if !self.is_hopping() {
            return;
        }
        self.height += self.speed * seconds;
        self.speed -= GRAVITY * seconds;
        if self.height <= 0. {
            self.height = 0.;
            let bounce = -0.4 * self.speed;
            self.speed = if bounce > 30. { bounce } else { 0. };
        }
    }
}

impl Caravan {
    /// Where there is room for them, from the left edge of the window.
    pub fn road(&mut self, left: f32, width: f32) {
        let width = if width.is_finite() { width.max(0.) } else { 0. };
        (self.left, self.width) = (left, width);
    }

    pub fn is_road(&self, left: f32, width: f32) -> bool {
        (self.left, self.width) == (left, width)
    }

    /// Who walks now. Those who are here already keep their places, and the
    /// new ones come from behind.
    pub fn walk(&mut self, walkers: Vec<Walker>) {
        let first = self.camels.is_empty();
        for camel in &mut self.camels {
            camel.leaving = walkers.iter().all(|walker| walker.id != camel.id);
        }
        for (at, walker) in walkers.into_iter().enumerate() {
            if let Some(camel) = self.camels.iter_mut().find(|camel| camel.id == walker.id) {
                camel.rug = walker.rug;
                camel.name = walker.name;
                continue;
            }
            self.camels.push(Camel {
                id: walker.id,
                name: walker.name,
                shown: 0.,
                rug: walker.rug,
                x: self.behind() - at as f32 * LARGEST,
                step: at as f32 * 1.7,
                height: 0.,
                speed: 0.,
                chewing: 0.,
                busy: false,
                loud: 0.,
                leaving: false,
            });
        }
        if first {
            self.arrive();
        }
    }

    pub fn hop(&mut self, id: UserId) {
        if let Some(camel) = self.camels.iter_mut().find(|camel| camel.id == id) {
            camel.speed = LEAP;
            camel.chewing = 4. * BITE;
        }
    }

    /// Whose camels chew until they are told otherwise.
    pub fn chew(&mut self, friends: &[UserId]) {
        for camel in &mut self.camels {
            camel.busy = friends.contains(&camel.id);
        }
    }

    /// Whoever is not here is silent.
    pub fn speak(&mut self, friends: &[(UserId, f32)]) {
        for camel in &mut self.camels {
            let own = friends.iter().filter(|(friend, _)| *friend == camel.id);
            camel.loud = own.fold(0., |loud, (_, own)| loud.max(own.clamp(0., 1.)));
        }
    }

    /// How wide every camel is.
    pub fn size(&self) -> f32 {
        let walking = self.camels.iter().filter(|camel| !camel.leaving).count();
        let room = (self.width - 2. * MARGIN) / walking.max(1) as f32;
        room.clamp(1., LARGEST)
    }

    /// Out of sight.
    fn behind(&self) -> f32 {
        self.left.min(0.) - LARGEST
    }

    /// Where everybody is heading for, in the order of the camels.
    fn places(&self) -> Vec<f32> {
        let walking = self.camels.iter().filter(|camel| !camel.leaving).count();
        let gap = (self.width - 2. * MARGIN) / walking.max(1) as f32;
        // A few friends keep together instead of standing in the corners.
        let gap = gap.clamp(1., 1.35 * LARGEST);
        let middle = self.left + self.width / 2. + gap * (walking as f32 - 1.) / 2.;
        let mut before = 0;
        let place = |camel: &Camel| match camel.leaving {
            true => self.behind() - LARGEST,
            false => {
                before += 1;
                middle - gap * (before - 1) as f32
            }
        };
        self.camels.iter().map(place).collect()
    }

    /// Everybody is where they should be at once.
    pub fn arrive(&mut self) {
        let places = self.places();
        for (camel, place) in self.camels.iter_mut().zip(places) {
            camel.x = place;
        }
        self.camels.retain(|camel| !camel.leaving);
    }

    /// The same, and nobody hops or chews any more.
    pub fn stand(&mut self) {
        self.arrive();
        for camel in &mut self.camels {
            (camel.height, camel.speed) = (0., 0.);
            (camel.chewing, camel.busy, camel.loud) = (0., false, 0.);
            camel.shown = 0.;
        }
    }

    pub fn is_changing(&self) -> bool {
        let there = |(camel, place): (&Camel, f32)| (camel.x - place).abs() < 0.5;
        let quiet = |camel: &Camel| !camel.is_hopping() && (camel.is_busy() || camel.chewing <= 0.);
        !self.camels.iter().zip(self.places()).all(there) || !self.camels.iter().all(quiet)
    }

    /// `pace` is how fast they walk, 1 is as usual.
    pub fn advance(&mut self, seconds: f32, pace: f32) {
        let places = self.places();
        for (camel, place) in self.camels.iter_mut().zip(places) {
            let way = (place - camel.x) * (1. - (-2.2 * seconds).exp());
            // Nobody is that fast, not even to catch up with friends.
            let way = way.clamp(-120. * seconds, 120. * seconds);
            camel.x += way;
            // Whoever catches up has to hurry, whoever falls behind slows down.
            let hurry = (way / seconds.max(0.001) / 60.).clamp(-0.6, 1.5);
            camel.step = (camel.step + seconds * 5.2 * (pace + hurry).max(0.)) % TAU;
            if camel.is_busy() && camel.chewing <= seconds {
                camel.chewing += BITE;
            }
            camel.chewing = (camel.chewing - seconds).max(0.);
            // It stops exactly on 0 or 1, so that the window may go to sleep.
            let naming = camel.naming();
            let step = seconds / NAMING;
            camel.shown = match camel.shown < naming {
                true => (camel.shown + step).min(naming),
                false => (camel.shown - step).max(naming),
            };
            camel.fly(seconds);
        }
        let gone = self.behind() - LARGEST + 1.;
        self.camels.retain(|camel| !camel.leaving || camel.x > gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1. / 30.;

    fn walkers(ids: &[u8]) -> Vec<Walker> {
        let ids = ids.iter().map(|n| UserId([*n; 32]));
        let named = |id: UserId| Walker {
            id,
            name: format!("friend {}", id.0[0]),
            rug: rug(id),
        };
        ids.map(named).collect()
    }

    fn on_a_road(width: f32, ids: &[u8]) -> Caravan {
        let mut caravan = Caravan::default();
        caravan.road(20., width);
        caravan.walk(walkers(ids));
        caravan
    }

    fn wait(caravan: &mut Caravan, seconds: f32) {
        for _ in 0..(seconds / FRAME) as usize {
            caravan.advance(FRAME, 1.);
        }
    }

    fn who(caravan: &Caravan) -> Vec<u8> {
        caravan.camels.iter().map(|camel| camel.id.0[0]).collect()
    }

    #[test]
    fn camel_knows_the_name_of_its_friend() {
        let mut caravan = on_a_road(240., &[1, 2]);
        let names: Vec<&str> = caravan.camels.iter().map(|camel| &*camel.name).collect();
        assert_eq!(names, ["friend 1", "friend 2"]);
        let id = UserId([1; 32]);
        let renamed = Walker {
            id,
            name: "ali".into(),
            rug: rug(id),
        };
        caravan.walk(vec![renamed]);
        assert_eq!(caravan.camels[0].name, "ali", "a new name, the same camel");
    }

    #[test]
    fn the_name_shows_up_only_while_a_friend_speaks() {
        let mut caravan = on_a_road(240., &[1, 2]);
        wait(&mut caravan, 5.);
        assert!(caravan.camels.iter().all(|camel| camel.name().is_none()));

        caravan.speak(&[(UserId([2; 32]), 1.)]);
        wait(&mut caravan, 2. * NAMING);
        let (name, shown) = caravan.camels[1].name().expect("the one who speaks");
        assert_eq!((name, shown), ("friend 2", 1.));
        assert!(
            caravan.camels[0].name().is_none(),
            "the silent one has none"
        );

        caravan.speak(&[]);
        wait(&mut caravan, 2. * NAMING);
        assert!(caravan.camels[1].name().is_none(), "it goes away again");
        assert!(!caravan.is_changing(), "it is not worth waking the window");

        // Nobody looked for a while, so no frame came. One long step is
        // enough to catch up with what was missed.
        caravan.speak(&[(UserId([2; 32]), 1.)]);
        caravan.advance(30., 1.);
        let out = caravan.camels[1].name().map(|(_, shown)| shown);
        assert_eq!(out, Some(1.), "the name is out at once");
    }

    #[test]
    fn everyone_online_walks() {
        let mut caravan = on_a_road(240., &[1, 2]);
        assert_eq!(who(&caravan), [1, 2]);
        caravan.walk(walkers(&[2, 3]));
        assert_eq!(who(&caravan), [1, 2, 3], "nobody vanishes at once");
        wait(&mut caravan, 8.);
        assert_eq!(who(&caravan), [2, 3]);
        assert!(!caravan.is_changing());
    }

    #[test]
    fn friend_who_comes_back_at_once_keeps_their_camel() {
        let mut caravan = on_a_road(240., &[1, 2]);
        caravan.walk(walkers(&[2]));
        wait(&mut caravan, 0.2);
        caravan.walk(walkers(&[1, 2]));
        wait(&mut caravan, 8.);
        assert_eq!(who(&caravan), [1, 2]);
    }

    #[test]
    fn caravan_stays_on_the_road() {
        for width in [180., 400.] {
            for many in 1..=10 {
                let ids: Vec<u8> = (1..=many).collect();
                let mut caravan = on_a_road(width, &ids);
                wait(&mut caravan, 10.);
                let places: Vec<_> = caravan.camels.iter().map(|camel| camel.x).collect();
                let half = caravan.size() / 2.;
                for x in &places {
                    let inside = x - half >= 20. - 1. && x + half <= 20. + width + 1.;
                    assert!(inside, "{many} on {width}: {x} {half}");
                }
                let gaps = places.windows(2).map(|pair| pair[0] - pair[1]);
                for gap in gaps {
                    assert!(gap >= half * 1.8, "{many} on {width}: they collide");
                }
            }
        }
    }

    #[test]
    fn friend_who_writes_hops() {
        let mut caravan = on_a_road(240., &[1, 2]);
        wait(&mut caravan, 5.);
        caravan.hop(UserId([2; 32]));
        let mut highest = [0_f32; 2];
        for _ in 0..60 {
            caravan.advance(FRAME, 1.);
            for (highest, camel) in highest.iter_mut().zip(&caravan.camels) {
                *highest = highest.max(camel.height());
            }
        }
        assert_eq!(highest[0], 0.);
        assert!((8. ..30.).contains(&highest[1]), "{highest:?}");
        assert_eq!(caravan.camels[1].height(), 0., "it has landed");
        assert!(!caravan.is_changing());
    }

    #[test]
    fn friend_who_speaks_jumps_and_chews() {
        let mut caravan = on_a_road(240., &[1, 2]);
        wait(&mut caravan, 5.);
        let [me, friend] = [1, 2].map(|n| UserId([n; 32]));
        // With two computers, one of which hears nothing.
        caravan.speak(&[(friend, 1.), (friend, 0.), (me, 0.05)]);
        assert!(!caravan.is_changing(), "it is not worth waking the window");
        let mut widest = [0_f32; 2];
        for _ in 0..30 {
            caravan.advance(FRAME, 1.);
            for (widest, camel) in widest.iter_mut().zip(&caravan.camels) {
                *widest = widest.max(camel.chew());
            }
        }
        assert!(widest[0] == 0. && widest[1] > 0.9, "{widest:?}");
        assert_eq!(caravan.camels[1].height(), 7.);
        caravan.speak(&[]);
        wait(&mut caravan, 0.5);
        assert!(caravan.camels.iter().all(|camel| camel.height() == 0.));
        assert!(caravan.camels.iter().all(|camel| camel.chew() == 0.));
    }

    #[test]
    fn friend_who_types_chews() {
        let mut caravan = on_a_road(240., &[1, 2]);
        wait(&mut caravan, 5.);
        caravan.chew(&[UserId([2; 32])]);
        assert!(!caravan.is_changing(), "it is not worth waking the window");
        for _ in 0..3 {
            let mut widest = [0_f32; 2];
            for _ in 0..30 {
                caravan.advance(FRAME, 1.);
                for (widest, camel) in widest.iter_mut().zip(&caravan.camels) {
                    *widest = widest.max(camel.chew());
                }
            }
            assert!(widest[0] == 0. && widest[1] > 0.9, "{widest:?}");
        }
        caravan.chew(&[]);
        wait(&mut caravan, 0.5);
        assert!(caravan.camels.iter().all(|camel| camel.chew() == 0.));
        assert!(!caravan.is_changing());
    }

    #[test]
    fn whoever_is_told_to_stand_stands_at_once() {
        let mut caravan = on_a_road(240., &[1, 2, 3]);
        caravan.walk(walkers(&[1, 2]));
        caravan.hop(UserId([1; 32]));
        caravan.chew(&[UserId([2; 32])]);
        wait(&mut caravan, 0.1);
        assert!(caravan.is_changing());
        caravan.stand();
        assert!(!caravan.is_changing());
        assert_eq!(who(&caravan), [1, 2]);
        let moves = |camel: &Camel| camel.is_hopping() || camel.chew() > 0.;
        assert!(!caravan.camels.iter().any(moves));
    }

    #[test]
    fn everyone_sees_the_same_rug() {
        let colours = [1, 2, 3].map(|n| rug(UserId([n; 32])));
        assert_eq!(colours, [1, 2, 3].map(|n| rug(UserId([n; 32]))));
        assert!(colours[0] != colours[1] && colours[1] != colours[2]);
    }

    #[test]
    fn camel_finds_room_on_any_road() {
        for width in [0., -5., 3., f32::NAN] {
            let mut caravan = on_a_road(width, &[1, 2, 3]);
            wait(&mut caravan, 1.);
            assert!(caravan.camels.iter().all(|camel| camel.x.is_finite()));
        }
    }
}
