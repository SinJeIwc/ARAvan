//! The real network, and the servers that tell which port the router has
//! opened.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aravan_protocol::DeviceId;
use futures_util::StreamExt as _;
use iroh::unstable_net_report::{NetReport, Probe};
use iroh::{Endpoint, RelayMap, RelayUrl, Watcher};
use iroh_relay::quic::{QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON, QuicClient};
use tokio::sync::watch;
use tokio::time::timeout;

use super::{Link, Outside, stun};
use crate::net::hub::Hub;
use crate::net::reach::{self, Reach};

/// iroh does not take more addresses from one side.
const ADDRESSES: usize = 32;
/// For those that may appear meanwhile.
const SPARE: usize = 2;
const LOOKUP: Duration = Duration::from_millis(500);
const KEEP_LOOKING: Duration = Duration::from_secs(5);

/// It has computers in most countries, and the relays of iroh only in four
/// places. It gets to know our address and nothing else.
pub const NEAR: &str = "stun.cloudflare.com:3478";
/// From another continent it takes less.
const SILENT: Duration = Duration::from_millis(400);

/// Where friends knock at this computer.
#[derive(Clone)]
pub struct Doors {
    pub endpoint: Endpoint,
    map: RelayMap,
    /// A server that is asked before the relays.
    near: Option<String>,
    /// It is closed to us, so there is no use in waiting for it every time.
    is_near_silent: Arc<AtomicBool>,
    /// Told to the friends, although nobody knows whether they are right.
    guesses: Arc<Mutex<Vec<SocketAddrV4>>>,
}

impl Doors {
    pub fn new(endpoint: Endpoint, map: RelayMap, near: Option<String>) -> Doors {
        Doors {
            endpoint,
            map,
            near,
            is_near_silent: Arc::default(),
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

    /// Looks the near server up in advance. The first guess is the best one,
    /// and it cannot wait.
    fn prepare(&self) {
        let doors = self.clone();
        tokio::spawn(async move { doors.find_near().await });
    }

    async fn find(&self, host: &str, port: u16) -> Option<SocketAddr> {
        let address = match host.parse() {
            Ok(address) => address,
            Err(_) => {
                let (resolver, host) =
                    (self.endpoint.dns_resolver().ok()?.clone(), host.to_owned());
                // It may be too late for this try, but then the resolver knows
                // the address when the next one comes.
                let lookup =
                    async move { resolver.lookup_ipv4(host, KEEP_LOOKING).await.ok()?.next() };
                timeout(LOOKUP, tokio::spawn(lookup)).await.ok()?.ok()??
            }
        };
        Some(SocketAddr::new(address, port))
    }

    async fn ask(&self, report: &NetReport) -> Option<SocketAddrV4> {
        let Some(near) = self.find_near().await else {
            return self.ask_relay(report).await;
        };
        if let Some(seen) = stun::ask(near, SILENT).await {
            return Some(seen);
        }
        let seen = self.ask_relay(report).await?;
        // The internet works, so it is not that.
        tracing::debug!("the near server is silent, the relays are asked instead");
        self.is_near_silent.store(true, Ordering::Relaxed);
        Some(seen)
    }

    async fn find_near(&self) -> Option<SocketAddr> {
        if self.is_near_silent.load(Ordering::Relaxed) {
            return None;
        }
        let (host, port) = self.near.as_ref()?.rsplit_once(':')?;
        self.find(host, port.parse().ok()?).await
    }

    async fn ask_relay(&self, report: &NetReport) -> Option<SocketAddrV4> {
        let relays = answering(report.relay_latency.iter());
        let (url, port) = relays.into_iter().find_map(|url| {
            let relay = self.map.get(url)?;
            Some((url, relay.quic.as_ref()?.port))
        })?;
        let host = url.host_str()?;
        let relay = self.find(host, port).await?;
        // The router has never seen this socket, so it opens a new port.
        let socket = noq::Endpoint::client((Ipv4Addr::UNSPECIFIED, 0).into()).ok()?;
        let client = QuicClient::new(socket, self.endpoint.tls_config().clone());
        let connection = client.create_conn(relay, host).await.ok()?;
        let seen = connection.observed_external_addr().next().await?;
        connection.close(QUIC_ADDR_DISC_CLOSE_CODE, QUIC_ADDR_DISC_CLOSE_REASON);
        match seen.ip().to_canonical() {
            IpAddr::V4(ip) => Some(SocketAddrV4::new(ip, seen.port())),
            IpAddr::V6(_) => None,
        }
    }
}

/// Those that can tell our port, the nearest one first. Sometimes only the
/// website of a relay works.
fn answering<'a>(
    latencies: impl Iterator<Item = (Probe, &'a RelayUrl, Duration)>,
) -> Vec<&'a RelayUrl> {
    let has_told = latencies.filter(|(probe, ..)| matches!(probe, Probe::QadIpv4));
    let mut relays: Vec<_> = has_told.collect();
    relays.sort_by_key(|(_, _, latency)| *latency);
    relays.into_iter().map(|(_, url, _)| url).collect()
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
        doors.prepare();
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
        if self.strict().is_some() {
            self.doors.prepare();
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
    use std::net::Ipv6Addr;

    use futures_util::future::BoxFuture as Boxed;
    use iroh::RelayMode;
    use iroh::dns::{BoxIter, DnsError, DnsResolver, Resolver, TxtRecordData};
    use iroh::endpoint::presets;
    use iroh::tls::CaTlsConfig;

    use super::*;

    /// The websites of some relays work, and nothing else there does.
    #[test]
    fn relay_that_only_has_a_website_is_not_asked() {
        let url = |name: &str| -> RelayUrl { format!("https://{name}.test").parse().unwrap() };
        let (near, far, farther) = (url("near"), url("far"), url("farther"));
        let ms = Duration::from_millis;
        let seen = [
            (Probe::QadIpv4, &farther, ms(520)),
            (Probe::Https, &near, ms(50)),
            (Probe::QadIpv4, &far, ms(240)),
            (Probe::QadIpv6, &near, ms(40)),
        ];
        assert_eq!(answering(seen.into_iter()), [&far, &farther]);
    }

    /// Everyone lives here, but it takes long to find out.
    #[derive(Clone, Default, Debug)]
    struct SlowBook(Arc<AtomicBool>);

    const SLOW: Duration = Duration::from_millis(700);

    impl Resolver for SlowBook {
        fn lookup_ipv4(&self, _: String) -> Boxed<'static, Result<BoxIter<Ipv4Addr>, DnsError>> {
            let is_found = self.0.clone();
            Box::pin(async move {
                if !is_found.load(Ordering::Relaxed) {
                    tokio::time::sleep(SLOW).await;
                    is_found.store(true, Ordering::Relaxed);
                }
                let here: BoxIter<_> = Box::new([Ipv4Addr::LOCALHOST].into_iter());
                Ok(here)
            })
        }

        fn lookup_ipv6(&self, _: String) -> Boxed<'static, Result<BoxIter<Ipv6Addr>, DnsError>> {
            Box::pin(async { Ok(Box::new(std::iter::empty()) as BoxIter<_>) })
        }

        fn lookup_txt(
            &self,
            _: String,
        ) -> Boxed<'static, Result<BoxIter<TxtRecordData>, DnsError>> {
            Box::pin(async { Ok(Box::new(std::iter::empty()) as BoxIter<_>) })
        }

