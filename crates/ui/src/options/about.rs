//! Which program this is, and what to do when it breaks.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, FontWeight, SharedString, Window, div};
use tokio::sync::mpsc::UnboundedSender;

use super::page::Page;
use super::parts::{Act, acts, note, title};
use crate::controls::toggle;
use crate::link::{Command, Update};
use crate::look::{self, dp};
use crate::news::Version;
use crate::scene::still;
use crate::words::{self, household as say, news, options};

pub struct AboutPage {
    commands: UnboundedSender<Command>,
    /// `None` where it cannot be changed.
    autostart: Option<bool>,
}

impl AboutPage {
    pub fn new(commands: UnboundedSender<Command>) -> AboutPage {
        AboutPage {
            commands,
            autostart: None,
        }
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }
}

impl Page for AboutPage {
    fn lead(&self) -> SharedString {
        options::ABOUT_LEAD.into()
    }

    fn hear(&mut self, update: &Update, _: &mut Window, cx: &mut Context<Self>) {
        if let Update::Autostart(on) = update {
            self.autostart = Some(*on);
            cx.notify();
        }
    }
}

impl Render for AboutPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let version = match cx.try_global::<Version>() {
            Some(Version(version)) => news::this_is(version),
            None => words::APP.into(),
        };
        let words = v_flex()
            .min_w_0()
            .child(
                div()
                    .id("version")
                    .test_support()
                    .aria_label(version.clone())
                    .text_size(dp(20.))
                    .line_height(dp(28.))
                    .font_weight(FontWeight::BOLD)
                    .child(version),
            )
            .child(
                div()
                    .text_size(dp(14.))
                    .line_height(dp(21.))
                    .text_color(cx.theme().muted_foreground)
                    .child(options::LICENCE),
            );
        let logo = div().flex_none().size(dp(72.));
        let this_program = h_flex()
            .pt(dp(24.))
            .gap(dp(18.))
            .child(logo.child(still(look::taste(cx).logo)))
            .child(words);
        let starts = self.autostart.map(|on| {
            let this = cx.weak_entity();
            let act = move |on, _: &mut Window, cx: &mut gpui_kit::App| {
                let _ = this.update(cx, |this, _| this.send(Command::Autostart(on)));
            };
            v_flex().child(title(options::START)).child(toggle(
                "autostart",
                words::AUTOSTART,
                None,
                on,
                Some(act),
                cx,
            ))
        });
        let save = Act {
            id: "save-log",
            icon: IconName::ScrollText,
            title: say::SAVE_LOG,
            about: say::SAVE_LOG_ABOUT,
        };
        let save = save.button(
            cx,
            cx.listener(|this, _, _, _| this.send(Command::SaveDiary)),
        );
        v_flex()
            .child(this_program)
            .children(starts)
            .child(title(say::BROKEN))
            .child(note(say::BROKEN_ABOUT, cx))
            .child(acts([save]))
    }
}
