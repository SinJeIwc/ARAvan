//! Homes with routers of different kinds, and an internet between them that
//! needs no real sockets. The probes are sent by the same library that iroh
//! uses, and rounds of them begin when iroh would begin them.

use std::collections::{BTreeSet, HashMap};
use std::io::{self, IoSliceMut};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use aravan_protocol::DeviceId;
use futures_util::StreamExt as _;
use iroh_relay::server::testing::self_signed_tls_certs_and_config;
use iroh_relay::tls::make_dangerous_client_config;
use noq::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use noq::udp::RecvMeta;
use noq::{AsyncUdpSocket, Connection, PathEvent, TokioRuntime, TransportConfig, UdpSender};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep, sleep_until, timeout};

use super::super::{Link, NEAR, Outside, stun, tend};

const DIRECT: Duration = Duration::from_millis(5);

/// How long it takes to get to the servers.
#[derive(Clone, Copy, Debug)]
pub struct Distances {
    /// Through the relay to a friend.
    pub relay: Duration,
    /// To the one that tells our port, and back.
    pub server: Duration,
}

/// How far the port had gone when the next one was opened so many milliseconds
/// later, on a real strict router. Others use it too, so the longer we wait,
/// the less is known.
const STEPS: [(u64, [i32; 31]); 6] = [
    (
        60,
        [
            1, 7, 6, 1, -18, 1, 1, 4, 1, 1, 1, 13665, 1, 1, 1, 20, 2, 2, 1, 1, 7261, 1, 1, 1, 1,
            32, -41543, 4, 1, 1, 1,
        ],
    ),
    (
        140,
        [
            1, 7, -7287, 1, 4, 2, 3, 1, 1, 1, 1, 3, 1, 1, 1, 4, 3, 1, 1, 1, 6, 3, 1, 1, 1, 3, 1, 1,
            1, 1, 3,
        ],
    ),
    (
        300,
        [
            1, 2, 12777, 2, 4, 5, 1, 1, 1, 1, 1, 6, 1, 1, 1, 17, 1, 1, 1, 1, 10, 783, 1, 1, 5, 4,
            4, 1, 10, 1, 4,
        ],
    ),
    (
        500,
        [
            -14, 6, 1, 4, 1, 1, 6, 4, 1, 1, 8, 26, 1, 1, 1, 6, 7, 1, 4, 7, 22, 9, 1, 2, 59, 4, 9,
            4, 16, -30084, 1,
        ],
    ),
    (
        800,
        [
            -18161, 1, 32, 2, 3, 1, 3, 5503, 4, 1, -23, 8, 3, 2, -41585, 8317, 31, 1, 2, 10, 5393,
            1, 1, 1, 26384, -26439, 3, 35535, 9, 5, 15,
        ],
    ),
    (
        1_100,
        [
            7, 7196, 2, 2, 1, 10, 1, 5319, 2, 8, 12715, 1, 1, 1, 7230, 2, 18093, 1, 4, 3, 28120, 4,
            1, 1, -8279, 57, 1, 2, 4, 2, 9,
        ],
    ),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// One port for everybody, but only those we have written to may answer.
    Usual,
    /// Another port for everyone.
    Strict,
}

#[derive(Debug)]
struct Router {
    kind: Kind,
    port: u16,
    last: Option<Instant>,
    /// Who has written to whom, and which port they see.
    known: HashMap<(usize, SocketAddr), u16>,
    chance: u64,
}

impl Router {
    fn random(&mut self) -> usize {
        self.chance ^= self.chance << 13;
        self.chance ^= self.chance >> 7;
        self.chance ^= self.chance << 17;
        (self.chance >> 20) as usize
    }

    fn open(&mut self) -> u16 {
        let waited = self
            .last
            .map_or(u64::MAX, |last| last.elapsed().as_millis() as u64);
        self.last = Some(Instant::now());
        let (_, steps) = STEPS
            .iter()
            .min_by_key(|(ms, _)| ms.abs_diff(waited))
            .unwrap();
        let step = steps[self.random() % steps.len()];
        let ports = 1024..=65535;
        let next = i32::from(self.port) + step;
        self.port = if ports.contains(&next) {
            next as u16
        } else {
            20_000
        };
        self.port
    }

    fn send(&mut self, home: usize, to: SocketAddr) -> u16 {
        if let Some(port) = self.known.get(&(home, to)) {
            return *port;
        }
        let port = match self.kind {
            Kind::Usual => self.port,
            Kind::Strict => self.open(),
        };
        self.known.insert((home, to), port);
        port
    }

    fn lets_in(&self, home: usize, from: SocketAddr, port: u16) -> bool {
        self.known.get(&(home, from)) == Some(&port)
    }
}

type Packet = (SocketAddr, Vec<u8>);

