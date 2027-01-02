//! Voice rooms: who is in which one, and how it sounds.

use std::collections::BTreeMap;

use aravan_core::CoreError;
use aravan_core::room::{Seated, VoiceSettings};
use aravan_core::view::Channel;
use aravan_protocol::{ChannelKind, ChannelLook, UserId};

use crate::chat::Chat;

impl Chat<'_> {
    /// Whether this was a command about voice.
    pub async fn enter_voice(&mut self, line: &str) -> Result<bool, CoreError> {
        let (command, what) = line.split_once(' ').unwrap_or((line, ""));
        let what = what.trim();
        match command {
            "/room" if !what.is_empty() => {
                let usual = ChannelLook::default();
                self.core
                    .add_channel(what, ChannelKind::Voice, usual)
                    .await?;
                println!("Комната «{what}» создана.");
            }
            "/rooms" => self.show_rooms().await?,
            "/join" => self.join(what).await?,
            "/leave" => {
                self.core.leave_room().await;
                println!("Ты больше не в комнате.");
            }
            "/mute" => {
                self.muted = !self.muted;
                self.core.set_muted(self.muted);
                println!(
                    "{}",
                    match self.muted {
                        true => "Тебя не слышно. Включить микрофон обратно: ещё раз /mute",
                        false => "Тебя снова слышно.",
                    }
                );
            }
            "/deaf" => {
                self.deaf = !self.deaf;
                self.core.set_deaf(self.deaf);
                println!(
                    "{}",
                    match self.deaf {
                        true => "Ты никого не слышишь, и тебя тоже. Вернуть: ещё раз /deaf",
                        false => "Ты снова слышишь остальных.",
                    }
                );
            }
            "/volume" => self.set_volume(what).await?,
            "/sound" => self.set_sound(what).await?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    async fn voice_rooms(&self) -> Result<Vec<Channel>, CoreError> {
        let mut channels = self.core.channels().await?;
        channels.retain(|channel| channel.kind == ChannelKind::Voice);
        Ok(channels)
    }

    async fn show_rooms(&self) -> Result<(), CoreError> {
        let rooms = self.voice_rooms().await?;
        if rooms.is_empty() {
            println!("{NO_ROOMS}");
        }
        let seated = self.core.rooms().await?;
        for room in rooms {
            let mut people = vec![];
            for seated in seated.iter().filter(|seated| seated.channel == room.id) {
                let name = self.name(seated.user).await?;
                let mut notes = vec![];
                match (seated.muted, seated.deaf) {
                    (_, true) => notes.push("не слушает"),
                    (true, false) => notes.push("без микрофона"),
                    (false, false) => {}
                }
                if seated.screen.is_some() {
                    notes.push("показывает экран");
                }
                people.push(match notes.is_empty() {
                    true => name,
                    false => format!("{name} ({})", notes.join(", ")),
                });
            }
            people.sort();
            let people = match people.is_empty() {
                true => "никого".to_string(),
                false => people.join(", "),
            };
            println!("  {}: {people}", room.name);
        }
        Ok(())
    }

    /// By the beginning of its name. If there is only one room, it may be left
    /// out.
    async fn join(&self, name: &str) -> Result<(), CoreError> {
        let rooms = self.voice_rooms().await?;
        if rooms.is_empty() {
            println!("{NO_ROOMS}");
            return Ok(());
        }
        let start = name.to_lowercase();
        let mut fit = rooms.iter();
        let mut fit = fit
            .by_ref()
            .filter(|r| r.name.to_lowercase().starts_with(&start));
        match (fit.next(), fit.next()) {
            (Some(room), None) => {
                self.core.join_room(room.id).await?;
                println!("Ты в «{}». Выйти: /leave", room.name);
            }
            (Some(_), Some(_)) => println!("Напиши, в какую: /join и начало её названия."),
            (None, _) => println!("Такой комнаты нет. Список покажет /rooms."),
        }
        Ok(())
    }

    async fn set_volume(&self, what: &str) -> Result<(), CoreError> {
        let parsed = what.rsplit_once(' ');
        let parsed = parsed.and_then(|(name, percent)| Some((name.trim(), percent.parse().ok()?)));
        let Some((name, percent)) = parsed else {
            println!("Напиши имя и число: /volume Боря 50. Обычная громкость — 100.");
            return Ok(());
        };
        let Some(user) = self.find_person(name).await? else {
            return Ok(());
        };
        let percent: u16 = percent;
        let volume = f32::from(percent) / 100.0;
        self.core.set_volume(user, volume).await?;
        let volumes = self.core.volumes().await?;
        let volume = volumes.get(&user).copied().unwrap_or(1.0);
        println!("Громкость {name}: {:.0}%", volume * 100.0);
        Ok(())
    }

    pub async fn find_person(&self, name: &str) -> Result<Option<UserId>, CoreError> {
        let people = self.core.people().await?;
        let person = people.iter().find(|person| person.name == name);
        if person.is_none() {
            println!("Такого человека нет. Все имена покажет /people.");
        }
        Ok(person.map(|person| person.user))
    }

    async fn set_sound(&self, what: &str) -> Result<(), CoreError> {
        let mut settings = self.core.voice_settings().await?;
        let devices = self.core.sound_devices().await;
        let (which, number) = what.split_once(' ').unwrap_or((what, ""));
        // Zero is what the system uses.
        let choose = |devices: &[String]| match number.trim().parse::<usize>() {
            Ok(0) => Some(None),
            Ok(number) => devices.get(number - 1).cloned().map(Some),
            Err(_) => None,
        };
        let on = |is_on| {
            if is_on {
                "включён"
            } else {
                "выключен"
            }
        };
        match which {
            "mic" => match choose(&devices.microphones) {
                Some(chosen) => settings.microphone = chosen,
                None => {
                    println!("Такого микрофона нет. Номера покажет /sound.");
                    return Ok(());
                }
            },
            "speakers" => match choose(&devices.speakers) {
                Some(chosen) => settings.speakers = chosen,
                None => {
                    println!("Таких колонок нет. Номера покажет /sound.");
                    return Ok(());
                }
            },
            "music" => {
                settings.music = !settings.music;
                println!("Чистый звук {}.", on(settings.music));
            }
            "noise" => {
                settings.noise = !settings.noise;
                println!("Шумодав {}.", on(settings.noise));
            }
            "strong" => {
                settings.strong = !settings.strong;
                println!("Сильный шумодав {}.", on(settings.strong));
                if settings.strong && !settings.noise {
                    println!("Сам шумодав при этом выключен: включи его /sound noise.");
                }
            }
            "volume" | "threshold" => {
                let Ok(percent) = number.trim().parse() else {
                    println!("Напиши число: /sound volume 150 или /sound threshold 30.");
                    return Ok(());
                };
                match which {
                    "volume" => settings.volume = percent,
                    _ => settings.threshold = percent,
                }
                self.core.set_voice_settings(settings).await?;
                show_scales(&self.core.voice_settings().await?);
                return Ok(());
            }
            _ => {
                show_sound(&settings, &devices.microphones, &devices.speakers);
                return Ok(());
            }
        }
        if which == "mic" || which == "speakers" {
            println!("Готово.");
        }
        self.core.set_voice_settings(settings).await
    }

    /// Tells who has come and who has left since the last time.
    pub async fn show_seats(&mut self) -> Result<(), CoreError> {
        let seated = self.core.rooms().await?;
        let others = seated.into_iter().filter(|s| s.user != self.core.user());
        let now: BTreeMap<UserId, Seated> = others.map(|seated| (seated.user, seated)).collect();
        let before = std::mem::replace(&mut self.seats, now.clone());
        let channels = self.core.channels().await?;
        let room = |seated: &Seated| {
            let found = channels.iter().find(|channel| channel.id == seated.channel);
            found.map_or("комнате", |channel| &channel.name)
        };
        for (user, seated) in &now {
            let was_in = before.get(user).map(|seated| seated.channel);
            if was_in != Some(seated.channel) {
                println!("* {} теперь в «{}»", self.name(*user).await?, room(seated));
            }
            let screen = |seated: &Seated| seated.screen.as_ref().map(|screen| screen.take);
            let shown = before.get(user).and_then(screen);
            if screen(seated) != shown {
                let name = self.name(*user).await?;
                match seated.screen {
                    Some(_) => println!("* {name} показывает экран. Смотреть: /watch {name}"),
                    None => println!("* {name} больше не показывает экран"),
                }
            }
        }
        for (user, seated) in &before {
            if !now.contains_key(user) {
                let name = self.name(*user).await?;
                println!("* {name} больше не в «{}»", room(seated));
            }
        }
        Ok(())
    }
}

const NO_ROOMS: &str = "Голосовых комнат пока нет. Создать: /room болталка";

fn show_sound(settings: &VoiceSettings, microphones: &[String], speakers: &[String]) {
    let chosen = |device: &Option<String>| match device {
        Some(name) => name.clone(),
        None => "как в системе".into(),
    };
    println!("Микрофон: {}", chosen(&settings.microphone));
    for (number, name) in (1..).zip(microphones) {
        println!("  {number}. {name}");
    }
    println!("Колонки: {}", chosen(&settings.speakers));
    for (number, name) in (1..).zip(speakers) {
        println!("  {number}. {name}");
    }
    show_scales(settings);
    println!(
        "Выбрать другие: /sound mic 1, /sound speakers 2, а 0 вернёт как в системе.\n\
         /sound noise включает и выключает шумодав, /sound strong давит шум глубже, \
         /sound music — чистый звук для музыки.\n\
         /sound volume 150 сделает микрофон громче, а с /sound threshold 30 друзья не услышат \
         того, что тише."
    );
}

fn show_scales(settings: &VoiceSettings) {
    println!("Громкость микрофона: {}%", settings.volume);
    match settings.threshold {
        0 => println!("Порог: выключен"),
        percent => println!("Порог: {percent}%"),
    }
}
