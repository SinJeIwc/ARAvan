//! The microphone, the speakers and the key to talk.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Anchor, AnyElement, App, Context, Entity, SharedString, Subscription, Window, div};
use tokio::sync::mpsc::UnboundedSender;

use self::level::Level;
use super::page::Page;
use super::parts::{note, title, title_and};
use crate::controls::{Choice, slider, slider_and, toggle};
use crate::hint::hint;
use crate::link::{Command, Devices, Sound, SoundChange, TalkKey, Trial, Update};
use crate::look::{dp, gives_way};
use crate::room::FPS;
use crate::words::{options, screen, sound as say};

mod level;
mod trial;

pub struct SoundPage {
    commands: UnboundedSender<Command>,
    /// `None` until the program has told.
    chosen: Option<Sound>,
    key: TalkKey,
    devices: Devices,
    level: Entity<Level>,
    volume: Entity<SliderState>,
    threshold: Entity<SliderState>,
    trial: Trial,
    /// There the microphone is busy.
    is_in_a_room: bool,
    _watching: [Subscription; 3],
}

/// What a part of the sound comes from or goes to.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    In,
    Out,
}

impl Page for SoundPage {
    fn lead(&self) -> SharedString {
        options::SOUND_LEAD.into()
    }

    fn begin(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        // Something may have been plugged in since the last time.
        self.send(Command::AskDevices);
        self.level.update(cx, |level, cx| level.show(true, cx));
    }

    fn end(&mut self, cx: &mut Context<Self>) {
        self.stop_asking();
        self.stop_the_trial();
        self.level.update(cx, |level, cx| level.show(false, cx));
    }

    fn hear(&mut self, update: &Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Sound { chosen, key } => {
                (self.chosen, self.key) = (Some(chosen.clone()), key.clone());
                self.follow(window, cx);
            }
            Update::Devices(devices) => self.devices.clone_from(devices),
            Update::Voice(voice) => self.is_in_a_room = voice.own().is_some(),
            Update::Trial(trial) => self.trial = *trial,
            Update::Level(level) => {
                let level = level.unwrap_or(0.);
                return self.level.update(cx, |bar, cx| bar.hear(level, cx));
            }
            _ => return,
        }
        cx.notify();
    }

    /// The program sees the key by itself.
    fn keeps_keys(&self) -> bool {
        self.key == TalkKey::Waiting
    }
}

impl Render for SoundPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().children(self.content(window, cx))
    }
}

impl SoundPage {
    pub fn new(
        commands: UnboundedSender<Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SoundPage {
        let (least, most) = (Sound::VOLUMES.start(), Sound::VOLUMES.end());
        let volume = cx.new(|_| {
            let slider = SliderState::new().min(*least as f32).max(*most as f32);
            slider.step(10.)
        });
        let threshold = cx.new(|_| SliderState::new().min(0.).max(100.).step(5.));
        let watching = [
            Self::turn(&volume, SoundChange::Volume, cx),
            Self::turn(&threshold, SoundChange::Threshold, cx),
            cx.observe_window_activation(window, |this, window, _| {
                if !window.is_window_active() {
                    this.stop_asking();
                }
            }),
        ];
        SoundPage {
            commands,
            chosen: None,
            key: TalkKey::Unset,
            devices: Devices::default(),
            level: cx.new(|cx| Level::new(cx)),
            volume,
            threshold,
            trial: Trial::Off,
            is_in_a_room: false,
            _watching: watching,
        }
    }

    fn turn(
        slider: &Entity<SliderState>,
        set: fn(u32) -> SoundChange,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe(slider, move |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(value) = event {
                this.change(set(value.end().round() as u32), cx);
            }
        })
    }

