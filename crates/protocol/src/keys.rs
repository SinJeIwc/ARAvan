//! User and device keys, the recovery phrase and device certificates.

use std::fmt;

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::ids::{DeviceId, GroupId, UserId};

pub use ed25519_dalek::Signature;

/// Every signature covers `domain ‖ 0x00 ‖ msg`, so a signature made for one
/// purpose cannot be replayed for another.
pub const DOMAIN_DEVICE_CERT: &[u8] = b"aravan/device-cert/v1";
pub const DOMAIN_DEVICE_REVOKE: &[u8] = b"aravan/device-revoke/v1";
pub const DOMAIN_EVENT: &[u8] = b"aravan/event/v1";
pub const DOMAIN_INVITE: &[u8] = b"aravan/invite/v2";
pub const DOMAIN_PASS: &[u8] = b"aravan/pass/v1";

#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum KeyError {
    #[error("the recovery phrase is not 24 valid words")]
    BadPhrase,
}

/// The key that is the person. Certifies the devices and revokes them. It is
/// the recovery phrase, and once the person has written that down, it is
/// nowhere else.
#[derive(Clone)]
pub struct UserKey(SigningKey);

/// The key of one device. Signs events and invites.
#[derive(Clone)]
pub struct DeviceKey(SigningKey);

impl UserKey {
    pub fn from_seed(seed: [u8; 32]) -> UserKey {
        UserKey(SigningKey::from_bytes(&seed))
    }

    pub fn seed(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    pub fn id(&self) -> UserId {
        UserId(self.0.verifying_key().to_bytes())
    }

    /// 24 English BIP39 words that encode the seed directly.
    pub fn to_phrase(&self) -> String {
        bip39::Mnemonic::from_entropy(&self.seed())
            .expect("32 bytes is a valid BIP39 entropy length")
            .to_string()
    }

    /// Accepts any letter case and any amount of whitespace between words.
    pub fn from_phrase(phrase: &str) -> Result<UserKey, KeyError> {
        let words: Vec<String> = phrase.split_whitespace().map(str::to_lowercase).collect();
        let mnemonic =
            bip39::Mnemonic::parse_normalized(&words.join(" ")).map_err(|_| KeyError::BadPhrase)?;
        let seed = mnemonic
            .to_entropy()
            .try_into()
            .map_err(|_| KeyError::BadPhrase)?;
        Ok(UserKey::from_seed(seed))
    }

    pub fn certify(&self, group: GroupId, device: DeviceId) -> DeviceCert {
        let user = self.id();
        let sig = self.sign(DOMAIN_DEVICE_CERT, &cert_message(group, user, device));
        DeviceCert {
            group,
            user,
            device,
            sig,
        }
    }

    /// Revokes a device of this person: its events after `last_valid_seq` do
    /// not count. The thief of a device does not have this key.
    pub fn sign_revocation(
        &self,
        group: GroupId,
        device: DeviceId,
        last_valid_seq: u64,
    ) -> Signature {
        let msg = revocation_message(group, self.id(), device, last_valid_seq);
        self.sign(DOMAIN_DEVICE_REVOKE, &msg)
    }

    pub fn sign(&self, domain: &[u8], msg: &[u8]) -> Signature {
        self.0.sign(&signed_bytes(domain, msg))
    }
}

impl DeviceKey {
    pub fn from_seed(seed: [u8; 32]) -> DeviceKey {
        DeviceKey(SigningKey::from_bytes(&seed))
    }

    pub fn seed(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    pub fn id(&self) -> DeviceId {
        DeviceId(self.0.verifying_key().to_bytes())
    }

    pub fn sign(&self, domain: &[u8], msg: &[u8]) -> Signature {
        self.0.sign(&signed_bytes(domain, msg))
    }
}

impl fmt::Debug for UserKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "UserKey({:?})", self.id())
    }
}

impl fmt::Debug for DeviceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceKey({:?})", self.id())
    }
}

/// The user's statement "this device is mine in this group".
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct DeviceCert {
    pub group: GroupId,
    pub user: UserId,
    pub device: DeviceId,
    pub sig: Signature,
}

impl DeviceCert {
    pub fn verify(&self) -> bool {
        let msg = cert_message(self.group, self.user, self.device);
        verify_sig(&self.user.0, DOMAIN_DEVICE_CERT, &msg, &self.sig)
    }
}

/// The key of an invite. Whoever has the link has the seed.
pub(crate) struct InviteKey(SigningKey);

impl InviteKey {
    pub fn from_seed(seed: &[u8; 32]) -> InviteKey {
        InviteKey(SigningKey::from_bytes(seed))
    }

    pub fn public(&self) -> [u8; 32] {
        self.0.verifying_key().to_bytes()
    }

    pub fn sign(&self, domain: &[u8], msg: &[u8]) -> Signature {
        self.0.sign(&signed_bytes(domain, msg))
    }
}

/// Checks a signature made by [`UserKey::sign_revocation`].
pub fn verify_revocation(
    group: GroupId,
    user: UserId,
    device: DeviceId,
    last_valid_seq: u64,
    sig: &Signature,
) -> bool {
    let msg = revocation_message(group, user, device, last_valid_seq);
    verify_sig(&user.0, DOMAIN_DEVICE_REVOKE, &msg, sig)
}

