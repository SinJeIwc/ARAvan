//! Who we are: the key of the person and the key of this device.

#[cfg(any(test, feature = "testkit"))]
use std::sync::Mutex;

use aravan_protocol::{DeviceKey, UserKey};

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("this profile already belongs to someone")]
    AlreadyExists,
    #[error("the saved keys are damaged")]
    Damaged,
    #[error("the recovery phrase is not 24 valid words")]
    BadPhrase,
    #[error("the system key store is not available: {0}")]
    Unavailable(String),
}

/// Where the secret record of a profile lives.
pub trait KeyStore: Send + Sync {
    fn load(&self) -> Result<Option<Vec<u8>>, IdentityError>;
    fn save(&self, record: &[u8]) -> Result<(), IdentityError>;
    fn delete(&self) -> Result<(), IdentityError>;
}

/// Credential Manager on Windows, Keychain on macOS, Secret Service on Linux.
pub struct OsKeyStore {
    pub profile: String,
}

/// Forgets everything when dropped.
#[cfg(any(test, feature = "testkit"))]
#[derive(Default)]
pub struct MemoryKeyStore(Mutex<Option<Vec<u8>>>);

#[derive(Clone)]
pub struct Identity {
    pub user: UserKey,
    pub device: DeviceKey,
}

/// The record is written whole, so a power loss cannot leave half of it.
const RECORD_VERSION: u8 = 1;

impl Identity {
    /// `None` if the profile is new.
    pub fn load(keys: &dyn KeyStore) -> Result<Option<Identity>, IdentityError> {
        let Some(record) = keys.load()? else {
            return Ok(None);
        };
        let seeds: &[u8; 64] = match record.split_first() {
            Some((&RECORD_VERSION, seeds)) => {
                seeds.try_into().map_err(|_| IdentityError::Damaged)?
            }
            _ => return Err(IdentityError::Damaged),
        };
        let (user, device) = seeds.split_at(32);
        let seed = |half: &[u8]| half.try_into().expect("half of 64 bytes");
        Ok(Some(Identity {
            user: UserKey::from_seed(seed(user)),
            device: DeviceKey::from_seed(seed(device)),
        }))
    }

    /// A new person.
    pub fn create(keys: &dyn KeyStore) -> Result<Identity, IdentityError> {
        Identity::save_new(keys, UserKey::from_seed(random()?))
    }

    /// The person with this recovery phrase, on a new device.
    pub fn recover(keys: &dyn KeyStore, phrase: &str) -> Result<Identity, IdentityError> {
        let user = UserKey::from_phrase(phrase).map_err(|_| IdentityError::BadPhrase)?;
        Identity::save_new(keys, user)
    }

    fn save_new(keys: &dyn KeyStore, user: UserKey) -> Result<Identity, IdentityError> {
        if keys.load()?.is_some() {
            return Err(IdentityError::AlreadyExists);
        }
        let device = DeviceKey::from_seed(random()?);
        let record = [&[RECORD_VERSION][..], &user.seed(), &device.seed()].concat();
        keys.save(&record)?;
        Ok(Identity { user, device })
    }
}

/// Random bytes from the operating system.
pub(crate) fn random() -> Result<[u8; 32], IdentityError> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(unavailable)?;
    Ok(bytes)
}

impl OsKeyStore {
    fn entry(&self) -> Result<keyring::Entry, IdentityError> {
        keyring::Entry::new("aravan", &self.profile).map_err(unavailable)
    }
}

impl KeyStore for OsKeyStore {
    fn load(&self) -> Result<Option<Vec<u8>>, IdentityError> {
        match self.entry()?.get_secret() {
            Ok(record) => Ok(Some(record)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(unavailable(e)),
        }
    }

    fn save(&self, record: &[u8]) -> Result<(), IdentityError> {
        self.entry()?.set_secret(record).map_err(unavailable)
    }

    fn delete(&self) -> Result<(), IdentityError> {
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(unavailable(e)),
        }
    }
}

