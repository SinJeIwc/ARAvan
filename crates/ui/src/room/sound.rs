//! The panel about the microphone, the speakers and the key to talk.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Context, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Role, SharedString, Window, div,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::link::{Command, Devices, Sound, SoundChange, TalkKey, Update};
use crate::look::{dp, gives_way};
use crate::tune::controls::{Choice, toggle};
use crate::tune::{note, title};
use crate::words::sound as say;

/// Of the bar that shows the voice.
const TICKS: usize = 32;

pub enum Event {
    /// The person has seen enough of it.
    Close,
}

pub struct SoundPanel {
    commands: UnboundedSender<Command>,
    /// `None` until the program has told.
    chosen: Option<Sound>,
    key: TalkKey,
    devices: Devices,
    /// How loud the person is, while they are in a room.
    level: Option<f32>,
    focus: FocusHandle,
}

impl EventEmitter<Event> for SoundPanel {}

impl Focusable for SoundPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What a part of the sound comes from or goes to.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    In,
    Out,
}

impl SoundPanel {
    pub fn new(commands: UnboundedSender<Command>, cx: &mut Context<Self>) -> SoundPanel {
        SoundPanel {
            commands,
            chosen: None,
            key: TalkKey::Unset,
            devices: Devices::default(),
            level: None,
            focus: cx.focus_handle(),
        }
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }

    pub fn hear(&mut self, update: &Update, cx: &mut Context<Self>) {
        match update {
            Update::Sound { chosen, key } => {
                (self.chosen, self.key) = (Some(chosen.clone()), key.clone());
            }
            Update::Devices(devices) => self.devices.clone_from(devices),
            _ => return,
        }
        cx.notify();
    }

    /// `None` is outside of any room.
    pub fn show_level(&mut self, level: Option<f32>, cx: &mut Context<Self>) {
        if self.level != level {
            self.level = level;
            cx.notify();
        }
    }

    /// The panel is before the eyes.
    pub fn begin(&self) {
        // Something may have been plugged in since the last time.
        self.send(Command::AskDevices);
    }

    /// Whoever does not see the question any more does not answer it with the
    /// key they press.
    pub fn stop_asking(&self) {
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
        let Some(level) = self.level else {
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
        toggle(id, label, on && is_free, is_free.then_some(act), cx)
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

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .flex_none()
            .justify_between()
            .pt(dp(16.))
            .pb(dp(6.))
            .pl(dp(20.))
            .pr(dp(14.))
            .child(
                div()
                    .text_size(dp(24.))
                    .font_weight(FontWeight::BOLD)
                    .child(say::TITLE),
            )
            .child(
                Button::new("close-sound")
                    .active(gives_way)
                    .ghost()
                    .icon(IconName::X)
                    .tooltip(crate::words::look::CLOSE)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
            )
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
            gap(),
            note(say::MUSIC_ABOUT, cx),
        ]);
        all
    }
}

impl Render for SoundPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.content(window, cx);
        let is_waiting = self.key == TalkKey::Waiting;
        let theme = cx.theme();
        v_flex()
            .id("sound-panel")
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .rounded_t(theme.radius_lg)
            .overflow_hidden()
            .bg(theme.background)
            // The program sees the key by itself, and here it must do nothing.
            .when(is_waiting, |panel| {
                panel
                    .capture_key_down(|_, _, cx| cx.stop_propagation())
                    .capture_key_up(|_, _, cx| cx.stop_propagation())
            })
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(Event::Close);
                }
            }))
            .child(self.header(cx))
            .child(
                v_flex()
                    .id("sound-settings")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(dp(20.))
                    .pb(dp(24.))
                    .children(content),
            )
    }
}
