//! The chosen theme lies in a file of its own next to the history: it is needed
//! before there is a group, and it belongs to this computer only.

use std::io;
use std::path::Path;

use aravan_ui::look::Scheme;

const FILE: &str = "theme";

/// Anything unclear means that nothing has been chosen.
pub fn read(folder: &Path) -> Scheme {
    let name = std::fs::read_to_string(folder.join(FILE)).unwrap_or_default();
    Scheme::named(name.trim()).unwrap_or_default()
}

pub fn write(folder: &Path, scheme: Scheme) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join(FILE), scheme.name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_choice_is_no_choice() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(read(folder.path()), Scheme::default());
        for damaged in [&b"solarized"[..], b"", b"\xff\xfe\0"] {
            std::fs::write(folder.path().join(FILE), damaged).unwrap();
            assert_eq!(read(folder.path()), Scheme::default());
        }
        write(folder.path(), Scheme::Hearth).unwrap();
        assert_eq!(read(folder.path()), Scheme::Hearth);
    }
}
