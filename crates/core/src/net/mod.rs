//! Connections to the other devices of the group.

mod desk;
mod frame;
mod hub;
mod join;
mod session;

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{
    Body, ChannelId, DeviceId, PROTOCOL_VERSION, ProtocolVersion, VerifiedEvent,
};
use iroh::address_lookup::memory::MemoryLookup;
use iroh::endpoint::{Connection, ConnectionError, presets};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, PublicKey, RelayMap, RelayMode, RelayUrl, SecretKey};
use tokio::sync::broadcast;

use crate::CoreEvent;
use crate::identity::Identity;
use crate::journal::{Journal, JournalError};
pub use desk::Stopped;
use hub::Hub;
pub use join::{How, JoinError};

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
}

impl Default for NetConfig {
    fn default() -> NetConfig {
        NetConfig {
            network: Network::Internet { relay: None },
            app: env!("CARGO_PKG_VERSION").into(),
            version: PROTOCOL_VERSION,
            now_ms: system_now_ms,
            patience: Duration::from_secs(10),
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
}

/// This device in the network of the group.
pub struct Node {
    hub: Arc<Hub>,
    router: Router,
    lookup: MemoryLookup,
}

impl Node {
    pub async fn start(
        journal: Journal,
        identity: Identity,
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
        };
        let lookup = MemoryLookup::new();
        let endpoint = builder
            // The key of the device is its address, so nobody can pretend to
            // be it.
            .secret_key(SecretKey::from_bytes(&identity.device.seed()))
            .address_lookup(lookup.clone())
            .bind()
            .await
            .map_err(|e| network(&e))?;
        let hub = Arc::new(Hub::new(journal, identity, config));
        let router = Router::builder(endpoint)
            .accept(SYNC_ALPN, SyncHandler(hub.clone()))
            .accept(JOIN_ALPN, JoinHandler(hub.clone()))
            .spawn();
        Ok(Node {
            hub,
            router,
            lookup,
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

    /// Connects to a device. Returns when both sides have agreed to talk; the
    /// session goes on in the background.
    pub async fn dial(&self, addr: impl Into<EndpointAddr>) -> Result<(), SessionEnd> {
        let connecting = self.router.endpoint().connect(addr, SYNC_ALPN);
        let connection = connecting.await.map_err(SessionEnd::network)?;
        session::dial(self.hub.clone(), connection).await
    }

    pub async fn stop(self) {
        self.hub.close_all();
        if let Err(e) = self.router.shutdown().await {
            tracing::warn!("the network did not stop cleanly: {e}");
        }
        self.hub.desk.stop().await;
    }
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
