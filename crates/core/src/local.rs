//! For trying things out on one computer, where nothing leaves it.

use std::path::PathBuf;

use iroh::EndpointAddr;

use crate::Core;
use crate::identity::{IdentityError, KeyStore};

/// Keys in an open file. Never used for a real group: anyone could read them.
pub struct FileKeys(pub PathBuf);

fn unavailable(error: std::io::Error) -> IdentityError {
    IdentityError::Unavailable(error.to_string())
}

impl KeyStore for FileKeys {
    fn load(&self) -> Result<Option<Vec<u8>>, IdentityError> {
        match std::fs::read(&self.0) {
            Ok(record) => Ok(Some(record)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(unavailable(e)),
        }
    }

    fn save(&self, record: &[u8]) -> Result<(), IdentityError> {
        std::fs::write(&self.0, record).map_err(unavailable)
    }

    fn delete(&self) -> Result<(), IdentityError> {
        std::fs::remove_file(&self.0).map_err(unavailable)
    }
}

/// Where to find this device, for [`parse`].
pub fn address(core: &Core) -> String {
    let addr = core.node().addr();
    let ips: Vec<String> = addr.ip_addrs().map(|ip| ip.to_string()).collect();
    format!("{}@{}", addr.id, ips.join(","))
}

/// `None` if it is not an address.
pub fn parse(text: &str) -> Option<EndpointAddr> {
    let (id, ip) = text.trim().split_once('@')?;
    let addr = EndpointAddr::new(id.parse().ok()?);
    Some(addr.with_ip_addr(ip.parse().ok()?))
}
