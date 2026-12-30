//! Finds a direct way through a strict router. It opens another port for
//! everyone we write to, so nobody can tell a friend where to knock. But the
//! ports go nearly one after another, and the next ones can be guessed.

mod relays;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, VecDeque};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use aravan_protocol::DeviceId;
use tokio::time::{Instant, sleep, sleep_until, timeout};

pub(super) use relays::{Doors, Relays};

/// A device we are talking to.
#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub device: DeviceId,
    /// Another one when the connection is replaced.
    pub session: u64,
    /// Both sides begin to count nearly at once.
    pub since: Instant,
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
/// After the first one. Two minutes of them, and then we leave the network
/// alone until the friend connects again.
const TRIES: u32 = 20;
const EVERY: Duration = Duration::from_secs(6);
/// Two strict routers meet only when both sides guess at the same moment.
const LATE: Duration = Duration::from_millis(300);
/// Some providers change our address all the time, and that is no reason to
/// begin again.
const REST: Duration = Duration::from_secs(600);

/// When to try, counted from the beginning of the session. Both sides get the
/// same without asking, and different pairs seldom disturb each other.
fn moment(one: DeviceId, other: DeviceId, number: u32) -> Duration {
    if number == 0 {
        return Duration::ZERO;
    }
    let part = |id: DeviceId| u64::from_le_bytes(id.0[..8].try_into().expect("32 bytes"));
    let pair = part(one) ^ part(other) ^ u64::from(number);
    let mixed = pair.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40;
    EVERY * number + Duration::from_millis(mixed % 3_000)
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
fn next(door: SocketAddrV4) -> Vec<SocketAddrV4> {
    let next = at_port(door, i32::from(door.port()) + 1);
    next.into_iter().collect()
}

struct Try {
    device: DeviceId,
    number: u32,
    when: Instant,
}

/// Which try comes next in every session.
#[derive(Default)]
struct Tries(HashMap<DeviceId, (u64, u32)>);

impl Tries {
    fn next(&mut self, own: DeviceId, friends: &[Link]) -> Option<Try> {
        self.0.retain(|device, (session, _)| {
            let mut friends = friends.iter();
            friends.any(|it| it.device == *device && it.session == *session)
        });
        let relayed = friends.iter().filter(|friend| !friend.is_direct);
        let tries = relayed.filter_map(|friend| {
            let (_, number) = self.0.entry(friend.device).or_insert((friend.session, 0));
            let when = |number| friend.since + moment(own, friend.device, number);
            while (1..=TRIES).contains(number) && when(*number).elapsed() > LATE {
                *number += 1;
            }
            (*number <= TRIES).then(|| Try {
                device: friend.device,
                number: *number,
                when: when(*number),
            })
        });
        tries.min_by_key(|it| it.when)
    }

    fn done(&mut self, device: DeviceId) {
        if let Some((_, number)) = self.0.get_mut(&device) {
            *number += 1;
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
            tries.done(due.device);
            let Ok(Some(door)) = timeout(FRESH, outside.ask()).await else {
                continue;
            };
            if due.number == 0 {
                waiting.push_back((due.device, door));
            } else {
                outside.announce(next(door)).await;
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
            () = at(due.map(|due| due.when)) => {}
            () = at(held_until) => {
                outside.announce(vec![]).await;
                sleep(PAUSE).await;
                held_until = None;
            }
        }
    }
}
