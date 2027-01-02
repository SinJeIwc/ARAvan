//! Voice rooms as the person sees them, and how they like them.

use std::collections::{HashMap, HashSet};

use aravan_media::sound::Choice;
use aravan_media::voice::{Quality, Settings};
use aravan_protocol::{ChannelId, ChannelKind, DeviceId, Screen, UserId};
use rusqlite::OptionalExtension;

use crate::journal::{Journal, JournalError};
use crate::store::StoreError;

/// Someone in a voice room.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Seated {
    pub channel: ChannelId,
    pub user: UserId,
    pub device: DeviceId,
    /// Cannot be heard.
    pub muted: bool,
    /// Does not hear the others.
    pub deaf: bool,
    /// The screen that this one shows: see [`crate::Core::watch`].
    pub screen: Option<Screen>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct VoiceSettings {
    /// Remove what the speakers play from the microphone.
    pub echo: bool,
    /// Remove the hum of the computer and the like.
    pub noise: bool,
    /// Press the noise down about twice as far. Quiet speech suffers for it.
    /// Does nothing without [`VoiceSettings::noise`].
    pub strong: bool,
    /// Make a quiet voice louder.
    pub gain: bool,
    /// Better sound, on two sides and without any of the above.
    pub music: bool,
    /// The microphone works only while a key is held.
    pub hold_to_talk: bool,
    /// How loud to send our voice, in percent.
    pub volume: u32,
    /// What is quieter than this nobody hears, in percent of
    /// [`crate::sound::strength`]. Music goes on as it is.
    pub threshold: u32,
    /// `None` is the device that the system uses.
    pub microphone: Option<String>,
    pub speakers: Option<String>,
    /// So many pictures of our screen in a second we want to show.
    pub fps: u32,
}

impl Default for VoiceSettings {
    fn default() -> VoiceSettings {
        VoiceSettings {
            echo: true,
            noise: true,
            strong: false,
            gain: true,
            music: false,
            hold_to_talk: false,
            volume: 100,
            threshold: 0,
            microphone: None,
            speakers: None,
            fps: 60,
        }
    }
}

impl VoiceSettings {
    pub(crate) fn sound(&self) -> Settings {
        Settings {
            echo: self.echo,
            noise: self.noise,
            strong: self.strong,
            gain: self.gain,
            quality: match self.music {
                true => Quality::Music,
                false => Quality::Speech,
            },
            volume: self.volume,
            threshold: self.threshold,
        }
    }

    /// The nearest ones that are allowed. Whoever is louder than 200 only
    /// makes the noise louder, and at 0 nobody would hear them.
    pub(crate) fn allowed(self) -> VoiceSettings {
        VoiceSettings {
            volume: self.volume.clamp(10, 200),
            threshold: self.threshold.min(100),
            ..self
        }
    }

    pub(crate) fn choice(&self) -> Choice {
        Choice {
            microphone: self.microphone.clone(),
            speakers: self.speakers.clone(),
        }
    }
}

/// Louder than this is more a joke than a setting.
const MAX_VOLUME: f32 = 4.0;

/// The nearest one that is allowed.
pub(crate) fn allowed_volume(volume: f32) -> f32 {
    match volume.is_nan() {
        true => 1.0,
        false => volume.clamp(0.0, MAX_VOLUME),
    }
}

impl Journal {
    pub fn voice_settings(&self) -> Result<VoiceSettings, JournalError> {
        let usual = VoiceSettings::default();
        let is_on = |key: &str, usual: bool| -> Result<bool, JournalError> {
            Ok(self.voice_setting(key)?.map_or(usual, |value| value == "1"))
        };
        let number = |key: &str, usual: u32| -> Result<u32, JournalError> {
            let value = self.voice_setting(key)?;
            Ok(value.and_then(|it| it.parse().ok()).unwrap_or(usual))
        };
        Ok(VoiceSettings {
            echo: is_on("echo", usual.echo)?,
            noise: is_on("noise", usual.noise)?,
            strong: is_on("strong", usual.strong)?,
            gain: is_on("gain", usual.gain)?,
            music: is_on("music", usual.music)?,
            hold_to_talk: is_on("hold_to_talk", usual.hold_to_talk)?,
            volume: number("volume", usual.volume)?,
            threshold: number("threshold", usual.threshold)?,
            microphone: self.voice_setting("microphone")?,
            speakers: self.voice_setting("speakers")?,
            fps: number("fps", usual.fps)?,
        }
        .allowed())
    }