#[cfg(any(test, feature = "testkit"))]
impl KeyStore for MemoryKeyStore {
    fn load(&self) -> Result<Option<Vec<u8>>, IdentityError> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn save(&self, record: &[u8]) -> Result<(), IdentityError> {
        *self.0.lock().unwrap() = Some(record.to_vec());
        Ok(())
    }

    fn delete(&self) -> Result<(), IdentityError> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

fn unavailable(error: impl std::fmt::Display) -> IdentityError {
    IdentityError::Unavailable(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(identity: &Identity) -> (aravan_protocol::UserId, aravan_protocol::DeviceId) {
        (identity.user.id(), identity.device.id())
    }

    #[test]
    fn identity_survives_reload() {
        let keys = MemoryKeyStore::default();
        assert!(Identity::load(&keys).unwrap().is_none());
        let created = Identity::create(&keys).unwrap();
        let loaded = Identity::load(&keys).unwrap().unwrap();
        assert_eq!(ids(&created), ids(&loaded));
        assert_ne!(created.user.id().0, created.device.id().0);
    }

    #[test]
    fn every_identity_is_different() {
        let a = Identity::create(&MemoryKeyStore::default()).unwrap();
        let b = Identity::create(&MemoryKeyStore::default()).unwrap();
        assert_ne!(a.user.id(), b.user.id());
        assert_ne!(a.device.id(), b.device.id());
    }

    #[test]
    fn create_and_recover_do_not_overwrite() {
        let keys = MemoryKeyStore::default();
        let first = Identity::create(&keys).unwrap();
        let phrase = first.user.to_phrase();
        let again = Identity::create(&keys);
        assert!(matches!(again, Err(IdentityError::AlreadyExists)));
        let again = Identity::recover(&keys, &phrase);
        assert!(matches!(again, Err(IdentityError::AlreadyExists)));
        assert_eq!(ids(&Identity::load(&keys).unwrap().unwrap()), ids(&first));
    }

    #[test]
    fn recover_keeps_the_user_and_changes_the_device() {
        let lost = Identity::create(&MemoryKeyStore::default()).unwrap();
        let keys = MemoryKeyStore::default();
        let found = Identity::recover(&keys, &lost.user.to_phrase()).unwrap();
        assert_eq!(found.user.id(), lost.user.id());
        assert_ne!(found.device.id(), lost.device.id());
        assert_eq!(ids(&Identity::load(&keys).unwrap().unwrap()), ids(&found));
    }

    #[test]
    fn bad_phrase_saves_nothing() {
        let keys = MemoryKeyStore::default();
        let bad = Identity::recover(&keys, "abandon abandon");
        assert!(matches!(bad, Err(IdentityError::BadPhrase)));
        assert!(keys.load().unwrap().is_none());
    }

    #[test]
    fn damaged_record_is_an_error_and_is_kept() {
        for record in [vec![], vec![1; 64], vec![9; 65]] {
            let keys = MemoryKeyStore::default();
            keys.save(&record).unwrap();
            let loaded = Identity::load(&keys);
            assert!(matches!(loaded, Err(IdentityError::Damaged)));
            assert!(Identity::create(&keys).is_err());
            assert_eq!(keys.load().unwrap(), Some(record));
        }
    }

    /// Uses the real key store of this computer: run it by hand with
    /// `cargo test -p aravan-core -- --ignored os_key_store`.
    #[test]
    #[ignore = "touches the key store of the system"]
    fn os_key_store_round_trips() {
        let keys = OsKeyStore {
            profile: "test-os-key-store".into(),
        };
        keys.delete().unwrap();
        assert!(keys.load().unwrap().is_none());
        let created = Identity::create(&keys).unwrap();
        let loaded = Identity::load(&keys).unwrap().unwrap();
        keys.delete().unwrap();
        assert_eq!(ids(&created), ids(&loaded));
        assert!(keys.load().unwrap().is_none());
    }
}
