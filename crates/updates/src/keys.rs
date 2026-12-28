//! Whose releases the program trusts.

use data_encoding::HEXLOWER_PERMISSIVE as HEX;
use ed25519_dalek::VerifyingKey;

const OURS: &str = include_str!("../keys.txt");

/// Empty until the owner makes a key.
pub fn ours() -> Vec<VerifyingKey> {
    // A test makes sure that the file can be read. If it cannot, nothing is
    // trusted at all.
    parse(OURS).unwrap_or_default()
}

/// `None` if there is anything but keys and remarks.
pub fn parse(text: &str) -> Option<Vec<VerifyingKey>> {
    let lines = text.lines().map(str::trim);
    let keys = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
    keys.map(|key| {
        let bytes: [u8; 32] = HEX.decode(key.as_bytes()).ok()?.try_into().ok()?;
        let key = VerifyingKey::from_bytes(&bytes).ok()?;
        (!key.is_weak()).then_some(key)
    })
    .collect()
}

pub fn write(key: &VerifyingKey) -> String {
    HEX.encode(key.as_bytes())
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;

    #[test]
    fn our_keys_can_be_read() {
        assert!(parse(OURS).is_some());
    }

    #[test]
    fn keys_are_read_line_by_line() {
        let keys = [1, 2].map(|n| SigningKey::from_bytes(&[n; 32]).verifying_key());
        let text = format!(
            "# the first\n{}\n\n  {}\n",
            write(&keys[0]),
            write(&keys[1])
        );
        assert_eq!(parse(&text), Some(keys.to_vec()));
        assert_eq!(parse("# none yet\n"), Some(vec![]));
        assert_eq!(parse("not a key"), None);
        assert_eq!(parse(&write(&keys[0])[2..]), None);
        // Anybody could sign for this one.
        assert_eq!(parse(&"0".repeat(64)), None);
    }
}