    /// The settings may be changed by something else.
    fn follow(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sound) = &self.chosen else { return };
        for (slider, value) in [
            (&self.volume, sound.volume),
            (&self.threshold, sound.threshold),
        ] {
            let value = value as f32;
            if slider.read(cx).value().end() != value {
                slider.update(cx, |slider, cx| slider.set_value(value, window, cx));
            }
        }
        self.mark(cx);
    }

    fn mark(&self, cx: &mut Context<Self>) {
        let sound = self.chosen.as_ref().filter(|sound| !sound.music);
        let threshold = sound.map_or(0., |sound| sound.threshold as f32 / 100.);
        self.level.update(cx, |level, cx| level.mark(threshold, cx));
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }

    /// Whoever does not see the question any more does not answer it with the
    /// key they press.
    fn stop_asking(&self) {
        if self.key == TalkKey::Waiting {
            self.send(Command::ChooseKey(false));
        }
    }

    /// Shown at once: waking a headset takes seconds, and the program tells later
    /// how it went.
    fn change(&mut self, change: SoundChange, cx: &mut Context<Self>) {
        if change == SoundChange::HoldToTalk(false) {
            self.stop_asking();
        }
        if let Some(chosen) = &mut self.chosen {
            chosen.change(change.clone());
            self.send(Command::Sound(change));
            self.mark(cx);
            cx.notify();
        }
    }

    fn device(&self, way: Way, sound: &Sound, cx: &mut Context<Self>) -> AnyElement {
        let (id, kind, all, chosen) = match way {
            Way::In => (
                "microphones",
                say::MICROPHONE,
                self.devices.microphones.clone(),
                sound.microphone.clone(),
            ),
            Way::Out => (
                "speakers",
                say::SPEAKERS,
                self.devices.speakers.clone(),
                sound.speakers.clone(),
            ),
        };
        let lost = match &chosen {
            Some(name) if !all.contains(name) => Some(match way {
                Way::In => say::NO_MICROPHONE,
                Way::Out => say::NO_SPEAKERS,
            }),
            _ => None,
        };
        let name = chosen.clone().unwrap_or_else(|| say::USUAL.into());
        let label = match (&chosen, lost) {
            (None, _) => format!("{kind}: {}", say::USUAL.to_lowercase()),
            (_, None) => format!("{kind}: {name}"),
            (_, Some(lost)) => format!("{kind}: {name}, {lost}"),
        };
        let muted = cx.theme().muted_foreground;
        let content = h_flex()
            .w_full()
            .gap(dp(10.))
            .child(div().min_w_0().truncate().child(name))
            .child(
                div()
                    .flex_1()
                    .whitespace_nowrap()
                    .text_left()
                    .text_size(dp(13.))
                    .text_color(muted)
                    .children(lost),
            )
            .child(Icon::from(IconName::ChevronDown).text_color(muted));
        let this = cx.weak_entity();
        Button::new(id)
            .active(gives_way)
            .accessibility_label(label)
            .w_full()
            .h(dp(42.))
            .px(dp(14.))
            .child(content)
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                let names = std::iter::once(None).chain(all.iter().cloned().map(Some));
                names.fold(menu, |menu, name| {
                    let label = name.clone().unwrap_or_else(|| say::USUAL.into());
                    let item = PopupMenuItem::new(label).checked(name == chosen);
                    let this = this.clone();
                    menu.item(item.on_click(move |_, _, cx| {
                        let name = name.clone();
                        let change = match way {
                            Way::In => SoundChange::Microphone(name),
                            Way::Out => SoundChange::Speakers(name),
                        };
                        let _ = this.update(cx, |this, cx| this.change(change, cx));
                    }))
                })
            })
            .into_any_element()
    }

    /// How loud the person is and from where on friends hear them.
    fn scales(&self, sound: &Sound, cx: &App) -> AnyElement {
        let is_free = !sound.music;
        let threshold = match sound.threshold {
            0 => say::NO_THRESHOLD.into(),
            _ if !is_free => say::NO_THRESHOLD.into(),
            percent => say::percent(percent),
        };
        let more = hint(
            "about-threshold",
            say::THRESHOLD_MORE,
            say::THRESHOLD_ABOUT,
            cx,
        );
        h_flex()
            .pt(dp(6.))
            .pb(dp(8.))
            .flex_wrap()
            .gap(dp(24.))
            .child(slider(
                say::VOLUME,
                say::percent(sound.volume),
                &self.volume,
                cx,
            ))
            .child(slider_and(
                say::THRESHOLD,
                more,
                threshold,
                &self.threshold,
                is_free,
                cx,
            ))
            .into_any_element()
    }

    fn part(
        &self,
        id: &'static str,
        label: &'static str,
        on: bool,
        set: fn(bool) -> SoundChange,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chosen = self.chosen.as_ref();
        let is_clean = chosen.is_some_and(|sound| sound.music);
        // Going deeper says nothing while the noise removal itself is off.
        let has_noise = chosen.is_none_or(|sound| sound.noise);
        let is_free = match id {
            "music" => true,
            "strong" => !is_clean && has_noise,
            _ => !is_clean,
        };
        let this = cx.weak_entity();
        let act = move |on, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.change(set(on), cx));
        };
        let more = match id {
            "music" => Some(hint("about-music", say::MUSIC_MORE, say::MUSIC_ABOUT, cx)),
            "strong" => Some(hint(
                "about-strong",
                say::STRONG_MORE,
                say::STRONG_ABOUT,
                cx,
            )),
            _ => None,
        };
        toggle(id, label, more, on && is_free, is_free.then_some(act), cx)
    }

    fn talking(
        &self,
        sound: &Sound,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let this = cx.weak_entity();
        let ways = Choice::new(
            "hold",
            say::WHEN,
            sound.hold_to_talk,
            [false, true],
            |hold| if hold { say::HOLD } else { say::ALWAYS },
            move |hold, _, cx| {
                let change = SoundChange::HoldToTalk(hold);
                let _ = this.update(cx, |this, cx| this.change(change, cx));
            },
        );
        let mut all = vec![ways.segments(window, cx)];
        if sound.hold_to_talk {
            all.push(div().h(dp(12.)).into_any_element());
            all.extend(self.talk_key(cx));
        }
        all
    }

    fn talk_key(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let is_waiting = self.key == TalkKey::Waiting;
        let label: SharedString = match &self.key {
            TalkKey::Impossible => {
                let why = div().id("no-talk-key").test_support();
                let why = why.aria_label(say::NO_KEY).child(note(say::NO_KEY, cx));
                return vec![why.into_any_element()];
            }
            TalkKey::Unset => say::CHOOSE_KEY.into(),
            TalkKey::Waiting => say::PRESS_KEY.into(),
            TalkKey::Named(name) => say::key(name).into(),
        };
        let button = Button::new("talk-key")
            .active(gives_way)
            .when(is_waiting, |button| button.primary())
            .accessibility_label(label.clone())
            .w_full()
            .h(dp(42.))
            .child(div().truncate().child(label))
            .on_click(cx.listener(move |this, _, _, _| {
                this.send(Command::ChooseKey(!is_waiting));
            }));
        let about = match is_waiting {
            true => say::PRESS_ABOUT,
            false => say::KEY_ABOUT,
        };
        vec![
            button.into_any_element(),
            div().h(dp(10.)).into_any_element(),
            note(about, cx),
        ]
    }

    fn pictures(&self, fps: u32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let choice = Choice::new(
            "fps",
            screen::FPS,
            fps,
            FPS,
            screen::fps,
            move |fps, _, cx| {
                let _ = this.update(cx, |this, cx| this.change(SoundChange::Fps(fps), cx));
            },
        );
        choice.segments(window, cx)
    }

    fn content(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(sound) = self.chosen.clone() else {
            return vec![];
        };
        let gap = || div().h(dp(12.)).into_any_element();
        let mut all = vec![
            title(say::MICROPHONE),
            self.device(Way::In, &sound, cx),
            gap(),
            self.level.clone().into_any_element(),
            gap(),
        ];
        all.extend(self.try_it(cx));
        all.extend([
            self.scales(&sound, cx),
            title(say::SPEAKERS),
            self.device(Way::Out, &sound, cx),
            title(say::WHEN),
        ]);
        all.extend(self.talking(&sound, window, cx));
        all.extend([
            title(say::VOICE),
            self.part("echo", say::ECHO, sound.echo, SoundChange::Echo, cx),
            self.part("noise", say::NOISE, sound.noise, SoundChange::Noise, cx),
            self.part("strong", say::STRONG, sound.strong, SoundChange::Strong, cx),
            self.part("gain", say::GAIN, sound.gain, SoundChange::Gain, cx),
            self.part("music", say::MUSIC, sound.music, SoundChange::Music, cx),
            title_and(
                screen::FPS_TITLE,
                // There is nothing below, and it would lie over the choice.
                hint("about-fps", screen::FPS_MORE, screen::FPS_ABOUT, cx)
                    .anchor(Anchor::BottomCenter),
            ),
            self.pictures(sound.fps, window, cx),
        ]);
        all
    }
}
