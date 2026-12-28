//! The key that releases are signed with. Its open half goes into the program,
//! and the closed one only to GitHub and to a safe place.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use aravan_updates::keys;
use data_encoding::HEXLOWER_PERMISSIVE as HEX;
use ed25519_dalek::SigningKey;

const KEYS: &str = "crates/updates/keys.txt";

pub fn make(file: &Path, root: &Path) -> Result<(), String> {
    let folder = match file.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let real = |path: &Path| {
        let real = path.canonicalize();
        real.map_err(|e| format!("Папки {} нет: {e}", path.display()))
    };
    if real(&folder)?.starts_with(real(root)?) {
        return Err("Закрытый ключ нельзя класть в репозиторий. Выбери другую папку.".into());
    }
    let known = root.join(KEYS);
    let mut list = std::fs::read_to_string(&known).map_err(|e| format!("{KEYS}: {e}"))?;

    let mut seed = [0; 32];
    getrandom::fill(&mut seed).map_err(|e| format!("Нет случайных чисел: {e}"))?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let written = options
        .open(file)
        .and_then(|mut file| writeln!(file, "{}", HEX.encode(&seed)));
    written.map_err(|e| format!("{} не записать: {e}", file.display()))?;

    if !list.is_empty() && !list.ends_with('\n') {
        list.push('\n');
    }
    list += &keys::write(&SigningKey::from_bytes(&seed).verifying_key());
    list.push('\n');
    std::fs::write(&known, list).map_err(|e| format!("{KEYS} не записать: {e}"))
}

pub fn what_next(file: &Path) -> String {
    let file = file.display();
    format!(
        "Закрытая половина ключа лежит в {file}, открытая добавлена в {KEYS}.\n\
         \n\
         1. Отдай закрытую половину GitHub, в окружение release:\n   \
            Get-Content \"{file}\" | gh secret set ARAVAN_RELEASE_KEY --env release\n\
         2. Сохрани её ещё и в менеджере паролей, а файл удали. Второй раз её никто не покажет.\n\
         3. Закоммить {KEYS}.\n\
         \n\
         Подробнее в docs/guides/release.md."
    )
}

pub fn read(text: &str) -> Result<SigningKey, String> {
    let text = text.trim_start_matches('\u{feff}').trim();
    let seed = HEX.decode(text.as_bytes()).ok();
    let seed: Option<[u8; 32]> = seed.and_then(|seed| seed.try_into().ok());
    let seed = seed.ok_or("Это не ключ выпусков: в нём должно быть 64 знака от 0 до f.")?;
    Ok(SigningKey::from_bytes(&seed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project with an empty list of keys, and a place outside of it.
    fn project() -> (tempfile::TempDir, tempfile::TempDir) {
        let (root, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::create_dir_all(root.path().join("crates/updates")).unwrap();
        std::fs::write(root.path().join(KEYS), "# none yet").unwrap();
        (root, home)
    }

    fn known(root: &Path) -> Vec<ed25519_dalek::VerifyingKey> {
        keys::parse(&std::fs::read_to_string(root.join(KEYS)).unwrap()).unwrap()
    }

    #[test]
    fn new_key_is_known_to_the_program() {
        let (root, home) = project();
        for (n, name) in ["one", "two"].into_iter().enumerate() {
            let file = home.path().join(name);
            make(&file, root.path()).unwrap();
            let key = read(&std::fs::read_to_string(&file).unwrap()).unwrap();
            // The keys that were there stay.
            assert_eq!(known(root.path()).len(), n + 1);
            assert_eq!(known(root.path())[n], key.verifying_key());
            assert!(!what_next(&file).contains(&HEX.encode(key.as_bytes())));
        }
    }

    #[test]
    fn key_is_never_overwritten() {
        let (root, home) = project();
        let file = home.path().join("key");
        std::fs::write(&file, "something dear").unwrap();
        assert!(make(&file, root.path()).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "something dear");
        assert!(known(root.path()).is_empty());
    }

    #[test]
    fn key_stays_out_of_the_repository() {
        let (root, _home) = project();
        let file = root.path().join("crates/key");
        assert!(make(&file, root.path()).is_err());
        assert!(!file.exists());
        assert!(known(root.path()).is_empty());
    }

    #[test]
    fn nonsense_is_not_a_key() {
        assert!(read("").is_err());
        assert!(read(&"0".repeat(63)).is_err());
        assert!(read(&format!("{}\r\n", "a1".repeat(32))).is_ok());
    }

    /// PowerShell puts a mark of UTF-8 before whatever it hands on, and GitHub
    /// keeps it.
    #[test]
    fn key_survives_powershell() {
        assert!(read(&format!("\u{feff}{}\r\n", "a1".repeat(32))).is_ok());
    }
}
