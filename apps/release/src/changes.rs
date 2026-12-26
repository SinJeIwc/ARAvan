//! What is new, in the words of `CHANGELOG.md`.

use ed25519_dalek::VerifyingKey;
use semver::Version;

/// Longer than this nobody reads, and there is no room for it in the window.
const MOST_LETTERS: usize = 4000;

pub fn news(changes: &str, version: &Version) -> Result<String, String> {
    let title = format!("## {version}");
    // A date may follow the version.
    let is_title = |line: &str| {
        let rest = line.strip_prefix(&title);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    let mut lines = changes.lines().skip_while(|line| !is_title(line)).skip(1);
    let news: Vec<&str> = lines
        .by_ref()
        .take_while(|line| !line.starts_with("## "))
        .collect();
    let news = news.join("\n").trim().to_string();
    if news.is_empty() {
        return Err(format!(
            "В CHANGELOG.md нет раздела «## {version}» или он пуст. Напиши, что нового."
        ));
    }
    match news.chars().count() {
        0..=MOST_LETTERS => Ok(news),
        long => Err(format!(
            "О версии {version} написано {long} знаков, а поместится {MOST_LETTERS}."
        )),
    }
}

pub fn check(
    tag: &str,
    version: &Version,
    changes: &str,
    keys: &[VerifyingKey],
) -> Result<(), String> {
    if tag != format!("v{version}") {
        return Err(format!(
            "Тег называется {tag}, а версия в apps/desktop/Cargo.toml — {version}."
        ));
    }
    if keys.is_empty() {
        return Err(
            "В crates/updates/keys.txt нет ни одного ключа. Сделай его: just release-key ФАЙЛ"
                .into(),
        );
    }
    news(changes, version).map(drop)
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;

    const CHANGES: &str = "# Что нового\n\nВступление.\n\n\
        ## 0.10.0\n\nДесятая.\n\n\
        ## 0.2.0 — 3 января\n\n- Песни.\n- Танцы.\n\n### Мелочи\n\nПочинили.\n\n\
        ## 0.1.0\n\n";

    #[test]
    fn news_of_a_version_are_found() {
        let news = news(CHANGES, &Version::new(0, 2, 0)).unwrap();
        assert_eq!(news, "- Песни.\n- Танцы.\n\n### Мелочи\n\nПочинили.");
    }

    #[test]
    fn version_without_news_is_not_released() {
        for version in [
            Version::new(0, 1, 0),
            Version::new(0, 3, 0),
            Version::new(0, 10, 1),
        ] {
            assert!(news(CHANGES, &version).is_err(), "{version}");
        }
        let long = format!("## 1.0.0\n{}", "а".repeat(MOST_LETTERS + 1));
        assert!(news(&long, &Version::new(1, 0, 0)).is_err());
    }

    #[test]
    fn tag_and_program_have_one_version() {
        let version = Version::new(0, 2, 0);
        let key = [SigningKey::from_bytes(&[1; 32]).verifying_key()];
        assert_eq!(check("v0.2.0", &version, CHANGES, &key), Ok(()));
        for tag in ["v0.2.1", "0.2.0", "v0.2.0-beta", ""] {
            assert!(check(tag, &version, CHANGES, &key).is_err(), "{tag}");
        }
        assert!(check("v0.2.0", &version, CHANGES, &[]).is_err());
    }

    /// The version that is written now can be released.
    #[test]
    fn program_has_news() {
        let changes = std::fs::read_to_string(crate::project::root().join("CHANGELOG.md")).unwrap();
        let version = crate::project::version().unwrap();
        news(&changes, &version).unwrap();
    }
}
