//! The microphone, the speakers and the key to talk.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Context, Entity, Role, SharedString, Subscription, Window, div,
};
use tokio::sync::mpsc::UnboundedSender;

use super::page::Page;
use super::parts::{note, title, title_and};
use crate::controls::{Choice, toggle};
use crate::hint::hint;
use crate::link::{Command, Devices, Sound, SoundChange, TalkKey, Update};
use crate::look::{dp, gives_way};
use crate::room::FPS;
use crate::words::{options, screen, sound as say};

/// Of the bar that shows the voice.
const TICKS: usize = 48;

pub struct SoundPage {
    commands: UnboundedSender<Command>,
    /// `None` until the program has told.
    chosen: Option<Sound>,
    key: TalkKey,
    devices: Devices,
    /// How loud the person is, while they are in a room.
    level: Entity<Option<f32>>,
    _watching: [Subscription; 2],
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

    fn begin(&mut self, _: &mut Window, _: &mut Context<Self>) {
        // Something may have been plugged in since the last time.
        self.send(Command::AskDevices);
    }

    fn end(&mut self, _: &mut Context<Self>) {
        self.stop_asking();
    }

    fn hear(&mut self, update: &Update, _: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Sound { chosen, key } => {
                (self.chosen, self.key) = (Some(chosen.clone()), key.clone());
            }
            Update::Devices(devices) => self.devices.clone_from(devices),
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
        level: Entity<Option<f32>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SoundPage {
        let watching = [
            cx.observe(&level, |_, _, cx| cx.notify()),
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
            level,
            _watching: watching,
        }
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

    fn level(&self, cx: &App) -> AnyElement {
        let Some(level) = *self.level.read(cx) else {
            return note(say::NO_LEVEL, cx);
        };
        let (on, off) = (cx.theme().primary, cx.theme().muted);
        let ticks = (0..TICKS).map(|n| {
            let is_lit = n as f32 / (TICKS as f32) < level;
            let tick = div().flex_1().h_full().rounded_full();
            tick.bg(if is_lit { on } else { off })
        });
        h_flex()
            .id("level")
            .role(Role::Meter)
            .test_support()
            .aria_label(say::LEVEL)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .aria_numeric_value(f64::from((level * 100.).round()))
            .h(dp(14.))
            .w_full()
            .gap(dp(4.))
            .children(ticks)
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
        let is_clean = self.chosen.as_ref().is_some_and(|sound| sound.music);
        let is_free = !is_clean || id == "music";
        let this = cx.weak_entity();
        let act = move |on, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.change(set(on), cx));
        };
        let more = || hint("about-music", say::MUSIC_MORE, say::MUSIC_ABOUT, cx);
        let more = (id == "music").then(more);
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
            self.level(cx),
            title(say::SPEAKERS),
            self.device(Way::Out, &sound, cx),
            title(say::WHEN),
        ];
        all.extend(self.talking(&sound, window, cx));
        all.extend([
            title(say::VOICE),
            self.part("echo", say::ECHO, sound.echo, SoundChange::Echo, cx),
            self.part("noise", say::NOISE, sound.noise, SoundChange::Noise, cx),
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
