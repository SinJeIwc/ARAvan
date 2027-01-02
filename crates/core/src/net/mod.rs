//! Connections to the other devices of the group.

mod album;
mod ask;
mod desk;
mod dialer;
mod download;
mod files;
mod frame;
mod guess;
mod hub;
mod join;
mod own;
mod pace;
mod pictures;
mod reach;
mod screen;
mod session;
mod voice;

use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use aravan_media::screen::Screens;
use aravan_media::sound::Sound;
use aravan_protocol::{
    BlobHash, Body, ChannelId, DeviceId, PROTOCOL_VERSION, ProtocolVersion, UserId, UserKey,
    VerifiedEvent,
};
use iroh::address_lookup::memory::MemoryLookup;
use iroh::endpoint::{
    Connection, ConnectionError, QuicTransportConfig, default_relay_mode, presets,
};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, PublicKey, RelayMap, RelayMode, RelayUrl, SecretKey};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::CoreEvent;
use crate::identity::Identity;
use crate::journal::{Journal, JournalError};
pub use album::AlbumSize;
pub use desk::Stopped;
pub(crate) use dialer::keep_connected;
pub(crate) use files::Files;
use guess::{Doors, Relays};
use hub::Hub;
pub use join::{How, JoinError};
pub use reach::{Reach, Surroundings};
pub use screen::Watching;
pub(crate) use voice::random_take;

/// The version is not a part of it: peers with different versions have to
/// connect to find out who needs an update.
pub const SYNC_ALPN: &[u8] = b"aravan/sync";

/// For devices that are not in the group yet.
pub const JOIN_ALPN: &[u8] = b"aravan/join";

#[derive(Clone, Debug)]
pub enum Network {
    /// Through the public relays of iroh, or through our own one.
    Internet { relay: Option<RelayUrl> },
    /// Only this computer, for tests.
    Local,
    /// Nothing but this relay, with a certificate nobody has checked.
    #[cfg(feature = "testkit")]
    OnlyRelay(RelayMap),
}

#[derive(Clone, Debug)]
pub struct NetConfig {
    pub network: Network,
    /// Version of the application, shown to others.
    pub app: String,
    pub version: ProtocolVersion,
    pub now_ms: fn() -> u64,
    /// How long to wait for a peer that owes us an answer.
    pub patience: Duration,
    /// Pauses between attempts to reach a device.
    pub backoff: [Duration; 5],
    /// Addresses that iroh cannot find out itself.
    pub known: Vec<EndpointAddr>,
    /// How fast the originals of the album may come, in bytes in a second.
    pub album_speed: u64,
    /// They stop when the disk has less place than that.
    pub free_space: u64,
}

impl Default for NetConfig {
    fn default() -> NetConfig {
        NetConfig {
            network: Network::Internet { relay: None },
            app: env!("CARGO_PKG_VERSION").into(),
            version: PROTOCOL_VERSION,
            now_ms: system_now_ms,
            patience: Duration::from_secs(10),
            backoff: [2, 5, 15, 60, 300].map(Duration::from_secs),
            known: vec![],
            // 20 Mbit/s.
            album_speed: 2_500_000,
            free_space: 5 * 1024 * 1024 * 1024,
        }
    }
}

fn system_now_ms() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    now.map_or(0, |now| now.as_millis() as u64)
}

/// Why a session is over.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
pub enum SessionEnd {
    #[error("the connection was closed")]
    Closed,
    #[error("the other side does not know this device")]
    NotWelcome,
    #[error("the protocol versions are not compatible")]
    Incompatible,
    #[error("the other side broke the protocol: {0}")]
    BadPeer(&'static str),
    #[error("there already is a connection to this device")]
    Duplicate,
    #[error("the other side does not answer")]
    Silent,
    #[error("the core has stopped")]
    Stopped,
    #[error("network: {0}")]
    Network(String),
}

impl SessionEnd {
    fn network(error: impl fmt::Display) -> SessionEnd {
        SessionEnd::Network(error.to_string())
    }

    /// Told to the peer when we close the connection.
    fn code(&self) -> u32 {
        match self {
            SessionEnd::Closed | SessionEnd::Stopped | SessionEnd::Network(_) => 0,
            SessionEnd::NotWelcome => 1,
            SessionEnd::Incompatible => 2,
            SessionEnd::BadPeer(_) => 3,
            SessionEnd::Duplicate => 4,
            SessionEnd::Silent => 5,
        }
    }

