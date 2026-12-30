//! When to guess and when to leave the network alone.

use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_protocol::DeviceId;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep};

use super::super::{Link, Outside, moment, tend};

const HERE: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 7);
const ROOM: usize = 28;
/// The first guess and twenty after it.
const ALL: usize = 21;

#[derive(Clone)]
struct Seen {
    strict: Option<Ipv4Addr>,
    friends: Vec<Link>,
}

/// Writes down what it was asked for.
#[derive(Default)]
struct Notes {
    asked: Vec<Instant>,
    announced: Vec<(Instant, usize)>,
}

struct Pretended {
    seen: watch::Receiver<Seen>,
    notes: Arc<Mutex<Notes>>,
}

impl Outside for Pretended {
    fn own(&self) -> DeviceId {
        DeviceId([1; 32])
    }

    fn strict(&self) -> Option<Ipv4Addr> {
        self.seen.borrow().strict
    }

    fn friends(&self) -> Vec<Link> {
        self.seen.borrow().friends.clone()
    }

    async fn changed(&mut self) {
        self.seen.changed().await.unwrap();
    }

    async fn ask(&self) -> Option<SocketAddrV4> {
        self.notes.lock().unwrap().asked.push(Instant::now());
        sleep(Duration::from_millis(190)).await;
        Some(SocketAddrV4::new(HERE, 40_000))
    }

    fn room(&self) -> usize {
        ROOM
    }

    async fn announce(&self, doors: Vec<SocketAddrV4>) {
        let told = (Instant::now(), doors.len());
        self.notes.lock().unwrap().announced.push(told);
    }
}

struct Test {
    seen: watch::Sender<Seen>,
    notes: Arc<Mutex<Notes>>,
    work: JoinHandle<()>,
}

impl Drop for Test {
    fn drop(&mut self) {
        self.work.abort();
    }
}

fn friend(device: u8, session: u64) -> Link {
    Link {
        device: DeviceId([device; 32]),
        session,
        since: Instant::now(),
        is_direct: false,
    }
}

fn begin(friends: Vec<Link>) -> Test {
    let strict = Some(HERE);
    let (seen, receiver) = watch::channel(Seen { strict, friends });
    let notes = Arc::<Mutex<Notes>>::default();
    let work = tokio::spawn(tend(Pretended {
        seen: receiver,
        notes: notes.clone(),
    }));
    Test { seen, notes, work }
}

impl Test {
    fn asked(&self) -> usize {
        self.notes.lock().unwrap().asked.len()
    }

    /// How many doors were announced every time.
    fn announced(&self) -> Vec<usize> {
        let notes = self.notes.lock().unwrap();
        notes.announced.iter().map(|(_, count)| *count).collect()
    }
}

async fn minutes(count: u64) {
    sleep(Duration::from_secs(60 * count)).await;
}

#[tokio::test(start_paused = true)]
async fn direct_friends_cost_nothing() {
    let is_direct = true;
    let test = begin(vec![Link {
        is_direct,
        ..friend(2, 1)
    }]);
    minutes(60).await;
    assert_eq!((test.asked(), test.announced()), (0, vec![]));
}

#[tokio::test(start_paused = true)]
async fn usual_router_has_nothing_to_guess() {
    let test = begin(vec![friend(2, 1)]);
    test.seen.send_modify(|seen| seen.strict = None);
    minutes(60).await;
    assert_eq!((test.asked(), test.announced()), (0, vec![]));
}

#[tokio::test(start_paused = true)]
async fn tries_come_to_an_end() {
    let test = begin(vec![friend(2, 1)]);
    minutes(3).await;
    assert_eq!(test.asked(), ALL);
    let announced = test.announced();
    assert_eq!(announced[..3], [ROOM, 0, 1], "one guess is enough later");
    assert_eq!(announced.last(), Some(&0), "nothing is left behind");
    minutes(600).await;
    assert_eq!(test.asked(), ALL);

    test.seen
        .send_modify(|seen| seen.friends = vec![friend(2, 2)]);
    minutes(3).await;
    assert_eq!(test.asked(), 2 * ALL, "they have connected again");
}

#[tokio::test(start_paused = true)]
async fn nobody_guesses_after_a_direct_way_is_found() {
    let test = begin(vec![friend(2, 1)]);
    sleep(Duration::from_secs(20)).await;
    let asked = test.asked();
    assert!((2..6).contains(&asked), "{asked}");
    // Nobody tells about it.
    test.seen.send_if_modified(|seen| {
        seen.friends[0].is_direct = true;
        false
    });
    minutes(5).await;
    assert_eq!(test.asked(), asked);
    assert_eq!(test.announced().last(), Some(&0));
}

#[tokio::test(start_paused = true)]
async fn windows_of_guesses_take_turns() {
    let test = begin(vec![friend(2, 1), friend(3, 2)]);
    sleep(Duration::from_secs(5)).await;
    assert_eq!(test.announced(), [ROOM, 0, ROOM, 0]);
    let notes = test.notes.lock().unwrap();
    let asked = &notes.asked;
    assert!(asked[1] - asked[0] < Duration::from_secs(1), "still fresh");
    let pause = notes.announced[2].0 - notes.announced[1].0;
    assert!(
        pause >= Duration::from_millis(200),
        "there is no room for both"
    );
}

#[tokio::test(start_paused = true)]
async fn address_that_changes_all_the_time_is_no_reason_to_begin_again() {
    let test = begin(vec![friend(2, 1)]);
    for number in 0..20 {
        let address = Ipv4Addr::new(203, 0, 113, number % 2 + 7);
        test.seen.send_modify(|seen| seen.strict = Some(address));
        sleep(Duration::from_secs(25)).await;
    }
    assert_eq!(test.asked(), ALL);
}

/// Now and then only one relay answers in time, and nobody can compare.
#[tokio::test(start_paused = true)]
async fn router_that_is_not_understood_for_a_moment_is_no_reason_either() {
    let test = begin(vec![friend(2, 1)]);
    minutes(3).await;
    for _ in 0..20 {
        test.seen.send_modify(|seen| seen.strict = None);
        minutes(1).await;
        test.seen.send_modify(|seen| seen.strict = Some(HERE));
        minutes(1).await;
    }
    assert_eq!(test.asked(), ALL);
}

#[test]
fn both_sides_try_at_the_same_moment() {
    let (anya, borya) = (DeviceId([7; 32]), DeviceId([200; 32]));
    let mut last = Duration::ZERO;
    for number in 1..=20 {
        let when = moment(anya, borya, number);
        assert_eq!(when, moment(borya, anya, number));
        assert!(when > last + Duration::from_secs(2), "they do not overlap");
        last = when;
    }
}