        fn clear_cache(&self) {}

        fn reset(&self) -> Box<dyn Resolver> {
            Box::new(self.clone())
        }
    }

    /// A computer that has already asked its relay.
    async fn with_relay(map: &RelayMap) -> (Endpoint, NetReport) {
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Custom(map.clone()))
            .ca_tls_config(CaTlsConfig::insecure_skip_verify())
            .bind_addr("127.0.0.1:0")
            .unwrap();
        let endpoint = endpoint.dns_resolver(DnsResolver::custom(SlowBook::default()));
        let endpoint = endpoint.bind().await.unwrap();
        let mut reports = endpoint.net_report();
        loop {
            if let Some(report) = reports.get().filter(|report| report.has_udp()) {
                return (endpoint, report);
            }
            reports.updated().await.unwrap();
        }
    }

    /// The address of the near server comes too late for the first try, and
    /// that does not mean that the server is silent.
    #[tokio::test]
    async fn address_that_is_found_late_is_there_for_the_next_try() {
        let (map, _, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let (endpoint, report) = with_relay(&map).await;
        let near = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let name = format!("near.test:{}", near.local_addr().unwrap().port());
        let doors = Doors::new(endpoint, map, Some(name));
        let mut bytes = [0; 64];
        assert!(doors.ask(&report).await.is_some(), "the relay has told");
        assert!(near.try_recv(&mut bytes).is_err(), "not found yet");
        tokio::time::sleep(SLOW).await;
        doors.ask(&report).await;
        assert!(near.try_recv(&mut bytes).is_ok(), "it has been asked");
    }

    #[tokio::test]
    async fn address_is_looked_up_before_it_is_needed() {
        let (map, _, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let (endpoint, report) = with_relay(&map).await;
        let near = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let name = format!("near.test:{}", near.local_addr().unwrap().port());
        let doors = Doors::new(endpoint, map, Some(name));
        doors.prepare();
        tokio::time::sleep(2 * SLOW).await;
        doors.ask(&report).await;
        assert!(near.try_recv(&mut [0; 64]).is_ok(), "it has been asked");
    }

    #[tokio::test]
    async fn relay_tells_the_port_and_friends_get_the_guesses() {
        let (map, _, _server) = iroh::test_utils::run_relay_server().await.unwrap();
        let (endpoint, report) = with_relay(&map).await;
        // Nobody is there, so the relay is asked.
        let deaf = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let silent = deaf.local_addr().unwrap().to_string();
        let doors = Doors::new(endpoint.clone(), map, Some(silent));
        let first = doors.ask(&report).await.unwrap();
        let begun = tokio::time::Instant::now();
        let second = doors.ask(&report).await.unwrap();
        assert!(begun.elapsed() < SILENT, "the silent one is left alone");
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

    /// Without the internet everyone is silent, and it comes back.
    #[tokio::test]
    async fn near_server_is_asked_again_if_nobody_has_answered() {
        let near = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Endpoint::bind(presets::Minimal).await.unwrap();
        let address = near.local_addr().unwrap().to_string();
        let doors = Doors::new(endpoint, RelayMap::empty(), Some(address));
        let nobody = NetReport::default();
        for _ in 0..2 {
            assert_eq!(doors.ask(&nobody).await, None);
            let mut bytes = [0; 64];
            assert!(near.try_recv(&mut bytes).is_ok(), "it has been asked");
            while near.try_recv(&mut bytes).is_ok() {}
        }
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
            let doors = Doors::new(endpoint.clone(), RelayMap::empty(), None);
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
