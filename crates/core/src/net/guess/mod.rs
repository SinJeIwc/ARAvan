//! Finds a direct way through a strict router. It opens another port for
//! everyone we write to, so nobody can tell a friend where to knock. But the
//! ports go nearly one after another, and the next ones can be guessed.

mod relays;
mod stun;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, VecDeque};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use aravan_protocol::DeviceId;
use tokio::time::{Instant, sleep, sleep_until, timeout};

pub(super) use relays::{Doors, NEAR, Relays};

/// A device we are talking to.
#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub device: DeviceId,
    /// Another one when the connection is replaced.
    pub session: u64,
    /// Both sides begin to count nearly at once.
    pub since: Instant,
    /// The way there and back.
    pub rtt: Duration,

    pub is_direct: bool,
}

/// The network around us. The tests have a pretended one.
pub trait Outside: Send {
    fn own(&self) -> DeviceId;

    /// Our address on the internet, if the router shows another port to
    /// everyone.
    fn strict(&self) -> Option<Ipv4Addr>;

    fn friends(&self) -> Vec<Link>;

    /// Something of the above may be different now.
    fn changed(&mut self) -> impl Future<Output = ()> + Send;

    /// Writes to a server for the first time, and it tells which port the
    /// router has opened for that.
    fn ask(&self) -> impl Future<Output = Option<SocketAddrV4>> + Send;

    /// How many guesses may be announced at once.
    fn room(&self) -> usize;

    /// Friends knock at these from now on, and no more at the former ones.
    fn announce(&self, doors: Vec<SocketAddrV4>) -> impl Future<Output = ()> + Send;
}

/// How long the friends knock at one guess.
const HOLD: Duration = Duration::from_secs(2);
/// iroh adds new addresses before it forgets the old ones, and there is no room
/// for both.
const PAUSE: Duration = Duration::from_millis(200);
/// An older answer is no use: the port has gone on.
const FRESH: Duration = Duration::from_secs(1);
/// After the first one. Four minutes of them, and then we leave the network
/// alone until the friend connects again or a direct way is lost.
const TRIES: u32 = 40;
const EVERY: Duration = Duration::from_secs(6);
/// Two strict routers meet only when both sides guess at the same moment.
const LATE: Duration = Duration::from_millis(300);
/// The wide guess does not depend on the friend, so it need not wait for the
/// next moment when nobody has told our port. The port it looks for is the one
/// from the beginning of the session, and that is getting farther away.
const SOON: Duration = Duration::from_millis(500);
/// iroh does not tell when it changes the way to a friend.
const LOOK: Duration = Duration::from_secs(5);
/// Some providers change our address all the time, and that is no reason to
/// begin again.
const REST: Duration = Duration::from_secs(600);

/// When to try, counted from the beginning of the session. Both sides get the
/// same without asking, and different pairs seldom disturb each other.
fn moment(one: DeviceId, other: DeviceId, number: u32) -> Duration {
    let part = |id: DeviceId| u64::from_le_bytes(id.0[..8].try_into().expect("32 bytes"));
    let pair = part(one) ^ part(other) ^ u64::from(number);
    let mixed = pair.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
    EVERY * number + Duration::from_millis(mixed % 3_000)
}

/// Customers of one provider may live behind one address, and then the friend
/// takes ports out of the same row. We cannot know whether it is so. When a
/// minute has passed in vain, the next one is for that.
fn is_for_neighbours(number: u32) -> bool {
    (number / 10) % 2 == 1
}

fn at_port(door: SocketAddrV4, port: i32) -> Option<SocketAddrV4> {
    let port = u16::try_from(port).ok().filter(|port| *port >= 1024)?;
    Some(SocketAddrV4::new(*door.ip(), port))
}

/// For a friend with an ordinary router, who knocks at everything we tell. When
/// the session began, iroh had already written to them, so the port they need
/// is most likely a little below the one we have now.
fn around(door: SocketAddrV4, room: usize) -> Vec<SocketAddrV4> {
    let steps = (1..=32).flat_map(|n| [2 - 3 * n, 1 - 3 * n, -3 * n, n]);
    let doors = steps.filter_map(|step| at_port(door, i32::from(door.port()) + step));
    doors.take(room).collect()
}

/// For a friend with a strict router. Both sides have to guess at once, and
/// every other packet moves the ports on, so one guess is better than many.
fn next(door: SocketAddrV4, step: i32) -> Vec<SocketAddrV4> {
    let next = at_port(door, i32::from(door.port()) + step);
    next.into_iter().collect()
}

/// One of two neighbours asks a little later than [`moment`] says, so that it
/// is known who was the first, but before the guess of the other one comes.
fn shift(own: DeviceId, friend: &Link, number: u32) -> Duration {
    if is_for_neighbours(number) && own > friend.device {
        friend.rtt / 4
    } else {
        Duration::ZERO
    }
}

/// How far the port we need is from the one we have been told. Of two
/// neighbours, who asks first finds two ports gone: for the question of the
/// other one and for their knock.
fn step(own: DeviceId, friend: DeviceId, number: u32) -> i32 {
    if is_for_neighbours(number) && own < friend {
        3
    } else {
        1
    }
}