    /// What the peer told us.
    fn from_close(error: &ConnectionError) -> SessionEnd {
        let ConnectionError::ApplicationClosed(close) = error else {
            return SessionEnd::network(error);
        };
        match close.error_code.into_inner() {
            1 => SessionEnd::NotWelcome,
            2 => SessionEnd::Incompatible,
            4 => SessionEnd::Duplicate,
            _ => SessionEnd::Closed,
        }
    }
}

impl From<Stopped> for SessionEnd {
    fn from(_: Stopped) -> SessionEnd {
        SessionEnd::Stopped
    }
}

#[derive(Debug, thiserror::Error)]
pub enum NodeError {
    #[error(transparent)]
    Journal(#[from] JournalError),
    #[error(transparent)]
    Stopped(#[from] Stopped),
    #[error("cannot use the network: {0}")]
    Network(String),
    #[error("cannot use the folder for files: {0}")]
    Folder(#[from] std::io::Error),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PathInfo {
    /// Without a relay in between.
    pub direct: bool,
    pub rtt_ms: Option<u32>,
}

/// This device in the network of the group.
pub struct Node {
    hub: Arc<Hub>,
    router: Router,
    lookup: MemoryLookup,
    doors: Doors,
    /// Download files, ask friends whether they keep the album, and look for
    /// direct ways to them.
    helpers: [JoinHandle<()>; 3],
}

impl Node {
    /// `folder` is where files are kept.
    pub async fn start(
        journal: Journal,
        identity: Identity,
        folder: PathBuf,
        sound: Arc<dyn Sound>,
        screens: Screens,
        config: NetConfig,
    ) -> Result<Node, NodeError> {
        let network = |e: &dyn fmt::Display| NodeError::Network(e.to_string());
        let builder = match &config.network {
            Network::Internet { relay: None } => Endpoint::builder(presets::N0),
            Network::Internet { relay: Some(url) } => {
                let own = RelayMode::Custom(RelayMap::from(url.clone()));
                Endpoint::builder(presets::N0).relay_mode(own)
            }
            Network::Local => Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .clear_ip_transports()
                .bind_addr("127.0.0.1:0")
                .map_err(|e| network(&e))?,
            #[cfg(feature = "testkit")]
            Network::OnlyRelay(map) => Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Custom(map.clone()))
                .clear_ip_transports()
                .ca_tls_config(iroh::tls::CaTlsConfig::insecure_skip_verify()),
        };
        let lookup = MemoryLookup::from_endpoint_info(config.known.clone());
        let endpoint = builder
            // The key of the device is its address, so nobody can pretend to
            // be it.
            .secret_key(SecretKey::from_bytes(&identity.device.seed()))
            .address_lookup(lookup.clone())
            .transport_config(transport())
            .bind()
            .await
            .map_err(|e| network(&e))?;
        let hub = Arc::new(Hub::new(journal, identity, folder, sound, screens, config)?);
        // The program may have been closed before it had the time.
        hub.confirm_guests().await.map_err(|_| Stopped)?;
        // Who has a relay of their own does not want anyone else to know.
        let near = match hub.config.network {
            Network::Internet { relay: None } => Some(guess::NEAR.to_owned()),
            _ => None,
        };
        let doors = Doors::new(endpoint.clone(), relays(&hub.config.network), near);
        let router = Router::builder(endpoint)
            .accept(SYNC_ALPN, SyncHandler(hub.clone()))
            .accept(JOIN_ALPN, JoinHandler(hub.clone()))
            .spawn();
        Ok(Node {
            helpers: [
                tokio::spawn(files::tend(hub.clone())),
                tokio::spawn(album::tend(hub.clone())),
                tokio::spawn(guess::tend(Relays::of(hub.clone(), doors.clone()))),
            ],
            hub,
            router,
            lookup,
            doors,
        })
    }

    pub fn device(&self) -> DeviceId {
        self.hub.identity.device.id()
    }

    /// Where this device can be reached right now.
    pub fn addr(&self) -> EndpointAddr {
        self.router.endpoint().addr()
    }

    /// Tells where a device is, if iroh cannot find it out itself.
    pub fn add_addr(&self, addr: EndpointAddr) {
        self.lookup.add_endpoint_info(addr);
    }

    pub fn events(&self) -> broadcast::Receiver<CoreEvent> {
        self.hub.events.subscribe()
    }

    /// Devices we are talking to.
    pub fn connected(&self) -> Vec<DeviceId> {
        self.hub.connected()
    }

    pub(crate) fn hub(&self) -> &Arc<Hub> {
        &self.hub
    }

    pub(crate) fn files(&self) -> &Files {
        &self.hub.files
    }

    pub(crate) async fn keepers(&self, file: BlobHash) -> HashSet<UserId> {
        album::keepers(&self.hub, file).await
    }

    /// Reads or changes the history on its own thread.
    pub async fn journal<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Journal) -> T + Send + 'static,
    ) -> Result<T, Stopped> {
        self.hub.desk.run(f).await
    }

