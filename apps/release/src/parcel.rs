//! Signs what GitHub has built.

use std::path::Path;

use aravan_updates::{Part, Release, SEALED, seal as sign, unseal};
use ed25519_dalek::{SigningKey, VerifyingKey};
use semver::Version;

/// For which computers, and what the program for them is called.
fn parts(version: &Version) -> [(&'static str, String); 3] {
    [
        (
            "windows-x86_64",
            format!("aravan-{version}-windows-x86_64.exe.gz"),
        ),
        ("macos", format!("aravan-{version}-macos.app.tar.gz")),
        ("linux-x86_64", format!("ARAvan-{version}-x86_64.AppImage")),
    ]
}

pub fn seal(
    folder: &Path,
    version: Version,
    news: String,
    key: &SigningKey,
    known: &[VerifyingKey],
) -> Result<(), String> {
    if !known.contains(&key.verifying_key()) {
        return Err(
            "Программа не знает этого ключа, его нет в crates/updates/keys.txt. \
                    Такое обновление никто бы не поставил."
                .into(),
        );
    }
    let mut built = vec![];
    for (target, file) in parts(&version) {
        let bytes = std::fs::read(folder.join(&file)).map_err(|e| format!("{file}: {e}"))?;
        built.push(Part::of(target, &file, &bytes));
    }
    let release = Release {
        version,
        news,
        parts: built,
    };
    let sealed = sign(&release, key);
    // Better to learn it here than from the friends.
    if unseal(&sealed, known).as_ref() != Ok(&release) {
        return Err("Программа не смогла бы прочитать это описание.".into());
    }
    std::fs::write(folder.join(SEALED), sealed).map_err(|e| format!("{SEALED}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(version: &Version) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for (target, file) in parts(version) {
            std::fs::write(folder.path().join(file), target).unwrap();
        }
        folder
    }

    #[test]
    fn new_key_signs_what_the_program_opens() {
        let version = Version::new(0, 2, 0);
        let folder = built(&version);
        let key = SigningKey::from_bytes(&[1; 32]);
        let known = [key.verifying_key()];
        seal(folder.path(), version.clone(), "Песни".into(), &key, &known).unwrap();
        let sealed = std::fs::read(folder.path().join(SEALED)).unwrap();
        let release = unseal(&sealed, &known).unwrap();
        assert_eq!(
            (release.version.clone(), &release.news[..]),
            (version, "Песни")
        );
        for target in ["windows-x86_64", "macos", "linux-x86_64"] {
            let part = release.part(target).unwrap();
            assert!(part.fits(target.as_bytes()));
        }
        // The kind of the computer where this test runs is among them.
        assert!(release.part(aravan_updates::target().unwrap()).is_some());
    }

    #[test]
    fn key_that_the_program_does_not_know_is_refused() {
        let version = Version::new(0, 2, 0);
        let folder = built(&version);
        let key = |n| SigningKey::from_bytes(&[n; 32]);
        let known = [key(1).verifying_key()];
        assert!(seal(folder.path(), version, "Песни".into(), &key(2), &known).is_err());
        assert!(!folder.path().join(SEALED).exists());
    }

    #[test]
    fn nothing_is_forgotten() {
        let version = Version::new(0, 2, 0);
        let folder = built(&version);
        std::fs::remove_file(folder.path().join(&parts(&version)[1].1)).unwrap();
        let key = SigningKey::from_bytes(&[1; 32]);
        let known = [key.verifying_key()];
        assert!(seal(folder.path(), version, "Песни".into(), &key, &known).is_err());
    }
}
