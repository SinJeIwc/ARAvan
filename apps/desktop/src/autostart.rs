//! Starting together with the computer.

use aravan_updates::Home;
use auto_launch::{AutoLaunch, AutoLaunchBuilder, WindowsEnableMode};

/// Empty when the program has no place of its own to start from, as in tests.
pub struct Autostart(Option<AutoLaunch>);

impl Autostart {
    pub fn none() -> Autostart {
        Autostart(None)
    }

    pub fn of(profile: &str) -> Autostart {
        let program = Home::find().program();
        let path = program.as_deref().and_then(|path| path.to_str());
        // Every profile is a person of its own and starts on its own.
        let name = match profile {
            "main" => "ARAvan".to_string(),
            profile => format!("ARAvan {profile}"),
        };
        let launch = path.and_then(|path| {
            AutoLaunchBuilder::new()
                .set_app_name(&name)
                .set_app_path(path)
                .set_args(&["--background", "--profile", profile])
                .set_windows_enable_mode(WindowsEnableMode::CurrentUser)
                .build()
                .ok()
        });
        let autostart = Autostart(launch);
        // The program may have moved since it was turned on.
        if autostart.is_on() == Some(true) {
            let _ = autostart.set(true);
        }
        autostart
    }

    pub fn is_on(&self) -> Option<bool> {
        self.0.as_ref()?.is_enabled().ok()
    }

    pub fn set(&self, on: bool) -> Result<(), auto_launch::Error> {
        match &self.0 {
            Some(launch) if on => launch.enable(),
            // Turning off what has never been on is not always allowed.
            Some(launch) if launch.is_enabled()? => launch.disable(),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "changes what starts with this computer, if only for a moment"]
    fn can_be_turned_on_and_off() {
        let autostart = Autostart::of("test");
        assert_eq!(autostart.is_on(), Some(false));
        autostart.set(false).unwrap();
        autostart.set(true).unwrap();
        assert_eq!(autostart.is_on(), Some(true));
        assert_eq!(Autostart::of("other test").is_on(), Some(false));
        autostart.set(false).unwrap();
        assert_eq!(autostart.is_on(), Some(false));
    }
}
