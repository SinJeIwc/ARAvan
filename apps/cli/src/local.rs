//! For tests with `--local`, where nothing leaves this computer.

use std::path::PathBuf;

use aravan_core::Core;
use aravan_core::identity::{IdentityError, KeyStore};
use iroh::EndpointAddr;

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

pub fn address(core: &Core) -> String {
    let addr = core.node().addr();
    let ips: Vec<String> = addr.ip_addrs().map(|ip| ip.to_string()).collect();
    format!("{}@{}", addr.id, ips.join(","))
}

pub fn parse(text: &str) -> Result<EndpointAddr, String> {
    let bad = || format!("Непонятный адрес: {text}");
    let (id, ip) = text.trim().split_once('@').ok_or_else(bad)?;
    let id = id.parse().map_err(|_| bad())?;
    Ok(EndpointAddr::new(id).with_ip_addr(ip.parse().map_err(|_| bad())?))
}