struct Try {
    device: DeviceId,
    /// For a friend with an ordinary router, see [`around`].
    is_wide: bool,
    /// See [`step`].
    step: i32,
    when: Instant,
}

/// How far we are with one friend.
struct Progress {
    session: u64,
    is_direct: bool,
    /// When the wide one is due, if it is still ahead. It goes first.
    wide: Option<Instant>,
    number: u32,
    left: u32,
}

impl Progress {
    /// The numbers go on through the whole session, and so both sides still
    /// try at the same moments when they begin again.
    fn new(friend: &Link) -> Progress {
        let passed = friend.since.elapsed().as_secs() / EVERY.as_secs();
        Progress {
            session: friend.session,
            is_direct: friend.is_direct,
            wide: Some(friend.since),
            number: (passed as u32).max(1),
            left: TRIES,
        }
    }
}

/// Which try comes next in every session.
#[derive(Default)]
struct Tries(HashMap<DeviceId, Progress>);

impl Tries {
    fn next(&mut self, own: DeviceId, friends: &[Link]) -> Option<Try> {
        self.0.retain(|device, progress| {
            let mut friends = friends.iter();
            friends.any(|it| it.device == *device && it.session == progress.session)
        });
        let tries = friends.iter().filter_map(|friend| {
            let device = friend.device;
            let progress = self.0.entry(device);
            let progress = progress.or_insert_with(|| Progress::new(friend));
            match (progress.is_direct, friend.is_direct) {
                (false, true) => tracing::debug!(?device, "there is a direct way"),
                (true, false) => {
                    tracing::debug!(?device, "the direct way is lost");
                    *progress = Progress::new(friend);
                }
                _ => {}
            }
            progress.is_direct = friend.is_direct;
            if friend.is_direct {
                return None;
            }
            if let Some(when) = progress.wide {
                return Some(Try {
                    device,
                    is_wide: true,
                    step: 0,
                    when,
                });
            }
            let when =
                |number| friend.since + moment(own, device, number) + shift(own, friend, number);
            while when(progress.number).elapsed() > LATE {
                progress.number += 1;
            }
            (progress.left > 0).then(|| Try {
                device,
                is_wide: false,
                step: step(own, device, progress.number),
                when: when(progress.number),
            })
        });
        tries.min_by_key(|it| it.when)
    }

    fn done(&mut self, due: &Try) {
        if let Some(progress) = self.0.get_mut(&due.device) {
            if due.is_wide {
                progress.wide = None;
            } else {
                progress.number += 1;
                progress.left -= 1;
            }
        }
    }

    /// Nobody has told our port.
    fn failed(&mut self, due: &Try) {
        if let Some(progress) = self.0.get_mut(&due.device)
            && due.is_wide
            && progress.left > 0
        {
            progress.wide = Some(Instant::now() + SOON);
            progress.left -= 1;
        }
    }
}

async fn at(when: Option<Instant>) {
    match when {
        Some(when) => sleep_until(when).await,
        None => std::future::pending().await,
    }
}

/// Goes on as long as the program runs. Friends who are connected directly
/// cost nothing.
pub async fn tend(mut outside: impl Outside) {
    let own = outside.own();
    let mut tries = Tries::default();
    let mut address: Option<(Ipv4Addr, Instant)> = None;
    // They would push each other out, so they take turns.
    let mut waiting = VecDeque::new();
    let mut held_until = None;
    loop {
        let strict = outside.strict();
        if let Some(seen) = strict
            && address.is_none_or(|(old, since)| old != seen && since.elapsed() > REST)
        {
            tries.0.clear();
            address = Some((seen, Instant::now()));
        }
        let friends = strict.map(|_| outside.friends()).unwrap_or_default();
        // Without an answer from the relays it is not known what to do, but who
        // has tried enough is still remembered.
        let due = strict.and_then(|_| tries.next(own, &friends));
        if let Some(due) = &due
            && due.when <= Instant::now()
        {
            tries.done(due);
            let (device, is_wide, step) = (due.device, due.is_wide, due.step);
            let begun = Instant::now();
            let Ok(Some(door)) = timeout(FRESH, outside.ask()).await else {
                tracing::debug!(?device, "nobody has told our port in time");
                tries.failed(due);
                continue;
            };
            let (ms, port) = (begun.elapsed().as_millis(), door.port());
            tracing::debug!(?device, is_wide, ms, port, step, "guessing the next port");
            if is_wide {
                waiting.push_back((device, door));
            } else {
                outside.announce(next(door, step)).await;
                held_until = Some(Instant::now() + HOLD);
            }
            continue;
        }
        let needs = |device: DeviceId| {
            let mut friends = friends.iter();
            friends.any(|it| it.device == device && !it.is_direct)
        };
        waiting.retain(|(device, _)| needs(*device));
        if held_until.is_none()
            && let Some((_, door)) = waiting.pop_front()
        {
            outside.announce(around(door, outside.room())).await;
            held_until = Some(Instant::now() + HOLD);
        }
        tokio::select! {
            () = outside.changed() => {}
            () = sleep(LOOK), if !friends.is_empty() => {}
            () = at(due.map(|due| due.when)) => {}
            () = at(held_until) => {
                outside.announce(vec![]).await;
                sleep(PAUSE).await;
                held_until = None;
            }
        }
    }
}
