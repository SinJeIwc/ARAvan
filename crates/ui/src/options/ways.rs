//! How the friends are connected with us, and what to do if they are not.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FontWeight, SharedString, Task, Window, div, px};
use tokio::sync::mpsc::UnboundedSender;

use super::page::Page;
use super::parts::{Act, acts, note, title};
use crate::faces::Faces;
use crate::group;
use crate::guise::Layer;
use crate::link::{Check, Command, Firewall, Group, Path, Update};
use crate::look::{Ground, Look as _, dp, gives_way};
use crate::words::{computers, household as say, options};

const EVERY: Duration = Duration::from_secs(2);

/// Whether the network has been looked at.
enum Checked {
    Never,
    Now,
    Done(Check),
}

/// The firewall of the system.
#[derive(Clone, Copy, PartialEq)]
enum Wall {
    /// There is nothing to tell about it.
    Away,
    Shut,
    /// The system asks the person whether it may be opened.
    Asking,
    Opened,
}

pub struct WaysPage {
    commands: UnboundedSender<Command>,
    faces: Entity<Faces>,
    group: Group,
    /// How everyone who is online is connected. `None` until the program has
    /// told.
    paths: Option<Vec<Path>>,
    asking: Option<Task<()>>,
    checked: Checked,
    wall: Wall,
}

impl Page for WaysPage {
    fn lead(&self) -> SharedString {
        options::WAYS_LEAD.into()
    }

    /// The ways change all the time, so they are asked for again and again, but
    /// only while somebody looks.
    fn begin(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.wall != Wall::Asking {
            self.wall = Wall::Away;
            self.send(Command::AskFirewall);
        }
        self.asking = Some(cx.spawn(async move |this, cx| {
            while this
                .update(cx, |this, _| this.send(Command::AskPaths))
                .is_ok()
            {
                cx.background_executor().timer(EVERY).await;
            }
        }));
    }

    fn end(&mut self, _: &mut Context<Self>) {
        self.asking = None;
    }

    fn regroup(&mut self, group: &Group, cx: &mut Context<Self>) {
        self.group = group.clone();
        cx.notify();
    }

    fn hear(&mut self, update: &Update, _: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Paths(paths) => self.paths = Some(paths.clone()),
            Update::Network(check) => self.checked = Checked::Done(check.clone()),
            Update::Firewall(Firewall::TurnsAway) => self.wall = Wall::Shut,
            Update::Firewall(Firewall::LetsIn) if self.wall == Wall::Asking => {
                self.wall = Wall::Opened;
            }
            Update::Firewall(Firewall::LetsIn) => {}
            _ => return,
        }
        cx.notify();
    }
}

impl Render for WaysPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ways = match &self.paths {
            Some(paths) if paths.is_empty() => {
                let nobody = div().id("nobody").test_support();
                vec![nobody.child(note(say::NOBODY, cx)).into_any_element()]
            }
            paths => {
                let paths = paths.iter().flatten();
                paths.map(|path| self.way(path, cx)).collect()
            }
        };
        let verdict = match &self.checked {
            Checked::Done(check) => Some(verdict(check, cx)),
            _ => None,
        };
        let check = Act {
            id: "check-network",
            icon: IconName::Radar,
            title: say::CHECK,
            about: match self.checked {
                Checked::Now => say::CHECKING,
                _ => say::CHECK_ABOUT,
            },
        };
        let check = check.button(
            cx,
            cx.listener(|this, _, _, cx| {
                if !matches!(this.checked, Checked::Now) {
                    this.checked = Checked::Now;
                    this.send(Command::CheckNetwork);
                    cx.notify();
                }
            }),
        );
        v_flex()
            .children(self.wall(cx))
            .child(title(say::WAYS))
            .children(ways)
            .child(title(say::INTERNET))
            .children(verdict)
            .child(acts([check]))
    }
}

impl WaysPage {
    pub fn new(group: Group, commands: UnboundedSender<Command>, faces: Entity<Faces>) -> WaysPage {
        WaysPage {
            commands,
            faces,
            group,
            paths: None,
            asking: None,
            checked: Checked::Never,
            wall: Wall::Away,
        }
    }

    fn send(&self, command: Command) {
        // Without the engine the whole program is closing.
        let _ = self.commands.send(command);
    }