#[derive(Debug)]
struct Home {
    outside: Ipv4Addr,
    router: Arc<Mutex<Router>>,
    line: mpsc::UnboundedSender<Packet>,
}

#[derive(Debug)]
struct World {
    homes: Vec<Home>,
    distances: Distances,
    /// Real sockets of this computer, one for each home, when the router is not
    /// a pretended one.
    sockets: Vec<UdpSocket>,
}

fn relayed(home: usize) -> SocketAddr {
    SocketAddr::from(([192, 0, 2, home as u8], 443))
}

impl World {
    fn deliver(self: &Arc<World>, from: usize, to: SocketAddr, bytes: &[u8]) {
        let bytes = bytes.to_vec();
        if let Some(friend) = (0..self.homes.len()).find(|home| relayed(*home) == to) {
            let line = self.homes[friend].line.clone();
            let on_the_way = self.distances.relay;
            tokio::spawn(async move {
                sleep(on_the_way).await;
                let _ = line.send((relayed(from), bytes));
            });
            return;
        }
        if let Some(socket) = self.sockets.get(from) {
            let _ = socket.try_send_to(&bytes, to);
            return;
        }
        let home = &self.homes[from];
        let port = home.router.lock().unwrap().send(from, to);
        let from = SocketAddr::from((home.outside, port));
        let world = self.clone();
        tokio::spawn(async move {
            sleep(DIRECT).await;
            for (number, home) in world.homes.iter().enumerate() {
                let router = home.router.lock().unwrap();
                if home.outside == to.ip() && router.lets_in(number, from, to.port()) {
                    let _ = home.line.send((from, bytes.clone()));
                }
            }
        });
    }
}

#[derive(Debug)]
struct Socket {
    world: Arc<World>,
    home: usize,
    line: mpsc::UnboundedReceiver<Packet>,
}

#[derive(Debug)]
struct Sender {
    world: Arc<World>,
    home: usize,
}

impl AsyncUdpSocket for Socket {
    fn create_sender(&self) -> Pin<Box<dyn UdpSender>> {
        let (world, home) = (self.world.clone(), self.home);
        Box::pin(Sender { world, home })
    }

    fn poll_recv(
        &mut self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        let Some((from, bytes)) = ready!(self.line.poll_recv(cx)) else {
            return Poll::Pending;
        };
        bufs[0][..bytes.len()].copy_from_slice(&bytes);
        let mut about = RecvMeta::default();
        (about.addr, about.len, about.stride) = (from, bytes.len(), bytes.len());
        meta[0] = about;
        Poll::Ready(Ok(1))
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(SocketAddr::from(([10, 0, 0, self.home as u8], 5000)))
    }
}

impl UdpSender for Sender {
    fn poll_send(
        self: Pin<&mut Self>,
        transmit: &noq::udp::Transmit<'_>,
        _: &mut Context<'_>,
    ) -> Poll<io::Result<()>> {
        let to = transmit.destination;
        self.world.deliver(self.home, to, transmit.contents);
        Poll::Ready(Ok(()))
    }
}

fn transport() -> Arc<TransportConfig> {
    let mut config = TransportConfig::default();
    config.keep_alive_interval(Some(Duration::from_secs(5)));
    config.max_concurrent_multipath_paths(13);
    config.max_remote_nat_traversal_addresses(32);
    Arc::new(config)
}

fn endpoint(
    world: &Arc<World>,
    home: usize,
    line: mpsc::UnboundedReceiver<Packet>,
) -> noq::Endpoint {
    let (_, mut tls) = self_signed_tls_certs_and_config();
    tls.alpn_protocols = vec![b"test".to_vec()];
    let crypto = Arc::new(QuicServerConfig::try_from(tls).unwrap());
    let mut server = noq::ServerConfig::with_crypto(crypto);
    server.transport_config(transport());
    let world = world.clone();
    let socket = Box::new(Socket { world, home, line });
    let config = noq::EndpointConfig::default();
    let runtime = Arc::new(TokioRuntime);
    let made = noq::Endpoint::new_with_abstract_socket(config, Some(server), socket, runtime);
    let endpoint = made.unwrap();
    let mut tls = make_dangerous_client_config();
    tls.alpn_protocols = vec![b"test".to_vec()];
    let crypto = Arc::new(QuicClientConfig::try_from(tls).unwrap());
    let mut client = noq::ClientConfig::new(crypto);
    client.transport_config(transport());
    endpoint.set_default_client_config(client);
    endpoint
}

type Doors = BTreeSet<SocketAddr>;

/// iroh knocks at the same addresses once more after that.
const AGAIN: Duration = Duration::from_secs(60);

