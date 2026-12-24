//! The root of the window: decides which screen to show and passes news to it.

use std::time::Duration;

use gpui_kit::component::{ActiveTheme as _, Disableable, TitleBar, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt, AnyElement, App, Context, Entity, FontWeight, SharedString,
    Subscription, Task, Window, WindowBounds, WindowOptions, div, px, size,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::group::GroupScreen;
use crate::link::{Command, Link, Question, Update};
use crate::look::{self, Light, dp};
use crate::secret::Secret;
use crate::welcome::Welcome;
use crate::words;

pub fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(1180.), px(760.)), cx)),
        window_min_size: Some(size(px(720.), px(480.))),
        ..TitleBar::window_options()
    }
}

pub struct AppWindow {
    commands: UnboundedSender<Command>,
    screen: Screen,
    /// The person has just got their 24 words and has to write them down.
    words: Option<Entity<Secret>>,
    light: &'static Light,
    /// The light that is going out.
    before: Option<&'static Light>,
    /// Makes every change of the light a new animation.
    changes: usize,
    _listening: Task<()>,
    _system: Subscription,
}

enum Screen {
    Waiting,
    Welcome(Entity<Welcome>),
    Group(Entity<GroupScreen>),
    Broken(SharedString),
}

impl AppWindow {
    pub fn new(link: Link, window: &mut Window, cx: &mut Context<Self>) -> AppWindow {
        window.set_window_title(words::APP);
        look::system_is(window.appearance(), cx);
        let system = cx.observe_window_appearance(window, |_, window, cx| {
            look::system_is(window.appearance(), cx);
        });
        AppWindow {
            commands: link.commands,
            screen: Screen::Waiting,
            words: None,
            light: Light::home(),
            before: None,
            changes: 0,
            _listening: Self::listen(link.updates, window, cx),
            _system: system,
        }
    }

    fn listen(
        mut updates: UnboundedReceiver<Update>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            while let Some(update) = updates.recv().await {
                let heard = this.update_in(cx, |this, window, cx| this.hear(update, window, cx));
                if heard.is_err() {
                    return;
                }
            }
        })
    }

    fn hear(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Outside { trouble } => {
                let welcome = self.welcome(window, cx);
                welcome.update(cx, |welcome, cx| welcome.stop(trouble, cx));
            }
            Update::Busy => {
                let welcome = self.welcome(window, cx);
                welcome.update(cx, |welcome, cx| welcome.wait(cx));
            }
            Update::Broken(why) => self.screen = Screen::Broken(why.into()),
            Update::Group(group) => match &self.screen {
                Screen::Group(screen) => {
                    screen.update(cx, |screen, cx| screen.regroup(group, window, cx));
                }
                old => {
                    if matches!(old, Screen::Welcome(welcome) if welcome.read(cx).made_keys()) {
                        self.show_words(cx);
                    }
                    let commands = self.commands.clone();
                    let screen = cx.new(|cx| GroupScreen::new(group, commands, window, cx));
                    self.screen = Screen::Group(screen);
                }
            },
            Update::Secret(Question::Phrase, words) if self.words.is_some() => {
                if let Some(secret) = &self.words {
                    secret.update(cx, |secret, cx| secret.answer(words, cx));
                }
            }
            update => {
                if let Screen::Group(screen) = &self.screen {
                    screen.update(cx, |screen, cx| screen.hear(update, window, cx));
                }
            }
        }
        cx.notify();
    }

    fn welcome(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Welcome> {
        if let Screen::Welcome(welcome) = &self.screen {
            return welcome.clone();
        }
        let commands = self.commands.clone();
        let welcome = cx.new(|cx| Welcome::new(commands, window, cx));
        self.screen = Screen::Welcome(welcome.clone());
        welcome
    }

    fn show_words(&mut self, cx: &mut Context<Self>) {
        let _ = self.commands.send(Command::Ask(Question::Phrase));
        self.words = Some(cx.new(|_| Secret::new(Question::Phrase)));
    }

    fn turn_the_light(&mut self, cx: &mut Context<Self>) {
        let light = match &self.screen {
            Screen::Group(screen) if self.words.is_none() => screen.read(cx).light(),
            _ => Light::home(),
        };
        if light.name != self.light.name {
            self.before = Some(self.light);
            self.light = light;
            self.changes += 1;
            light.shine(cx);
        }
    }

    fn glow(&self, cx: &App) -> AnyElement {
        let theme = look::worn(cx);
        let glow = self.light.glow(theme);
        let Some(before) = self.before.filter(|_| !cx.reduce_motion()) else {
            return glow.into_any_element();
        };
        let fading = Animation::new(Duration::from_millis(450));
        div()
            .absolute()
            .inset_0()
            .child(before.glow(theme))
            .child(
                glow.with_animation(("light", self.changes), fading, |glow, done| {
                    glow.opacity(done)
                }),
            )
            .into_any_element()
    }

    fn words(&self, secret: &Entity<Secret>, cx: &mut Context<Self>) -> AnyElement {
        use crate::welcome::{card, submit, title};
        card(cx)
            .child(title(
                words::welcome::WORDS,
                words::welcome::WORDS_ABOUT,
                cx,
            ))
            .child(secret.clone())
            .child(
                submit("written", words::welcome::WRITTEN)
                    .disabled(!secret.read(cx).is_answered())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.words = None;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}

impl Render for AppWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::base::TestSupportExt as _;

        self.turn_the_light(cx);
        let middle = || v_flex().size_full().items_center().justify_center();
        let (name, screen) = match (&self.words, &self.screen) {
            (Some(secret), _) => (
                None,
                middle().child(self.words(secret, cx)).into_any_element(),
            ),
            (None, Screen::Waiting) => (None, div().into_any_element()),
            (None, Screen::Welcome(welcome)) => {
                (None, middle().child(welcome.clone()).into_any_element())
            }
            (None, Screen::Group(group)) => (
                Some(group.read(cx).name()),
                group.clone().into_any_element(),
            ),
            (None, Screen::Broken(why)) => {
                let why = div()
                    .id("broken")
                    .test_support()
                    .aria_label(why.clone())
                    .child(why.clone());
                let card = crate::welcome::card(cx).child(why);
                (None, middle().child(card).into_any_element())
            }
        };
        // Left to itself, the bar adds a gradient of its own.
        let clear = cx.theme().title_bar;
        let bar = TitleBar::new().bg(clear).h(dp(44.)).pl(dp(20.)).child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(name.unwrap_or(words::APP.into())),
        );
        v_flex()
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.glow(cx))
            .child(bar)
            .child(div().flex_1().min_h_0().w_full().child(screen))
    }
}
