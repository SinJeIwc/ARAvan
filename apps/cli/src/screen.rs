//! Screens: showing one and watching one. A terminal has no place for the
//! picture, but it can tell how well it comes.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use aravan_core::CoreError;
use aravan_core::screen::{Look, Painted, Picture, Plan, Watching};
use tokio::task::JoinHandle;
use tokio::time::timeout_at;

use crate::chat::Chat;

/// The screen of a friend that is being watched, until it is dropped.
pub struct Cinema(JoinHandle<()>);

impl Drop for Cinema {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Chat<'_> {
    /// Whether this was a command about screens.
    pub async fn enter_screen(&mut self, line: &str) -> Result<bool, CoreError> {
        let (command, what) = line.split_once(' ').unwrap_or((line, ""));
        let what = what.trim();
        match command {
            "/screens" => self.show_sources().await?,
            "/show" => self.show(what).await?,
            "/stop" => {
                let seated = self.core.rooms().await?;
                let mut own = seated.iter().filter(|s| s.user == self.core.user());
                if own.any(|seated| seated.screen.is_some()) {
                    self.core.stop_screen().await;
                    println!("Экран больше никто не видит.");
                } else {
                    println!("Ты ничего не показываешь.");
                }
            }
            "/watch" if what.is_empty() => {
                self.cinema = None;
                println!("Ты больше не смотришь.");
            }
            "/watch" => self.watch(what).await?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    async fn show_sources(&mut self) -> Result<(), CoreError> {
        self.sources = self.core.screens().await?;
        if self.sources.is_empty() {
            println!("Показать нечего.");
        }
        for (number, source) in (1..).zip(&self.sources) {
            let kind = match source.is_window {
                true => "окно",
                false => "экран",
            };
            let (width, height) = (source.width, source.height);
            println!("  {number}. {kind} {width}×{height}: {}", source.title);
        }
        Ok(())
    }

    async fn show(&mut self, what: &str) -> Result<(), CoreError> {
        let mut words = what.split_whitespace();
        let Some(number) = words.next().and_then(|word| word.parse::<usize>().ok()) else {
            println!("Напиши номер: /show 1. Все номера покажет /screens.");
            return Ok(());
        };
        let words: Vec<_> = words.collect();
        if self.sources.is_empty() {
            self.sources = self.core.screens().await?;
        }
        let source = number.checked_sub(1).and_then(|i| self.sources.get(i));
        let Some(source) = source else {
            println!("Такого экрана нет. Все номера покажет /screens.");
            return Ok(());
        };
        let mut plan = Plan::default();
        if words.contains(&"text") {
            plan.look = Look::Sharp;
        }
        let with_sound = words.contains(&"sound");
        let has_sound = self.core.show_screen(source, plan, with_sound).await?;
        println!("Теперь экран может смотреть каждый в комнате. Закончить: /stop");
        if with_sound && !has_sound {
            println!("Звук на этой системе передать не получится, только картинку.");
        }
        Ok(())
    }

    async fn watch(&mut self, name: &str) -> Result<(), CoreError> {
        let Some(user) = self.find_person(name).await? else {
            return Ok(());
        };
        let seated = self.core.rooms().await?;
        let mut shows = seated.iter().filter(|s| s.screen.is_some());
        let Some(shown) = shows.find(|seated| seated.user == user) else {
            println!("{name} ничего не показывает.");
            return Ok(());
        };
        let watching = self.core.watch(shown.device, None).await?;
        self.cinema = Some(Cinema(tokio::spawn(tell(watching, name.into()))));
        println!("Подключаюсь к экрану. Закончить: /watch");
        Ok(())
    }

    /// Tells who has begun and who has stopped to watch.
    pub async fn show_viewers(&mut self) -> Result<(), CoreError> {
        let viewers = self.core.viewers().await?;
        let now: BTreeSet<_> = viewers.iter().map(|viewer| viewer.user).collect();
        let before = std::mem::replace(&mut self.viewers, now.clone());
        for user in now.difference(&before) {
            println!("* {} смотрит твой экран", self.name(*user).await?);
        }
        for user in before.difference(&now) {
            println!("* {} больше не смотрит твой экран", self.name(*user).await?);
        }
        Ok(())
    }

    /// How the picture goes to everyone who watches.
    pub async fn show_quality(&self) -> Result<(), CoreError> {
        for viewer in self.core.viewers().await? {
            let Some(picture) = viewer.picture else {
                continue;
            };
            let Painted {
                width,
                height,
                fps,
                rate,
                is_hardware,
                ..
            } = picture;
            let name = self.name(viewer.user).await?;
            let who = match is_hardware {
                true => "сжимает видеокарта",
                false => "сжимает процессор",
            };
            let megabits = f64::from(rate.0) / 1e6;
            println!(
                "  {name} смотрит экран: {width}×{height}, до {fps} картинок в секунду, \
                 {megabits:.1} Мбит/с, {who}"
            );
        }
        Ok(())
    }
}

/// Says how the picture comes: soon, and then now and again.
async fn tell(mut watching: Watching, name: String) {
    let mut pause = Duration::from_secs(2);
    let mut has_come = false;
    loop {
        let start = Instant::now();
        let (mut count, mut last) = (0, None::<Picture>);
        while let Ok(picture) = timeout_at((start + pause).into(), watching.picture()).await {
            let Some(picture) = picture else {
                println!("* {name} больше не показывает экран, или связь пропала");
                return;
            };
            count += 1;
            last = Some(picture);
        }
        match last {
            Some(picture) => println!(
                "* Экран {}×{}, {:.0} картинок в секунду",
                picture.width(),
                picture.height(),
                f64::from(count) / pause.as_secs_f64()
            ),
            None if has_come => {}
            None => println!("* Картинка ещё не пришла"),
        }
        has_come |= count > 0;
        pause = Duration::from_secs(10);
    }
}