/// `false` for a wrong signature and for bytes that are not a public key.
/// Strict verification: weak keys and malleable signatures are refused, so
/// all peers agree on what is valid.
pub fn verify_sig(key: &[u8; 32], domain: &[u8], msg: &[u8], sig: &Signature) -> bool {
    VerifyingKey::from_bytes(key)
        .is_ok_and(|key| key.verify_strict(&signed_bytes(domain, msg), sig).is_ok())
}

fn signed_bytes(domain: &[u8], msg: &[u8]) -> Vec<u8> {
    [domain, &[0], msg].concat()
}

fn cert_message(group: GroupId, user: UserId, device: DeviceId) -> Vec<u8> {
    [group.0, user.0, device.0].concat()
}

fn revocation_message(
    group: GroupId,
    user: UserId,
    device: DeviceId,
    last_valid_seq: u64,
) -> Vec<u8> {
    let mut msg = cert_message(group, user, device);
    msg.extend(last_valid_seq.to_le_bytes());
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrase_has_24_words_and_round_trips() {
        let k = UserKey::from_seed([7; 32]);
        let phrase = k.to_phrase();
        assert_eq!(phrase.split_whitespace().count(), 24);
        assert_eq!(UserKey::from_phrase(&phrase).unwrap().id(), k.id());
        let messy = format!("  {}  ", phrase.to_uppercase().replace(' ', "   "));
        assert_eq!(UserKey::from_phrase(&messy).unwrap().id(), k.id());
    }

    /// The examples of BIP39. A paper from years ago has to work.
    #[test]
    fn words_never_change() {
        let zoo = format!("{}vote", "zoo ".repeat(23));
        let abandon = format!("{}art", "abandon ".repeat(23));
        for (byte, phrase) in [(0, abandon), (0xff, zoo)] {
            let key = UserKey::from_seed([byte; 32]);
            assert_eq!(key.to_phrase(), phrase);
            assert_eq!(UserKey::from_phrase(&phrase).unwrap().id(), key.id());
        }
    }

    #[test]
    fn phrase_with_wrong_checksum_is_rejected() {
        let mut words: Vec<String> = UserKey::from_seed([7; 32])
            .to_phrase()
            .split(' ')
            .map(String::from)
            .collect();
        words[23] = if words[23] == "abandon" {
            "ability".into()
        } else {
            "abandon".into()
        };
        assert_eq!(
            UserKey::from_phrase(&words.join(" ")).unwrap_err(),
            KeyError::BadPhrase
        );
    }

    #[test]
    fn phrase_of_12_words_is_rejected() {
        // A valid BIP39 phrase, but it encodes 16 bytes, not a 32-byte seed.
        let short = "abandon abandon abandon abandon abandon abandon \
                     abandon abandon abandon abandon abandon about";
        assert_eq!(
            UserKey::from_phrase(short).unwrap_err(),
            KeyError::BadPhrase
        );
    }

    #[test]
    fn device_cert_verifies_and_detects_tampering() {
        let user = UserKey::from_seed([1; 32]);
        let cert = user.certify(GroupId([9; 32]), DeviceKey::from_seed([2; 32]).id());
        assert!(cert.verify());
        let mut forged = cert.clone();
        forged.device = DeviceKey::from_seed([3; 32]).id();
        assert!(!forged.verify());
        let mut other_group = cert.clone();
        other_group.group = GroupId([8; 32]);
        assert!(!other_group.verify());
    }

    #[test]
    fn signature_is_bound_to_its_domain() {
        let dev = DeviceKey::from_seed([2; 32]);
        let sig = dev.sign(DOMAIN_EVENT, b"msg");
        assert!(verify_sig(&dev.id().0, DOMAIN_EVENT, b"msg", &sig));
        assert!(!verify_sig(&dev.id().0, DOMAIN_INVITE, b"msg", &sig));
        assert!(!verify_sig(&dev.id().0, DOMAIN_EVENT, b"other", &sig));
    }

    #[test]
    fn revocation_is_bound_to_everything_it_names() {
        let (user, other) = (UserKey::from_seed([1; 32]), UserKey::from_seed([2; 32]));
        let (g, d) = (GroupId([9; 32]), DeviceId([3; 32]));
        let sig = user.sign_revocation(g, d, 7);
        assert!(verify_revocation(g, user.id(), d, 7, &sig));
        assert!(!verify_revocation(GroupId([0; 32]), user.id(), d, 7, &sig));
        assert!(!verify_revocation(g, other.id(), d, 7, &sig));
        assert!(!verify_revocation(g, user.id(), DeviceId([4; 32]), 7, &sig));
        assert!(!verify_revocation(g, user.id(), d, 8, &sig));
    }

    /// Anyone can make signatures for a key of small order that a lenient
    /// check accepts for some messages.
    #[test]
    fn weak_key_signature_is_refused() {
        let mut sig = [0; 64];
        sig[0] = 1; // R is the neutral point, s is 0
        let sig = Signature::from_bytes(&sig);
        for msg in 0..64u8 {
            assert!(!verify_sig(&[0; 32], DOMAIN_EVENT, &[msg], &sig));
        }
    }

    #[test]
    fn debug_does_not_leak_secret() {
        let k = UserKey::from_seed([0xAB; 32]);
        assert!(!format!("{k:?}").to_lowercase().contains("abababab"));
        let d = DeviceKey::from_seed([0xAB; 32]);
        assert!(!format!("{d:?}").to_lowercase().contains("abababab"));
    }
}
