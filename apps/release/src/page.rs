//! What people read on the page of a release. Most of the files there are for
//! the program itself, so the page begins with which one a person needs.

use std::path::Path;

const GUIDE: &str = "https://github.com/SinJeIwc/ARAvan/blob/main/docs/guides/install.md";

pub fn page(folder: &Path, news: &str) -> Result<String, String> {
    let built = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let built: Vec<String> = built
        .flatten()
        .filter_map(|file| file.file_name().into_string().ok())
        .collect();
    let find = |ending: &str| {
        let file = built.iter().find(|name| name.ends_with(ending));
        // GitHub does not keep this letter in the names of files.
        file.map(|name| name.replace('~', "."))
            .ok_or_else(|| format!("Среди собранного нет файла {ending}"))
    };
    let (windows, macos) = (find("-setup.exe")?, find(".dmg")?);
    let (deb, appimage) = (find(".deb")?, find(".AppImage")?);
    Ok(format!(
        "## Что скачать\n\n\
        - Windows: `{windows}`\n\
        - macOS: `{macos}`\n\
        - Linux: `{deb}` для Ubuntu и Debian, `{appimage}` для остальных\n\n\
        Остальные файлы скачивать не нужно. При первом запуске Windows и macOS \
        насторожатся, [здесь написано, что нажать]({GUIDE}).\n\n\
        ## Что нового\n\n{news}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(files: &[&str]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for file in files {
            std::fs::write(folder.path().join(file), "").unwrap();
        }
        folder
    }

    const BUILT: [&str; 7] = [
        "ARAvan-0.2.0-macos.dmg",
        "ARAvan-0.2.0-windows-x86_64-setup.exe",
        "ARAvan-0.2.0-x86_64.AppImage",
        "aravan-0.2.0-macos.app.tar.gz",
        "aravan-0.2.0-windows-licences.txt",
        "aravan-0.2.0-windows-x86_64.exe.gz",
        "aravan_0.2.0_amd64.deb",
    ];

    #[test]
    fn everybody_finds_their_file_before_the_news() {
        let page = page(built(&BUILT).path(), "- Песни.").unwrap();
        let (files, news) = page.split_once("## Что нового").unwrap();
        let line = |system: &str| files.lines().find(|line| line.contains(system)).unwrap();
        assert!(line("Windows:").contains("`ARAvan-0.2.0-windows-x86_64-setup.exe`"));
        assert!(line("macOS:").contains("`ARAvan-0.2.0-macos.dmg`"));
        assert!(line("Linux:").contains("`aravan_0.2.0_amd64.deb`"));
        assert!(line("Linux:").contains("`ARAvan-0.2.0-x86_64.AppImage`"));
        assert_eq!(news.trim(), "- Песни.");
    }

    #[test]
    fn files_of_the_program_itself_are_not_offered() {
        let page = page(built(&BUILT).path(), "- Песни.").unwrap();
        for file in [".gz", "licences", "aravan.update"] {
            assert!(!page.contains(file), "{file}");
        }
    }

    #[test]
    fn page_tells_what_to_do_when_the_system_objects() {
        let page = page(built(&BUILT).path(), "- Песни.").unwrap();
        let guide = page.split_once("/blob/main/").unwrap().1;
        let guide = guide.split_once(')').unwrap().0;
        assert!(crate::project::root().join(guide).is_file(), "{guide}");
    }

    #[test]
    fn package_is_called_as_github_will_call_it() {
        let mut files = BUILT;
        files[6] = "aravan_0.2.0~rc.1_amd64.deb";
        let page = page(built(&files).path(), "- Песни.").unwrap();
        assert!(page.contains("`aravan_0.2.0.rc.1_amd64.deb`"), "{page}");
    }

    #[test]
    fn nobody_is_forgotten() {
        for missing in [0, 1, 2, 6] {
            let mut files = BUILT.to_vec();
            let file = files.remove(missing);
            assert!(page(built(&files).path(), "- Песни.").is_err(), "{file}");
        }
    }
}
