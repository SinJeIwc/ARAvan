//! Who we are in a group, and the keys that prove it.

#[cfg(any(test, feature = "testkit"))]
use std::sync::Mutex;

use aravan_protocol::{DeviceCert, DeviceKey, GroupId, Hlc, Signature, UserId, UserKey};

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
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

/// What this computer signs with in its group. It is enough to talk, but not to
/// add another computer: only the person can do that, see [`Keys::user`].
#[derive(Clone)]
pub struct Identity {
    pub device: DeviceKey,
    pub cert: DeviceCert,
}

impl Identity {
    pub fn new(user: &UserKey, device: DeviceKey, group: GroupId) -> Identity {
        let cert = user.certify(group, device.id());
        Identity { device, cert }
    }

    pub fn user(&self) -> UserId {
        self.cert.user
    }

    pub fn group(&self) -> GroupId {
        self.cert.group
    }
}

/// What the key store holds for a profile.
#[derive(Clone)]
pub struct Keys {
    pub identity: Identity,
    /// The key of the person. Whoever steals it is that person for good, so it
    /// stays here only until the 24 words are written down.
    pub user: Option<UserKey>,
}

/// What there was before the keys that a person has now. They need it if they
/// do not reach the group that they are on their way to.
pub struct Left {
    /// Of the history that belongs to it.
    pub number: u32,
    pub record: Vec<u8>,
}

/// The record is written whole, so a power loss cannot leave half of it:
/// version, device seed, group, user, signature of the certificate, and the
/// user seed if it is still here.
const RECORD_VERSION: u8 = 2;
/// The number of the old history, the length of the new record, that record,
/// and the old one.
const LEAVING_VERSION: u8 = 3;
/// Of protocol 2. The history of that group cannot be read any more either.
const OUTDATED_VERSION: u8 = 1;

impl Keys {
    /// A new person in this group.
    pub fn of_newcomer(group: GroupId) -> Result<Keys, IdentityError> {
        let user = UserKey::from_seed(random()?);
        let device = DeviceKey::from_seed(random()?);
        Ok(Keys {
            identity: Identity::new(&user, device, group),
            user: Some(user),
        })
    }

    /// A person who has the 24 words, on a new device.
    pub fn of_member(user: &UserKey, group: GroupId) -> Result<Keys, IdentityError> {
        let device = DeviceKey::from_seed(random()?);
        Ok(Keys {
            identity: Identity::new(user, device, group),
            user: None,
        })
    }

    /// `None` if the profile is new.
    pub fn load(store: &dyn KeyStore) -> Result<Option<Keys>, IdentityError> {
        let Some(record) = store.load()? else {
            return Ok(None);
        };
        let record = match leaving(&record)? {
            Some((new, _)) => new,
            None => &record,
        };
        match record.split_first() {
            Some((&RECORD_VERSION, rest)) => {
                Keys::read(rest).map(Some).ok_or(IdentityError::Damaged)
            }
            Some((&OUTDATED_VERSION, seeds)) if seeds.len() == 64 => Ok(None),
            _ => Err(IdentityError::Damaged),
        }
    }

    pub fn save(&self, store: &dyn KeyStore) -> Result<(), IdentityError> {
        self.save_leaving(store, None)
    }

    pub fn save_leaving(
        &self,
        store: &dyn KeyStore,
        left: Option<&Left>,
    ) -> Result<(), IdentityError> {
        let new = self.record();
        let Some(left) = left else {
            return store.save(&new);
        };
        let mut record = vec![LEAVING_VERSION];
        record.extend(left.number.to_le_bytes());
        record.push(new.len() as u8);
        record.extend(new);
        record.extend(&left.record);
        store.save(&record)
    }

    fn record(&self) -> Vec<u8> {
        let Identity { device, cert } = &self.identity;
        let mut record = vec![RECORD_VERSION];
        record.extend(device.seed());
        record.extend(cert.group.0);
        record.extend(cert.user.0);
        record.extend(cert.sig.to_bytes());
        record.extend(self.user.iter().flat_map(UserKey::seed));
        record
    }

