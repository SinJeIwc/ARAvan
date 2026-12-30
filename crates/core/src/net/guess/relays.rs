//! The real network. The relays of iroh tell which port the router has opened,
//! so nobody new gets to know about us.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_protocol::DeviceId;
use futures_util::StreamExt as _;
use iroh::unstable_net_report::NetReport;
use iroh::{Endpoint, RelayMap, Watcher};
use iroh_relay::quic::{QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON, QuicClient};
use tokio::sync::watch;

use super::{Link, Outside};
use crate::net::hub::Hub;
use crate::net::reach::{self, Reach};

/// iroh does not take more addresses from one side.
const ADDRESSES: usize = 32;
/// For those that may appear meanwhile.
const SPARE: usize = 2;
const LOOKUP: Duration = Duration::from_millis(500);

/// Where friends knock at this computer.
#[derive(Clone)]
pub struct Doors {
    pub endpoint: Endpoint,
    map: RelayMap,
    /// Told to the friends, although nobody knows whether they are right.
    guesses: Arc<Mutex<Vec<SocketAddrV4>>>,
}

impl Doors {
    pub fn new(endpoint: Endpoint, map: RelayMap) -> Doors {
        Doors {
            endpoint,
            map,
            guesses: Arc::default(),
        }
    }

    /// Without the guesses.
    pub fn real(&self) -> Vec<SocketAddr> {
        let guesses = self.guesses.lock().unwrap();
        let is_guess = |door: &SocketAddr| guesses.iter().any(|it| SocketAddr::V4(*it) == *door);
        let doors = self.endpoint.addr();
        let doors = doors.ip_addrs().filter(|door| !is_guess(door));
        doors.copied().collect()
    }

    fn room(&self) -> usize {
        (ADDRESSES - SPARE).saturating_sub(self.real().len())
    }

    async fn announce(&self, doors: Vec<SocketAddrV4>) {
        let before = std::mem::replace(&mut *self.guesses.lock().unwrap(), doors.clone());
        for door in before.iter().filter(|door| !doors.contains(door)) {
            let door = SocketAddr::V4(*door);
            self.endpoint.remove_external_addr(&door).await;
        }
        for door in doors.iter().filter(|door| !before.contains(door)) {
            self.endpoint.add_external_addr(SocketAddr::V4(*door)).await;
        }
    }

    async fn ask(&self, report: &NetReport) -> Option<SocketAddrV4> {
        let mut relays: Vec<_> = report.relay_latency.iter().collect();
        relays.sort_by_key(|(_, _, latency)| *latency);
        let (url, port) = relays.into_iter().find_map(|(_, url, _)| {
            let relay = self.map.get(url)?;
            Some((url, relay.quic.as_ref()?.port))
        })?;
        let host = url.host_str()?;
        let address = match host.parse() {
            Ok(address) => address,
            Err(_) => {
                let resolver = self.endpoint.dns_resolver().ok()?;
                resolver.lookup_ipv4(host, LOOKUP).await.ok()?.next()?
            }
        };
        // The router has never seen this socket, so it opens a new port.
        let socket = noq::Endpoint::client((Ipv4Addr::UNSPECIFIED, 0).into()).ok()?;
        let client = QuicClient::new(socket, self.endpoint.tls_config().clone());
        let relay = SocketAddr::new(address, port);
        let connection = client.create_conn(relay, host).await.ok()?;
        let seen = connection.observed_external_addr().next().await?;
        connection.close(QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON);
        match seen.ip().to_canonical() {
            IpAddr::V4(ip) => Some(SocketAddrV4::new(ip, seen.port())),
            IpAddr::V6(_) => None,
        }
    }
}

pub struct Relays<R> {
    hub: Arc<Hub>,
    doors: Doors,
    moves: watch::Receiver<u64>,
    reports: R,
}

impl Relays<()> {
    pub fn of(
        hub: Arc<Hub>,
        doors: Doors,
    ) -> Relays<impl Watcher<Value = Option<NetReport>> + Send + Sync> {
        Relays {
            moves: hub.moves.subscribe(),
            reports: doors.endpoint.net_report(),
            hub,
            doors,
        }
    }
}

impl<R: Watcher<Value = Option<NetReport>> + Send + Sync> Outside for Relays<R> {
    fn own(&self) -> DeviceId {
        self.hub.identity.device.id()
    }

