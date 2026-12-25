//! User and device keys, the recovery phrase and device certificates.

use std::fmt;

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::ids::{DeviceId, GroupId, UserId};

pub use ed25519_dalek::Signature;

/// Every signature covers `domain ‖ 0x00 ‖ msg`, so a signature made for one
/// purpose cannot be replayed for another.
pub const DOMAIN_DEVICE_CERT: &[u8] = b"aravan/device-cert/v1";
pub const DOMAIN_EVENT: &[u8] = b"aravan/event/v1";
pub const DOMAIN_OWNER: &[u8] = b"aravan/owner/v1";
pub const DOMAIN_PASS: &[u8] = b"aravan/pass/v2";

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

/// The key of one device. Signs events.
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

/// Whether the text has a recovery phrase in it, or half of one, or one with a
/// typo. Whoever writes that into a chat did not mean to. In a sentence so many
/// words of the list do not come in a row: it has no "the", "to" or "and".
pub fn has_phrase(text: &str) -> bool {
    const IN_A_ROW: usize = 12;
    let mut row = 0;
    let words = text.split(|c: char| !c.is_alphabetic());
    words.filter(|word| !word.is_empty()).any(|word| {
        let is_listed = bip39::Language::English.find_word(&word.to_lowercase());
        row = is_listed.map_or(0, |_| row + 1);
        row == IN_A_ROW
    })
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
    fn words_are_noticed_in_a_text() {
        let phrase = UserKey::from_seed([7; 32]).to_phrase();
        let words: Vec<&str> = phrase.split(' ').collect();
        let numbered: Vec<_> = (1..)
            .zip(&words)
            .map(|(n, w)| format!("{n}. {w}"))
            .collect();
        let mut typo = words.clone();
        typo[11] = "abuot";
        for text in [
            phrase.clone(),
            phrase.to_uppercase(),
            format!("мои слова:\n{phrase}"),
            numbered.join("\n"),
            words.join(", "),
            typo.join(" "),
            words[..12].join(" "),
            words[12..].join(" "),
        ] {
            assert!(has_phrase(&text), "{text}");
        }
        let story = "I will be there in about an hour, wait for me near the old station \
                     and bring the red umbrella, it is going to rain all day long";
        for text in ["", "привет", story, &words[..11].join(" ")] {
            assert!(!has_phrase(text), "{text}");
        }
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
        assert!(!verify_sig(&dev.id().0, DOMAIN_PASS, b"msg", &sig));
        assert!(!verify_sig(&dev.id().0, DOMAIN_EVENT, b"other", &sig));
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
