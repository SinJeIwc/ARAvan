//! GPUI Kit knows two thousand icons and brings only those it needs itself.
//! An icon it has not brought is drawn as nothing, without any error.

use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{AssetSource, Result, SharedString};

icon_assets!(
    Extra,
    [
        AppWindow,
        AtSign,
        AudioLines,
        BadgeCheck,
        Ban,
        Bell,
        BellOff,
        BookOpen,
        Bug,
        Camera,
        Car,
        ChevronDown,
        ChevronLeft,
        ChevronRight,
        CirclePause,
        CirclePlay,
        Code,
        Coffee,
        Crop,
        Crown,
        Download,
        Eye,
        FaceSlightlySmiling,
        FaceSlightlySmilingPlus,
        Film,
        Flame,
        FolderDown,
        FolderOpen,
        Gamepad2,
        HeadphoneOff,
        Headphones,
        Heart,
        Image,
        ImageOff,
        ImagePlus,
        Images,
        KeyRound,
        Laptop,
        Leaf,
        LogOut,
        Maximize,
        MessagesSquare,
        Mic,
        Minus,
        MicOff,
        Minimize,
        Monitor,
        MonitorSmartphone,
        Moon,
        Music,
        Palette,
        Paperclip,
        PawPrint,
        Pencil,
        PhoneOff,
        PictureInPicture2,
        Pin,
        PinOff,
        Play,
        Radar,
        RadioTower,
        RefreshCw,
        Reply,
        RotateCwSquare,
        ScreenShare,
        ScreenShareOff,
        ScrollText,
        Search,
        ShieldAlert,
        ShieldCheck,
        SlidersHorizontal,
        Sparkles,
        Star,
        Sun,
        Tent,
        Trash,
        TriangleAlert,
        Undo2,
        Unplug,
        UserMinus,
        UserPlus,
        UserRound,
        UsersRound,
        Volleyball,
        Volume2,
        VolumeX,
        Wallpaper,
        Waypoints,
        X,
        Zap,
        ZoomIn,
        ZoomOut
    ]
);

/// Everything the window draws icons from.
pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match Extra.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(Extra.list(path)?);
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// The names of icons in all the code of this crate.
    fn used(folder: &Path, names: &mut Vec<String>) {
        for entry in folder.read_dir().unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                used(&path, names);
                continue;
            }
            let code = std::fs::read_to_string(&path).unwrap();
            let mentions = code.split("IconName::").skip(1);
            names.extend(mentions.filter_map(|rest| {
                let end = rest.find(|c: char| !c.is_ascii_alphanumeric())?;
                Some(rest[..end].to_string())
            }));
        }
    }

    fn file(name: &str) -> String {
        let mut file = String::from("icons/");
        for (at, letter) in name.char_indices() {
            if at > 0 && (letter.is_ascii_uppercase() || letter.is_ascii_digit()) {
                file.push('-');
            }
            file.push(letter.to_ascii_lowercase());
        }
        file + ".svg"
    }

    #[test]
    fn every_icon_can_be_drawn() {
        let mut names = vec![];
        used(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut names,
        );
        names.retain(|name| !name.is_empty());
        assert!(names.len() > 10, "{names:?}");
        let missing = names.iter().filter(|name| {
            let icon = Icons.load(&file(name));
            !matches!(icon, Ok(Some(_)))
        });
        let missing: Vec<_> = missing.collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