    fn strict(&self) -> Option<Ipv4Addr> {
        let around = reach::here(&self.doors, self.reports.peek().as_ref()?);
        match around.address {
            Some(IpAddr::V4(address)) if around.reach == Reach::Strict => Some(address),
            _ => None,
        }
    }

    fn friends(&self) -> Vec<Link> {
        self.hub.links()
    }

    async fn changed(&mut self) {
        // Both fail when the program is about to end.
        let is_running = tokio::select! {
            moved = self.moves.changed() => moved.is_ok(),
            report = self.reports.updated() => report.is_ok(),
        };
        if !is_running {
            std::future::pending::<()>().await;
        }
    }

    async fn ask(&self) -> Option<SocketAddrV4> {
        let report = self.reports.peek().clone()?;
        self.doors.ask(&report).await
    }

    fn room(&self) -> usize {
        self.doors.room()
    }

    async fn announce(&self, doors: Vec<SocketAddrV4>) {
        self.doors.announce(doors).await;
    }
}

#[cfg(test)]
mod tests {
    use iroh::RelayMode;
    use iroh::endpoint::presets;
    use iroh::tls::CaTlsConfig;

    use super::*;

    #[tokio::test]
    async fn relay_tells_the_port_and_friends_get_the_guesses() {
        let (map, _, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Custom(map.clone()))
            .ca_tls_config(CaTlsConfig::insecure_skip_verify())
            .bind_addr("127.0.0.1:0")
            .unwrap();
        let endpoint = endpoint.bind().await.unwrap();
        let doors = Doors::new(endpoint.clone(), map);
        let mut reports = endpoint.net_report();
        let report = loop {
            if let Some(report) = reports.get().filter(|report| report.has_udp()) {
                break report;
            }
            reports.updated().await.unwrap();
        };
        let (first, second) = (doors.ask(&report).await, doors.ask(&report).await);
        let (first, second) = (first.unwrap(), second.unwrap());
        assert_eq!(*first.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(first.port(), second.port(), "a new one every time");

        let (real, room) = (doors.real(), doors.room());
        let told = |door: SocketAddrV4| endpoint.addr().ip_addrs().any(|it| *it == door.into());
        // iroh tells about it a little later.
        let settle = async |door, is_told| {
            while told(door) != is_told {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        doors.announce(vec![first]).await;
        settle(first, true).await;
        assert_eq!((doors.real(), doors.room()), (real.clone(), room));
        doors.announce(vec![second]).await;
        settle(first, false).await;
        settle(second, true).await;
        doors.announce(vec![]).await;
        settle(second, false).await;
        assert_eq!(doors.real(), real);
    }

    /// iroh tells the guesses to everyone, there is no way to choose.
    #[tokio::test]
    async fn direct_friends_stay_direct() {
        const ALPN: &[u8] = b"test";
        let bind = async || {
            let endpoint = Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .alpns(vec![ALPN.into()])
                .bind_addr("127.0.0.1:0")
                .unwrap();
            endpoint.bind().await.unwrap()
        };
        let (anya, borya) = (bind().await, bind().await);
        let accept = async { anya.accept().await.unwrap().await.unwrap() };
        let (theirs, ours) = tokio::join!(accept, borya.connect(anya.addr(), ALPN));
        let ours = ours.unwrap();
        let way = |connection: &iroh::endpoint::Connection| {
            let paths = connection.paths();
            let path = paths.iter().find(|path| path.is_selected()).unwrap();
            assert!(path.is_ip());
            path.remote_addr().clone()
        };
        let before = (way(&ours), way(&theirs));
        for endpoint in [&anya, &borya] {
            let doors = Doors::new(endpoint.clone(), RelayMap::empty());
            let guesses = (0..doors.room() as u16).map(|step| {
                // Nobody listens there.
                SocketAddrV4::new(Ipv4Addr::LOCALHOST, 2_000 + step)
            });
            doors.announce(guesses.collect()).await;
            for number in 0..20 {
                ours.send_datagram(vec![number].into()).unwrap();
                assert_eq!(theirs.read_datagram().await.unwrap(), vec![number]);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            doors.announce(vec![]).await;
        }
        assert_eq!((way(&ours), way(&theirs)), before);
    }
}
