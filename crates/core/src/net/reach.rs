//! What this computer looks like from the internet: whether friends can knock
//! at it, or only it at them.

use std::net::{IpAddr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::Duration;

use iroh::Watcher as _;
use iroh::unstable_net_report::NetReport;
use tokio::time::{Instant, timeout_at};

use super::guess::Doors;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    /// Nobody has answered.
    Unknown,
    /// Only the web works here. Everything goes through a relay.
    Blocked,
    /// The router shows another door to everyone, so friends have to guess
    /// where to knock.
    Strict,
    /// A direct connection works almost always, if both sides try at once.
    Usual,
    /// Anybody can connect from outside.
    Open,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Surroundings {
    pub reach: Reach,
    /// How the internet sees us.
    pub address: Option<IpAddr>,
    pub has_ipv6: bool,
    /// To the nearest relay and back.
    pub relay_ms: Option<u32>,
}

/// What iroh and this computer have found out.
#[derive(Clone, Default)]
struct Seen {
    udp: bool,
    v4: Option<SocketAddrV4>,
    v6: Option<IpAddr>,
    /// Different servers see different doors.
    varies: Option<bool>,
    relay: Option<Duration>,
    /// Where our packets leave from.
    own: Option<IpAddr>,
    /// Everything we tell our friends, without the guesses.
    doors: Vec<SocketAddr>,
}

impl Seen {
    /// There is nothing more to wait for.
    fn is_enough(&self) -> bool {
        self.udp && (self.varies.is_some() || self.v4.is_none())
    }
}

fn judge(seen: &Seen) -> Surroundings {
    let outside = seen.v4.map(|v4| IpAddr::V4(*v4.ip()));
    let is_ours = outside.is_some() && outside == seen.own;
    // The router lets everybody in through it.
    let has_door = seen.v4.is_some_and(|v4| {
        let mut doors = seen.doors.iter();
        doors.any(|door| Some(door.ip()) == outside && door.port() != v4.port())
    });
    let reach = match seen.udp {
        true if is_ours || has_door => Reach::Open,
        true if seen.varies == Some(true) => Reach::Strict,
        true => Reach::Usual,
        false if seen.relay.is_some() => Reach::Blocked,
        false => Reach::Unknown,
    };
    Surroundings {
        reach,
        address: outside.or(seen.v6),
        has_ipv6: seen.v6.is_some(),
        relay_ms: seen.relay.map(|relay| relay.as_millis() as u32),
    }
}

/// Connecting a socket sends nothing, the system only chooses the way.
fn own_address(outside: SocketAddrV4) -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect(outside).ok()?;
    socket.local_addr().ok().map(|own| own.ip())
}

fn look(doors: &Doors, report: &NetReport) -> Seen {
    let relays = report.relay_latency.iter();
    Seen {
        udp: report.has_udp(),
        v4: report.global_v4,
        v6: report.global_v6.map(|v6| IpAddr::V6(*v6.ip())),
        varies: report.mapping_varies_by_dest_ipv4,
        relay: relays.map(|(_, _, latency)| latency).min(),
        own: report.global_v4.and_then(own_address),
        doors: doors.real(),
    }
}

pub(super) fn here(doors: &Doors, report: &NetReport) -> Surroundings {
    judge(&look(doors, report))
}

pub(super) fn nobody_around() -> Surroundings {
    judge(&Seen::default())
}

/// iroh asks the relays from time to time anyway. We wait for its answer, but
/// not for ever.
pub(super) async fn look_around(doors: &Doors, patience: Duration) -> Surroundings {
    let until = Instant::now() + patience;
    let mut reports = doors.endpoint.net_report();
    let mut seen = Seen::default();
    loop {
        if let Some(report) = reports.get() {
            seen = look(doors, &report);
            if seen.is_enough() {
                break;
            }
        }
        if !matches!(timeout_at(until, reports.updated()).await, Ok(Ok(_))) {
            break;
        }
    }
    judge(&seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = "203.0.113.7:4000";

    /// A home computer behind an ordinary router.
    fn seen() -> Seen {
        Seen {
            udp: true,
            v4: Some(HERE.parse().unwrap()),
            varies: Some(false),
            relay: Some(Duration::from_millis(43)),
            own: Some("192.168.1.5".parse().unwrap()),
            doors: vec!["192.168.1.5:5000".parse().unwrap(), HERE.parse().unwrap()],
            ..Seen::default()
        }
    }

    #[test]
    fn reach_is_judged_by_what_the_internet_sees() {
        let usual = judge(&seen());
        assert_eq!(
            usual,
            Surroundings {
                reach: Reach::Usual,
                address: Some("203.0.113.7".parse().unwrap()),
                has_ipv6: false,
                relay_ms: Some(43),
            }
        );
        let reach = |change: fn(&mut Seen)| {
            let mut seen = seen();
            change(&mut seen);
            judge(&seen).reach
        };
        // The address of the computer itself.
        let open = reach(|seen| seen.own = Some("203.0.113.7".parse().unwrap()));
        assert_eq!(open, Reach::Open);
        // The router has opened a door for us.
        let door = |seen: &mut Seen| seen.doors.push("203.0.113.7:9000".parse().unwrap());
        assert_eq!(reach(door), Reach::Open);
        // It has, but there is another router behind it.
        let grey = |seen: &mut Seen| seen.doors.push("100.64.3.4:9000".parse().unwrap());
        assert_eq!(reach(grey), Reach::Usual);
        assert_eq!(reach(|seen| seen.varies = Some(true)), Reach::Strict);
        let door = |seen: &mut Seen| {
            seen.varies = Some(true);
            seen.doors.push("203.0.113.7:9000".parse().unwrap());
        };
        assert_eq!(reach(door), Reach::Open, "the door is the same for all");
    }

    #[test]
    fn without_udp_only_a_relay_is_left() {
        let web = Seen {
            udp: false,
            v4: None,
            varies: None,
            ..seen()
        };
        assert_eq!(judge(&web).reach, Reach::Blocked);
        let nothing = Seen { relay: None, ..web };
        assert_eq!(judge(&nothing).reach, Reach::Unknown);
        assert_eq!(judge(&Seen::default()).reach, Reach::Unknown);
    }

    #[test]
    fn ipv6_alone_is_enough() {
        let v6: IpAddr = "2001:db8::1".parse().unwrap();
        let seen = Seen {
            udp: true,
            v6: Some(v6),
            relay: Some(Duration::from_millis(9)),
            ..Seen::default()
        };
        let judged = judge(&seen);
        assert_eq!((judged.reach, judged.address), (Reach::Usual, Some(v6)));
        assert!(judged.has_ipv6);
    }
}