/// Tells the friend our addresses and begins a round of probes when any of
/// them is new, like iroh. Only the side that has dialed can begin one.
async fn knock(connection: Connection, mut doors: watch::Receiver<Doors>) {
    let mut last: Option<(Instant, Doors, Doors)> = None;
    let mut news = connection.nat_traversal_updates();
    let is_client = connection.side().is_client();
    loop {
        let ours = doors.borrow_and_update().clone();
        let told = connection.get_local_nat_traversal_addresses();
        let told = told.unwrap().into_iter().collect::<Doors>();
        for door in ours.difference(&told) {
            let _ = connection.add_nat_traversal_address(*door);
        }
        for door in told.difference(&ours) {
            let _ = connection.remove_nat_traversal_address(*door);
        }
        if is_client {
            let theirs = connection.get_remote_nat_traversal_addresses();
            let theirs = theirs.unwrap().into_iter().collect::<Doors>();
            let is_time = last.as_ref().is_none_or(|(when, known, seen)| {
                let is_new = !ours.is_subset(known) || !theirs.is_subset(seen);
                is_new || when.elapsed() >= AGAIN
            });
            if is_time && connection.initiate_nat_traversal_round().is_ok() {
                last = Some((Instant::now(), ours, theirs));
            }
        }
        let again = last.as_ref().map(|(when, ..)| *when + AGAIN);
        tokio::select! {
            _ = connection.closed() => return,
            Ok(()) = doors.changed() => {}
            _ = news.next(), if is_client => {}
            () = sleep_until(again.unwrap_or_else(Instant::now)), if again.is_some() => {}
        }
    }
}

async fn watch_paths(connection: Connection, is_direct: watch::Sender<bool>) {
    let mut events = connection.path_events();
    while let Some(event) = events.next().await {
        let Ok(PathEvent::Established { id, .. }) = event else {
            continue;
        };
        let path = connection.path(id);
        let friend = path.and_then(|path| path.remote_address().ok());
        if friend.is_some_and(|friend| friend.port() != 443) {
            is_direct.send_replace(true);
        }
    }
}

/// What the program of one home sees.
struct Program {
    world: Arc<World>,
    home: usize,
    real: SocketAddr,
    doors: watch::Sender<Doors>,
    friend: Link,
    is_direct: watch::Receiver<bool>,
    asked: AtomicU32,
}

/// The way there may be longer than the way back.
const UNEVEN: Duration = Duration::from_millis(15);

fn device(home: usize) -> DeviceId {
    DeviceId([home as u8 + 1; 32])
}

impl Outside for Program {
    fn own(&self) -> DeviceId {
        device(self.home)
    }

    fn strict(&self) -> Option<Ipv4Addr> {
        let home = &self.world.homes[self.home];
        let is_strict = home.router.lock().unwrap().kind == Kind::Strict;
        is_strict.then_some(home.outside)
    }

    fn friends(&self) -> Vec<Link> {
        let is_direct = *self.is_direct.borrow();
        vec![Link {
            is_direct,
            ..self.friend
        }]
    }

    async fn changed(&mut self) {
        std::future::pending().await
    }

    async fn ask(&self) -> Option<SocketAddrV4> {
        let home = &self.world.homes[self.home];
        if !self.world.sockets.is_empty() {
            return near().await;
        }
        let number = self.asked.fetch_add(1, Ordering::Relaxed) as u16;
        let server = SocketAddr::from(([198, 51, 100, 1], number));
        let port = home.router.lock().unwrap().send(self.home, server);
        sleep(self.world.distances.server).await;
        Some(SocketAddrV4::new(home.outside, port))
    }

    fn room(&self) -> usize {
        28
    }

    async fn announce(&self, doors: Vec<SocketAddrV4>) {
        // One by one, as iroh takes them.
        self.doors.send_replace([self.real].into());
        for door in doors {
            tokio::task::yield_now().await;
            self.doors.send_modify(|all| {
                all.insert(door.into());
            });
        }
    }
}

async fn near() -> Option<SocketAddrV4> {
    let mut servers = tokio::net::lookup_host(NEAR).await.ok()?;
    let server = servers.find(SocketAddr::is_ipv4)?;
    stun::ask(server, Duration::from_millis(400)).await
}

/// The same with the router of this computer. Both friends live here, so the
/// provider has to let its customers meet each other.
pub async fn meet_here(distances: Distances, patience: Duration) -> Option<Duration> {
    let outside = *near().await.expect("no internet here").ip();
    let bind = async || UdpSocket::bind("0.0.0.0:0").await.unwrap();
    let place = Place::Here(outside, vec![bind().await, bind().await]);
    between([Kind::Strict; 2], place, 0, distances, true, patience).await
}

enum Place {
    /// Every home has a router and an address of its own.
    Apart,
    /// One router of a provider, and one address for both.
    Together,
    Here(Ipv4Addr, Vec<UdpSocket>),
}