    fn wall(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (icon, title, about) = match self.wall {
            Wall::Away => return None,
            Wall::Opened => (IconName::ShieldCheck, say::WALL_OPENED, None),
            _ => (IconName::ShieldAlert, say::WALL, Some(say::WALL_ABOUT)),
        };
        let is_asking = self.wall == Wall::Asking;
        let pass = about.map(|_| {
            let label = match is_asking {
                true => say::WALL_ASKING,
                false => say::WALL_PASS,
            };
            let button = Button::new("pass-firewall")
                .active(gives_way)
                .h(dp(38.))
                .px(dp(16.))
                .primary()
                .label(label)
                .disabled(is_asking)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.wall = Wall::Asking;
                    this.send(Command::PassFirewall);
                    cx.notify();
                }));
            h_flex().pt(dp(8.)).child(button)
        });
        let theme = cx.theme();
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .gap(dp(4.))
            .child(
                div()
                    .line_height(dp(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children(about.map(|about| {
                div()
                    .text_size(dp(14.))
                    .line_height(dp(21.))
                    .text_color(theme.muted_foreground)
                    .child(about)
            }))
            .children(pass);
        let label = [Some(title), about];
        let label: Vec<_> = label.into_iter().flatten().collect();
        let card = h_flex()
            .id("firewall")
            .test_support()
            .aria_label(label.join(". "))
            .items_start()
            .gap(dp(14.))
            .mt(dp(20.))
            .p(dp(16.))
            .rounded(theme.radius + px(2.))
            .bg(theme.muted)
            .child(Icon::from(icon).size(dp(20.)).text_color(theme.primary))
            .child(words);
        Some(card.into_any_element())
    }

    fn way(&self, path: &Path, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let name = match path.user == self.group.me {
            true => computers::ANOTHER.into(),
            false => self.group.name_of(path.user),
        };
        let (how, icon, colour) = match path.direct {
            true => (say::DIRECT, IconName::Zap, theme.primary),
            false => (say::RELAYED, IconName::RadioTower, theme.faint()),
        };
        let took = path.rtt_ms.map(say::ms);
        let label = [Some(name.as_ref()), Some(how), took.as_deref()];
        let label: Vec<_> = label.into_iter().flatten().collect();
        let faces = self.faces.read(cx);
        let place = (Layer::Panel, Ground::Sheet);
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .child(faces.nick((path.user, name.clone()), place, 1., cx))
            .child(
                div()
                    .text_size(dp(13.))
                    .line_height(dp(18.))
                    .text_color(theme.muted_foreground)
                    .child(how),
            );
        h_flex()
            .id(group::id("way", &path.user.0))
            .test_support()
            .aria_label(label.join(", "))
            .min_h(dp(54.))
            .gap(dp(12.))
            .child(faces.dressed(path.user, 34., Layer::Panel, 1.))
            .child(words)
            .children(took.map(|took| {
                div()
                    .text_size(dp(14.))
                    .text_color(theme.muted_foreground)
                    .child(took)
            }))
            .child(Icon::from(icon).size(dp(17.)).text_color(colour))
            .into_any_element()
    }
}

fn verdict(check: &Check, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let details = check.details.iter().enumerate();
    let details = details.map(|(number, (what, value))| {
        h_flex()
            .id(("detail", number))
            .test_support()
            .aria_label(format!("{what}: {value}"))
            .justify_between()
            .gap(dp(12.))
            .text_size(dp(13.5))
            .line_height(dp(22.))
            .child(div().text_color(theme.muted_foreground).child(what.clone()))
            .child(div().min_w_0().truncate().child(value.clone()))
    });
    let details: Vec<_> = details.collect();
    let fits = check.fits_a_node.then(|| {
        div()
            .id("fits-a-node")
            .test_support()
            .pt(dp(4.))
            .text_size(dp(14.))
            .line_height(dp(21.))
            .child(say::FITS_A_NODE)
    });
    v_flex()
        .id("verdict")
        .test_support()
        .aria_label(format!("{}. {}", check.verdict, check.about))
        .gap(dp(4.))
        .mb(dp(8.))
        .p(dp(16.))
        .rounded(theme.radius + px(2.))
        .bg(theme.muted)
        .child(
            div()
                .line_height(dp(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(check.verdict.clone()),
        )
        .child(
            div()
                .text_size(dp(14.))
                .line_height(dp(21.))
                .text_color(theme.muted_foreground)
                .child(check.about.clone()),
        )
        .children(fits)
        .when(!details.is_empty(), |card| {
            card.child(v_flex().pt(dp(8.)).children(details))
        })
        .into_any_element()
}