    fn read(record: &[u8]) -> Option<Keys> {
        let (device, rest) = record.split_first_chunk()?;
        let (group, rest) = rest.split_first_chunk()?;
        let (user, rest) = rest.split_first_chunk()?;
        let (sig, seed) = rest.split_first_chunk()?;
        let device = DeviceKey::from_seed(*device);
        let cert = DeviceCert {
            group: GroupId(*group),
            user: UserId(*user),
            device: device.id(),
            sig: Signature::from_bytes(sig),
        };
        let user = match seed {
            [] => None,
            seed => Some(UserKey::from_seed(seed.try_into().ok()?)),
        };
        let is_right = cert.verify() && user.iter().all(|user| user.id() == cert.user);
        let identity = Identity { device, cert };
        is_right.then_some(Keys { identity, user })
    }
}

impl Left {
    /// `None` if the person is not on their way.
    pub fn load(store: &dyn KeyStore) -> Result<Option<Left>, IdentityError> {
        let Some(record) = store.load()? else {
            return Ok(None);
        };
        Ok(leaving(&record)?.map(|(_, left)| left))
    }
}

/// The new record and what was there before it.
fn leaving(record: &[u8]) -> Result<Option<(&[u8], Left)>, IdentityError> {
    let Some((&LEAVING_VERSION, rest)) = record.split_first() else {
        return Ok(None);
    };
    let read = || {
        let (number, rest) = rest.split_first_chunk()?;
        let (&length, rest) = rest.split_first()?;
        let (new, record) = rest.split_at_checked(length.into())?;
        let left = Left {
            number: u32::from_le_bytes(*number),
            record: record.into(),
        };
        Some((new, left))
    };
    read().map(Some).ok_or(IdentityError::Damaged)
}

/// A group that is about to appear. Its id is made of its founder, so the two
/// are made together.
pub struct Founding {
    pub keys: Keys,
    pub at: Hlc,
    pub nonce: [u8; 16],
}