/// The same for two customers of one provider who have got one address.
pub async fn neighbours_meet(
    chance: u64,
    distances: Distances,
    patience: Duration,
) -> Option<Duration> {
    let kinds = [Kind::Strict; 2];
    between(kinds, Place::Together, chance, distances, true, patience).await
}

/// Two friends meet through a relay. How long it takes until they have a
/// direct way, `None` if there is none within `patience`.
pub async fn meet(
    kinds: [Kind; 2],
    chance: u64,
    distances: Distances,
    guess: bool,
    patience: Duration,
) -> Option<Duration> {
    between(kinds, Place::Apart, chance, distances, guess, patience).await
}

async fn between(
    kinds: [Kind; 2],
    place: Place,
    chance: u64,
    distances: Distances,
    guess: bool,
    patience: Duration,
) -> Option<Duration> {
    let (mut homes, lines): (Vec<_>, Vec<_>) = kinds
        .into_iter()
        .enumerate()
        .map(|(n, kind)| {
            let (line, packets) = mpsc::unbounded_channel();
            let chance = (chance * 2 + n as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let router = Arc::new(Mutex::new(Router {
                kind,
                port: 1024 + (chance >> 48) as u16 % 60_000,
                last: None,
                known: HashMap::new(),
                chance,
            }));
            let outside = Ipv4Addr::new(203, 0, 113, n as u8 + 1);
            (
                Home {
                    outside,
                    router,
                    line,
                },
                packets,
            )
        })
        .unzip();
    let mut sockets = vec![];
    match place {
        Place::Apart => {}
        Place::Together => {
            homes[1].outside = homes[0].outside;
            homes[1].router = homes[0].router.clone();
        }
        Place::Here(outside, real) => {
            homes.iter_mut().for_each(|home| home.outside = outside);
            sockets = real;
        }
    }
    let world = Arc::new(World {
        homes,
        distances,
        sockets,
    });
    let mut lines = lines.into_iter().enumerate();
    let mut endpoints = lines
        .by_ref()
        .map(|(home, line)| endpoint(&world, home, line));
    let (first, second) = (endpoints.next().unwrap(), endpoints.next().unwrap());

    let dial = async {
        first
            .connect(relayed(1), "localhost")
            .unwrap()
            .await
            .unwrap()
    };
    let answer = async { second.accept().await.unwrap().await.unwrap() };
    let (dialed, answered) = tokio::join!(dial, answer);
    let begun = Instant::now();
    let mut programs = tokio::task::JoinSet::new();
    for home in 0..world.sockets.len() {
        let world = world.clone();
        programs.spawn(async move {
            let mut bytes = [0; 2048];
            loop {
                // Windows tells here about the packets that nobody took.
                if let Ok((len, from)) = world.sockets[home].recv_from(&mut bytes).await {
                    let _ = world.homes[home].line.send((from, bytes[..len].to_vec()));
                }
            }
        });
    }
    let mut ways = vec![];
    for (home, connection) in [dialed, answered].into_iter().enumerate() {
        // What a relay has told iroh when the program started.
        let server = SocketAddr::from(([198, 51, 100, 9], 1));
        let around = &world.homes[home];
        let port = around.router.lock().unwrap().send(home, server);
        let real = match world.sockets.is_empty() {
            true => SocketAddr::from((around.outside, port)),
            // Nobody lives there, and the ports have to be guessed anyway.
            false => SocketAddr::from(([192, 0, 2, 200 + home as u8], 1)),
        };
        let doors = watch::Sender::new(Doors::from([real]));
        let (found, is_direct) = watch::channel(false);
        ways.push(is_direct.clone());
        programs.spawn(knock(connection.clone(), doors.subscribe()));
        programs.spawn(watch_paths(connection, found));
        // The devices greet each other first. One of them hears the other later
        // by the whole way, but they agree when it was, or nearly so.
        let is_later = home as u64 == chance % 2;
        let since = begun + 2 * distances.relay + UNEVEN * u32::from(is_later);
        let ready = since + distances.relay * u32::from(is_later);
        let friend = Link {
            device: device(1 - home),
            session: 1,
            since,
            rtt: 2 * distances.relay,
            is_direct: false,
        };
        let program = Program {
            world: world.clone(),
            home,
            real,
            doors,
            friend,
            is_direct,
            asked: AtomicU32::default(),
        };
        programs.spawn(async move {
            sleep_until(ready).await;
            if guess {
                tend(program).await;
            }
            std::future::pending::<()>().await;
        });
    }
    let both = async {
        for way in &mut ways {
            way.wait_for(|is_direct| *is_direct).await.unwrap();
        }
    };
    let met = timeout(patience, both).await;
    met.is_ok().then(|| begun.elapsed())
}
