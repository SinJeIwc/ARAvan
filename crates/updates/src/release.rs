//! A release describes itself in one small file. First goes a signature, then
//! everything it covers.

use data_encoding::HEXLOWER as HEX;
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// What the file with the description is called.
pub const SEALED: &str = "aravan.update";
/// A description is never longer than this.
pub const MOST_BYTES: usize = 64 * 1024;
/// No program of ours is larger than this.
const LARGEST: u64 = 512 * 1024 * 1024;
/// So that a signature made for something else never fits here.
const SUBJECT: &[u8] = b"aravan update\n";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: Version,
    /// For people, in their language.
    pub news: String,
    pub parts: Vec<Part>,
}

/// The program for one kind of computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// See [`target`].
    pub target: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error("this is not a description of a release")]
    Nonsense,
    #[error("the release is not signed with a key that this program knows")]
    NotOurs,
}

/// The kind of this computer. `None` if we make no program for it.
pub fn target() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("windows-x86_64"),
        // One program for both kinds of processors.
        ("macos", _) => Some("macos"),
        ("linux", "x86_64") => Some("linux-x86_64"),
        _ => None,
    }
}

pub fn seal(release: &Release, key: &SigningKey) -> Vec<u8> {
    let text = serde_json::to_vec_pretty(release).expect("there is nothing here that has no text");
    let signature = key.sign(&covered(&text));
    let mut sealed = HEX.encode(&signature.to_bytes()).into_bytes();
    sealed.push(b'\n');
    sealed.extend(text);
    sealed
}

pub fn unseal(sealed: &[u8], keys: &[VerifyingKey]) -> Result<Release, Refusal> {
    if sealed.len() > MOST_BYTES {
        return Err(Refusal::Nonsense);
    }
    let end = sealed.iter().position(|&byte| byte == b'\n');
    let (signature, text) = sealed.split_at(end.ok_or(Refusal::Nonsense)?);
    let text = &text[1..];
    let signature = HEX.decode(signature).map_err(|_| Refusal::Nonsense)?;
    let signature = Signature::from_slice(&signature).map_err(|_| Refusal::Nonsense)?;
    let covered = covered(text);
    let is_ours = |key: &VerifyingKey| key.verify_strict(&covered, &signature).is_ok();
    if !keys.iter().any(is_ours) {
        return Err(Refusal::NotOurs);
    }
    let release: Release = serde_json::from_slice(text).map_err(|_| Refusal::Nonsense)?;
    match release.parts.iter().all(Part::is_sane) {
        true => Ok(release),
        false => Err(Refusal::Nonsense),
    }
}

fn covered(text: &[u8]) -> Vec<u8> {
    [SUBJECT, text].concat()
}

impl Release {
    pub fn part(&self, target: &str) -> Option<&Part> {
        self.parts.iter().find(|part| part.target == target)
    }
}

impl Part {
    pub fn of(target: &str, file: &str, bytes: &[u8]) -> Part {
        Part {
            target: target.into(),
            file: file.into(),
            size: bytes.len() as u64,
            sha256: HEX.encode(&Sha256::digest(bytes)),
        }
    }

    pub fn fits(&self, bytes: &[u8]) -> bool {
        self.size == bytes.len() as u64 && self.sha256 == HEX.encode(&Sha256::digest(bytes))
    }

    /// The name becomes a part of a path and of an address.
    fn is_sane(&self) -> bool {
        let plain = |c: char| c.is_ascii_alphanumeric() || ['.', '-', '_'].contains(&c);
        let is_a_name = !self.file.starts_with('.') && self.file.chars().all(plain);
        !self.file.is_empty() && self.file.len() < 100 && is_a_name && self.size <= LARGEST
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    fn release() -> Release {
        Release {
            version: Version::new(0, 2, 0),
            news: "Верблюды научились петь".into(),
            parts: vec![Part::of("windows-x86_64", "aravan.exe.gz", b"program")],
        }
    }

    #[test]
    fn only_our_releases_are_opened() {
        let (ours, theirs) = (key(1), key(2));
        let known = [key(3).verifying_key(), ours.verifying_key()];
        let sealed = seal(&release(), &ours);
        assert_eq!(unseal(&sealed, &known), Ok(release()));
        assert_eq!(unseal(&sealed, &[]), Err(Refusal::NotOurs));
        let foreign = seal(&release(), &theirs);
        assert_eq!(unseal(&foreign, &known), Err(Refusal::NotOurs));
        for place in 0..sealed.len() {
            let mut changed = sealed.clone();
            changed[place] ^= 1;
            assert!(unseal(&changed, &known).is_err(), "{place}");
            assert!(unseal(&sealed[..place], &known).is_err(), "{place}");
        }
        let long = Release {
            news: "а".repeat(MOST_BYTES),
            ..release()
        };
        assert_eq!(unseal(&seal(&long, &ours), &known), Err(Refusal::Nonsense));
    }

    #[test]
    fn signature_for_something_else_does_not_fit() {
        let text = serde_json::to_vec(&release()).unwrap();
        let signature = key(1).sign(&text).to_bytes();
        let sealed = [HEX.encode(&signature).as_bytes(), b"\n", &text].concat();
        let known = [key(1).verifying_key()];
        assert_eq!(unseal(&sealed, &known), Err(Refusal::NotOurs));
    }

    #[test]
    fn names_of_files_stay_in_their_folder() {
        for name in [
            "", ".", "..", "../a", "a/b", "a\\b", "C:a", ".hidden", "a b", "а",
        ] {
            let mut bad = release();
            bad.parts[0].file = name.into();
            let sealed = seal(&bad, &key(1));
            let opened = unseal(&sealed, &[key(1).verifying_key()]);
            assert_eq!(opened, Err(Refusal::Nonsense), "{name}");
        }
    }

    #[test]
    fn part_knows_its_bytes() {
        let part = &release().parts[0];
        assert!(part.fits(b"program"));
        assert!(!part.fits(b"progrbm"));
        assert!(!part.fits(b"program "));
    }
}
