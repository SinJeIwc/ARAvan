//! Names of files. They come from other people and go to our disk.

use super::Danger;
use crate::view::clean_line;

/// Room for " (2)" within what file systems allow.
const MAX_BYTES: usize = 200;

/// Windows opens a device under these names, with any ending.
const DEVICES: [&str; 8] = [
    "con", "prn", "aux", "nul", "conin$", "conout$", "com", "lpt",
];

/// A name that is safe to save a file with, whatever the sender has written.
pub fn clean_name(name: &str) -> String {
    let name = clean_line(name);
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = name.replace(['<', '>', ':', '"', '|', '?', '*'], "_");
    let mut name = trim(&name).to_string();
    if name.is_empty() {
        return "файл".into();
    }
    if is_device(&name) {
        name.insert(0, '_');
    }
    shorten(&name)
}

fn trim(name: &str) -> &str {
    name.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

fn is_device(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    DEVICES
        .iter()
        .any(|device| match stem.strip_prefix(device) {
            Some("") => !matches!(*device, "com" | "lpt"),
            Some(number) if matches!(*device, "com" | "lpt") => {
                number.chars().count() == 1 && number.contains(|c: char| c.is_numeric())
            }
            _ => false,
        })
}

/// Cuts the middle out: the ending says what the file is.
fn shorten(name: &str) -> String {
    if name.len() <= MAX_BYTES {
        return name.into();
    }
    let ending = match name.rfind('.') {
        Some(dot) if name.len() - dot <= 20 => &name[dot..],
        _ => "",
    };
    let stem = name.floor_char_boundary(MAX_BYTES - ending.len());
    format!("{}{ending}", trim(&name[..stem]))
}

const PROGRAMS: &[&str] = &[
    // Windows
    "exe",
    "com",
    "pif",
    "scr",
    "cpl",
    "msi",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "dll",
    "sys",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "lnk",
    "url",
    "reg",
    "inf",
    "chm",
    "msc",
    "gadget",
    "application",
    "appref-ms",
    "settingcontent-ms",
    "appinstaller",
    "msp",
    "mst",
    "msu",
    "ocx",
    "scf",
    "sct",
    "shb",
    "shs",
    "wsc",
    "ws",
    "vb",
    "vsto",
    "xbap",
    "hlp",
    "job",
    "diagcab",
    "diagcfg",
    "diagpkg",
    "psc1",
    "psd1",
    "ps1xml",
    "pssc",
    "theme",
    "themepack",
    "deskthemepack",
    "library-ms",
    "search-ms",
    "searchconnector-ms",
    "website",
    // It lets another computer in, together with the disks.
    "rdp",
    "ahk",
    "au3",
    // Everywhere
    "jar",
    "jnlp",
    "py",
    "pyc",
    "pyw",
    "pyz",
    "pyzw",
    "pl",
    "rb",
    "php",
    "apk",
    "ipa",
    // macOS and Linux
    "app",
    "pkg",
    "command",
    "tool",
    "scpt",
    "workflow",
    "terminal",
    "sh",
    "bash",
    "zsh",
    "fish",
    "run",
    "appimage",
    "deb",
    "rpm",
    "flatpak",
    "snap",
    "desktop",
    // A page opened from the disk runs its scripts.
    "html",
    "htm",
    "xhtml",
    "shtml",
    "mht",
    "mhtml",
    "svg",
];

const MACROS: &[&str] = &[
    "docm", "dotm", "xlsm", "xltm", "xlsb", "xlam", "xll", "pptm", "potm", "ppsm", "ppam", "sldm",
    // The old formats can have macros under the usual name.
    "doc", "dot", "xls", "xlt", "ppt", "pps", "pot", "rtf",
    // Queries and databases do what is written in them.
    "iqy", "oqy", "dqy", "rqy", "slk", "mdb", "mde", "mda", "accdb", "accde", "accda", "accdr",
    "ade", "adp",
];

const DISKS: &[&str] = &["iso", "img", "vhd", "vhdx", "udf", "dmg", "vmdk", "wim"];

const ARCHIVES: &[&str] = &[
    "zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "tbz", "xz", "txz", "zst", "lz", "lzma", "lzh",
    "cab", "arj", "ace", "z",
];

/// Whoever sees such a name does not expect anything bad.
const MEDIA: &[&str] = &[
    "png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "heic", "avif", "tif", "tiff", "mp4",
    "m4v", "mov", "mkv", "webm", "avi", "mp3", "m4a", "aac", "ogg", "opus", "wav", "flac", "pdf",
];
/// Without plain texts: an editor only shows them, and a text that begins like
/// a script hides nothing.
const PAPERS: &[&str] = &[
    "rtf", "docx", "xlsx", "pptx", "odt", "ods", "odp", "epub", "fb2",
];

fn ending(name: &str) -> Option<String> {
    let (_, ending) = trim(name).rsplit_once('.')?;
    Some(ending.to_lowercase())
}

/// Whether the name hides what was found inside.
pub fn pretends(name: &str, inside: Option<Danger>) -> bool {
    let (Some(ending), Some(inside)) = (ending(name), inside) else {
        return false;
    };
    let is_one_of = |endings: &[&str]| endings.contains(&&*ending);
    // Papers with a password look like the old ones that can have macros.
    is_one_of(MEDIA) || is_one_of(PAPERS) && inside == Danger::Program
}

/// What the ending of the name promises.
pub fn danger_of_name(name: &str) -> Option<Danger> {
    let ending = ending(name)?;
    let kinds = [
        (PROGRAMS, Danger::Program),
        (MACROS, Danger::Macros),
        (DISKS, Danger::Disk),
        (ARCHIVES, Danger::Archive),
    ];
    let found = kinds
        .iter()
        .find(|(endings, _)| endings.contains(&ending.as_str()));
    found.map(|(_, danger)| *danger)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_cannot_leave_the_folder_or_deceive() {
        for (name, expected) in [
            ("фото с дачи.jpg", "фото с дачи.jpg"),
            ("../../.ssh/authorized_keys", "authorized_keys"),
            ("C:\\Windows\\win.ini", "win.ini"),
            ("..", "файл"),
            ("", "файл"),
            (" . ", "файл"),
            ("a\u{202E}gpj.exe", "agpj.exe"),
            ("две\nстроки\t.txt", "две строки .txt"),
            ("отчёт.pdf. . ", "отчёт.pdf"),
            (".bashrc", "bashrc"),
            ("a.txt:Zone.Identifier", "a.txt_Zone.Identifier"),
            ("что?<b>|\"*.txt", "что__b____.txt"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("com1.tar.gz", "_com1.tar.gz"),
            ("console.log", "console.log"),
        ] {
            assert_eq!(clean_name(name), expected, "{name:?}");
            assert_eq!(clean_name(expected), expected, "cleaning twice");
        }
    }

    #[test]
    fn long_name_keeps_its_ending() {
        let name = format!("{}.tar.gz", "ю".repeat(120));
        let clean = clean_name(&name);
        assert!(clean.len() <= MAX_BYTES && clean.len() > MAX_BYTES - 4);
        assert!(clean.ends_with("ю.gz"), "{clean}");
        let endless = format!("a.{}", "я".repeat(120));
        assert!(clean_name(&endless).len() <= MAX_BYTES);
    }

    #[test]
    fn ordinary_name_can_hide_something() {
        use Danger::*;
        for (name, inside, expected) in [
            ("котик.jpg", Some(Program), true),
            ("котик.JPG", Some(Archive), true),
            ("игра.mp4", Some(Disk), true),
            ("отчёт.pdf", Some(Macros), true),
            ("отчёт.docx", Some(Program), true),
            // With a password it looks like an old one, and those can have
            // macros.
            ("отчёт.docx", Some(Macros), false),
            ("котик.jpg", None, false),
            // A program with this name is only a text, and a text may begin
            // like a script.
            ("заметки.txt", Some(Program), false),
            // These promise nothing good themselves.
            ("котик.jpg.exe", Some(Program), false),
            ("моды.zip", Some(Archive), false),
            // Nobody has said that it is ordinary.
            ("aravan", Some(Program), false),
            ("сохранение.dat", Some(Archive), false),
        ] {
            assert_eq!(pretends(name, inside), expected, "{name} {inside:?}");
        }
    }

    #[test]
    fn dangerous_endings_are_known() {
        for (name, expected) in [
            ("setup.exe", Some(Danger::Program)),
            ("фото.jpg.EXE", Some(Danger::Program)),
            ("run.ps1", Some(Danger::Program)),
            ("page.html", Some(Danger::Program)),
            ("ярлык.lnk", Some(Danger::Program)),
            ("game.AppImage", Some(Danger::Program)),
            // One click on any of these starts something.
            ("макрос.ahk", Some(Danger::Program)),
            ("игра.jnlp", Some(Danger::Program)),
            ("игра.appinstaller", Some(Danger::Program)),
            ("надстройка.vsto", Some(Danger::Program)),
            ("чужой компьютер.rdp", Some(Danger::Program)),
            ("починка.diagcab", Some(Danger::Program)),
            ("тема.theme", Some(Danger::Program)),
            ("обновление.msp", Some(Danger::Program)),
            ("скрипт.wsc", Some(Danger::Program)),
            ("программа.pyz", Some(Danger::Program)),
            ("папка.library-ms", Some(Danger::Program)),
            ("запрос.iqy", Some(Danger::Macros)),
            ("таблица.slk", Some(Danger::Macros)),
            ("база.accdb", Some(Danger::Macros)),
            ("база.mdb", Some(Danger::Macros)),
            ("смета.xlsm", Some(Danger::Macros)),
            ("старое.doc", Some(Danger::Macros)),
            ("диск.iso", Some(Danger::Disk)),
            ("App.dmg", Some(Danger::Disk)),
            ("моды.zip", Some(Danger::Archive)),
            ("a.tar.gz", Some(Danger::Archive)),
            ("exe", None),
            ("фото.jpg", None),
            ("текст.docx", None),
            ("видео.mp4", None),
            ("без окончания", None),
        ] {
            assert_eq!(danger_of_name(name), expected, "{name}");
        }
    }
}