    pub fn set_voice_settings(&self, settings: &VoiceSettings) -> Result<(), JournalError> {
        let on = |is_on: bool| Some(if is_on { "1" } else { "0" });
        let numbers = [settings.volume, settings.threshold, settings.fps];
        let [volume, threshold, fps] = numbers.map(|number| number.to_string());
        for (key, value) in [
            ("echo", on(settings.echo)),
            ("noise", on(settings.noise)),
            ("strong", on(settings.strong)),
            ("gain", on(settings.gain)),
            ("music", on(settings.music)),
            ("hold_to_talk", on(settings.hold_to_talk)),
            ("volume", Some(&volume)),
            ("threshold", Some(&threshold)),
            ("microphone", settings.microphone.as_deref()),
            ("speakers", settings.speakers.as_deref()),
            ("fps", Some(&fps)),
        ] {
            let db = &self.store().db;
            let written = match value {
                Some(value) => {
                    let sql = "INSERT OR REPLACE INTO voice (key, value) VALUES (?1, ?2)";
                    db.execute(sql, [key, value])
                }
                None => db.execute("DELETE FROM voice WHERE key = ?1", [key]),
            };
            written.map_err(StoreError::from)?;
        }
        Ok(())
    }

    fn voice_setting(&self, key: &str) -> Result<Option<String>, JournalError> {
        let sql = "SELECT value FROM voice WHERE key = ?1";
        let found = self.store().db.query_row(sql, [key], |row| row.get(0));
        Ok(found.optional().map_err(StoreError::from)?)
    }

    /// Friends who are played louder or quieter than they speak.
    pub fn volumes(&self) -> Result<HashMap<UserId, f32>, JournalError> {
        let read = || {
            let db = &self.store().db;
            let mut select = db.prepare("SELECT user, volume FROM volumes")?;
            let rows = select.query_map([], |row| Ok((UserId(row.get(0)?), row.get(1)?)))?;
            rows.collect::<Result<_, rusqlite::Error>>()
        };
        Ok(read().map_err(StoreError::from)?)
    }

    /// Returns the nearest volume that is allowed.
    pub fn set_volume(&self, user: &UserId, volume: f32) -> Result<f32, JournalError> {
        let volume = allowed_volume(volume);
        let sql = "INSERT OR REPLACE INTO volumes (user, volume) VALUES (?1, ?2)";
        let written = self.store().db.execute(sql, (user.0, f64::from(volume)));
        written.map_err(StoreError::from)?;
        Ok(volume)
    }

    /// Whether there is such a voice room.
    pub fn has_room(&self, id: &ChannelId) -> Result<bool, JournalError> {
        let mut channels = self.channels()?.into_iter();
        Ok(channels.any(|channel| channel.id == *id && channel.kind == ChannelKind::Voice))
    }

    /// Devices of those from whom nobody accepts anything for now.
    pub fn suspended_devices(&self) -> HashSet<DeviceId> {
        let members = self.timeline().members().values();
        let suspended = members.filter(|member| member.suspended);
        let devices = suspended.flat_map(|member| member.devices.keys());
        devices.copied().collect()
    }

    /// Whose device this is, also if it is revoked.
    pub fn owner(&self, device: &DeviceId) -> Option<UserId> {
        let mut members = self.timeline().members().iter();
        let owner = members.find(|(_, member)| member.devices.contains_key(device));
        owner.map(|(user, _)| *user)
    }
}