impl Founding {
    pub fn new(now_ms: u64) -> Result<Founding, IdentityError> {
        let user = UserKey::from_seed(random()?);
        let device = DeviceKey::from_seed(random()?);
        let mut nonce = [0; 16];
        nonce.copy_from_slice(&random()?[..16]);
        let at = Hlc { ms: now_ms, c: 0 };
        let group = GroupId::derive(user.id(), device.id(), at, nonce);
        let keys = Keys {
            identity: Identity::new(&user, device, group),
            user: Some(user),
        };
        Ok(Founding { keys, at, nonce })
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
    use aravan_protocol::DeviceId;

    const GROUP: GroupId = GroupId([9; 32]);

    fn ids(keys: &Keys) -> (UserId, DeviceId, GroupId) {
        let identity = &keys.identity;
        (identity.user(), identity.device.id(), identity.group())
    }

    fn reloaded(keys: &Keys) -> Keys {
        let store = MemoryKeyStore::default();
        keys.save(&store).unwrap();
        Keys::load(&store).unwrap().unwrap()
    }

    #[test]
    fn keys_survive_a_reload() {
        assert!(Keys::load(&MemoryKeyStore::default()).unwrap().is_none());
        let keys = Keys::of_newcomer(GROUP).unwrap();
        let loaded = reloaded(&keys);
        assert_eq!(ids(&loaded), ids(&keys));
        assert_eq!(loaded.identity.cert, keys.identity.cert);
        assert_eq!(loaded.user.unwrap().id(), keys.identity.user());
    }

    #[test]
    fn everyone_is_different() {
        let a = Keys::of_newcomer(GROUP).unwrap();
        let b = Keys::of_newcomer(GROUP).unwrap();
        assert_ne!(a.identity.user(), b.identity.user());
        assert_ne!(a.identity.device.id(), b.identity.device.id());
        assert_ne!(a.identity.user().0, a.identity.device.id().0);
    }

    #[test]
    fn member_keeps_the_user_and_changes_the_device() {
        let lost = Keys::of_newcomer(GROUP).unwrap();
        let found = Keys::of_member(&lost.user.unwrap(), GROUP).unwrap();
        assert_eq!(found.identity.user(), lost.identity.user());
        assert_ne!(found.identity.device.id(), lost.identity.device.id());
        assert!(found.identity.cert.verify());
    }

    /// Someone who has the computer must not become the person.
    #[test]
    fn forgotten_key_of_the_person_is_not_in_the_record() {
        let mut keys = Keys::of_newcomer(GROUP).unwrap();
        let seed = keys.user.take().unwrap().seed();
        let store = MemoryKeyStore::default();
        keys.save(&store).unwrap();
        let record = store.load().unwrap().unwrap();
        assert!(!record.windows(32).any(|part| part == seed));
        let loaded = Keys::load(&store).unwrap().unwrap();
        assert!(loaded.user.is_none());
        assert_eq!(ids(&loaded), ids(&keys));
    }

    #[test]
    fn whoever_is_on_their_way_has_both_keys() {
        let store = MemoryKeyStore::default();
        let (old, new) = (Keys::of_newcomer(GROUP).unwrap(), GroupId([8; 32]));
        let new = Keys::of_newcomer(new).unwrap();
        old.save(&store).unwrap();
        assert!(Left::load(&store).unwrap().is_none());
        let record = store.load().unwrap().unwrap();
        let left = Left { number: 7, record };
        new.save_leaving(&store, Some(&left)).unwrap();
        assert_eq!(ids(&Keys::load(&store).unwrap().unwrap()), ids(&new));
        let both = store.load().unwrap().unwrap();
        // Credential Manager does not take more.
        assert!(both.len() < 2560);

        let left = Left::load(&store).unwrap().unwrap();
        assert_eq!(left.number, 7);
        store.save(&left.record).unwrap();
        assert_eq!(ids(&Keys::load(&store).unwrap().unwrap()), ids(&old));

        for length in 1..6 + 193 {
            store.save(&both[..length]).unwrap();
            assert!(Keys::load(&store).is_err(), "{length}");
        }
    }

    #[test]
    fn founder_is_a_part_of_the_group_id() {
        let founding = Founding::new(5).unwrap();
        let (user, device, group) = ids(&founding.keys);
        let id = GroupId::derive(user, device, founding.at, founding.nonce);
        assert_eq!(id, group);
        assert!(founding.keys.identity.cert.verify());
    }

    #[test]
    fn damaged_record_is_an_error() {
        let store = MemoryKeyStore::default();
        Keys::of_newcomer(GROUP).unwrap().save(&store).unwrap();
        let good = store.load().unwrap().unwrap();
        let mut records = vec![vec![], vec![1; 64], vec![9; 65], vec![2; 193], vec![3; 193]];
        records.extend((0..good.len()).map(|n| good[..n].to_vec()));
        // Without the key of the person the record is as good as before.
        records.retain(|record| record.len() != 161);
        records.extend((0..good.len()).map(|n| {
            let mut wrong = good.clone();
            wrong[n] ^= 0x40;
            wrong
        }));
        for record in records {
            store.save(&record).unwrap();
            let loaded = Keys::load(&store);
            assert!(matches!(loaded, Err(IdentityError::Damaged)), "{record:?}");
        }
    }

    #[test]
    fn keys_of_an_older_version_do_not_count() {
        let store = MemoryKeyStore::default();
        store.save(&[1; 65]).unwrap();
        assert!(Keys::load(&store).unwrap().is_none());
    }

    /// Uses the real key store of this computer: run it by hand with
    /// `cargo test -p aravan-core -- --ignored os_key_store`.
    #[test]
    #[ignore = "touches the key store of the system"]
    fn os_key_store_round_trips() {
        let store = OsKeyStore {
            profile: "test-os-key-store".into(),
        };
        store.delete().unwrap();
        assert!(store.load().unwrap().is_none());
        let keys = Keys::of_newcomer(GROUP).unwrap();
        keys.save(&store).unwrap();
        let loaded = Keys::load(&store).unwrap().unwrap();
        store.delete().unwrap();
        assert_eq!(ids(&loaded), ids(&keys));
        assert!(store.load().unwrap().is_none());
    }
}