    /// Writes an event and sends it to everyone who is connected.
    pub async fn write(
        &self,
        channel: Option<ChannelId>,
        body: Body,
    ) -> Result<VerifiedEvent, NodeError> {
        self.hub.write(channel, body).await
    }

    /// See [`Hub::decide`].
    pub(crate) async fn decide(
        &self,
        owner: Option<UserKey>,
        decisions: impl FnOnce(&mut Journal) -> Vec<Body> + Send + 'static,
    ) -> Result<(), NodeError> {
        self.hub.decide(owner, decisions).await
    }

    /// See [`Hub::write_with`].
    pub(crate) async fn write_with(
        &self,
        write: impl FnOnce(&mut Journal, &Identity, u64) -> Result<Vec<VerifiedEvent>, JournalError>
        + Send
        + 'static,
    ) -> Result<Vec<VerifiedEvent>, NodeError> {
        self.hub.write_with(write).await
    }

    /// Connects to a device. Returns when both sides have agreed to talk; the
    /// session goes on in the background.
    pub async fn dial(&self, addr: impl Into<EndpointAddr>) -> Result<(), SessionEnd> {
        let connecting = self.router.endpoint().connect(addr, SYNC_ALPN);
        let connection = connecting.await.map_err(SessionEnd::network)?;
        session::dial(self.hub.clone(), connection).await
    }

    pub fn now_ms(&self) -> u64 {
        self.hub.now_ms()
    }

    /// Whose device this is, `None` if it is not in the group.
    pub async fn owner(&self, device: DeviceId) -> Result<Option<UserId>, Stopped> {
        self.hub.owner(device).await.map_err(|_| Stopped)
    }

    /// How the connected devices are reached.
    pub fn paths(&self) -> Vec<(DeviceId, PathInfo)> {
        self.hub.paths()
    }

    /// What this computer looks like from the internet. Takes a few seconds.
    pub async fn surroundings(&self) -> Surroundings {
        let config = &self.hub.config;
        match config.network {
            Network::Local => reach::nobody_around(),
            _ => reach::look_around(&self.doors, config.patience).await,
        }
    }

    /// Number of open sessions. For a moment there can be two with one device.
    pub fn sessions(&self) -> usize {
        self.hub.sessions()
    }

    /// Breaks the connection to a device. It will be dialed again.
    pub fn disconnect(&self, device: DeviceId) {
        self.hub.disconnect(device);
    }

    pub async fn stop(&self) {
        self.hub.leave_room().await;
        self.hub.leave().await;
        if let Err(e) = self.router.shutdown().await {
            tracing::warn!("the network did not stop cleanly: {e}");
        }
        self.hub.desk.stop().await;
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        for helper in &self.helpers {
            helper.abort();
        }
        self.hub.shows.close();
        self.hub.moved();
    }
}

/// Those that this network goes through.
fn relays(network: &Network) -> RelayMap {
    match network {
        Network::Internet { relay: None } => default_relay_mode().relay_map(),
        Network::Internet { relay: Some(url) } => RelayMap::from(url.clone()),
        Network::Local => RelayMap::empty(),
        #[cfg(feature = "testkit")]
        Network::OnlyRelay(map) => map.clone(),
    }
}

/// When the connection is slow, sound waits here to be sent. The oldest is
/// thrown away first, and a third of a second of it is late enough.
const SOUND_WAITING: usize = 4 * 1024;

fn transport() -> QuicTransportConfig {
    let builder = QuicTransportConfig::builder();
    builder.datagram_send_buffer_size(SOUND_WAITING).build()
}

/// For work with the disk, which would hold up the network.
pub(crate) async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => done,
        Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
        // The program is about to end, and nobody needs the answer.
        Err(_) => std::future::pending().await,
    }
}

/// How far one clock is ahead of another. The other one comes from the network
/// and may be any number.
fn ahead(clock_ms: u64, other_ms: u64) -> i64 {
    let ahead = i128::from(clock_ms) - i128::from(other_ms);
    ahead.clamp(i64::MIN.into(), i64::MAX.into()) as i64
}

fn device_of(key: PublicKey) -> DeviceId {
    DeviceId(*key.as_bytes())
}

/// Fails for an id that is not a public key: it came from a damaged link.
fn endpoint_id(device: DeviceId) -> Result<PublicKey, SessionEnd> {
    PublicKey::from_bytes(&device.0).map_err(SessionEnd::network)
}

struct SyncHandler(Arc<Hub>);

impl fmt::Debug for SyncHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SyncHandler")
    }
}

impl ProtocolHandler for SyncHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        session::accept(self.0.clone(), connection).await;
        Ok(())
    }
}

struct JoinHandler(Arc<Hub>);

impl fmt::Debug for JoinHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JoinHandler")
    }
}

impl ProtocolHandler for JoinHandler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        join::admit(self.0.clone(), connection).await;
        Ok(())
    }
}
