//! How the friends are connected with us, and what to do if they are not.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, Window, div, px};

use super::people::Act;
use super::{Household, Tab, id};
use crate::guise::Layer;
use crate::link::{Check, Command, Path, Space};
use crate::look::{Ground, Look as _, dp};
use crate::news::Version;
use crate::tune::controls::Choice;
use crate::tune::{note, title};
use crate::words::{files::size, household as say, news as say_news};

const EVERY: Duration = Duration::from_secs(2);

const GB: u64 = 1 << 30;
/// How much of the disk may be given to files.
const SPACES: [u64; 6] = [2 * GB, 5 * GB, 10 * GB, 25 * GB, 50 * GB, 100 * GB];

/// Whether the network has been looked at.
#[derive(Default)]
pub(super) enum Checked {
    #[default]
    Never,
    Now,
    Done(Check),
}

impl Household {
    /// The ways change all the time, and so does the place that files take. They
    /// are asked for again and again, but only while somebody looks.
    pub(super) fn follow_the_ways(&mut self, cx: &mut Context<Self>) {
        if !self.is_open || self.tab != Tab::Links {
            self.asking = None;
            return;
        }
        if self.asking.is_some() {
            return;
        }
        self.asking = Some(cx.spawn(async move |this, cx| {
            while this
                .update(cx, |this, _| {
                    this.send(Command::AskPaths);
                    this.send(Command::AskSpace);
                })
                .is_ok()
            {
                cx.background_executor().timer(EVERY).await;
            }
        }));
    }

    pub(super) fn links(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut all = vec![title(say::WAYS)];
        match &self.paths {
            Some(paths) if paths.is_empty() => {
                let nobody = div().id("nobody").test_support();
                all.push(nobody.child(note(say::NOBODY, cx)).into_any_element());
            }
            paths => all.extend(paths.iter().flatten().map(|path| self.way(path, cx))),
        }

        all.push(title(say::INTERNET));
        if let Checked::Done(check) = &self.checked {
            all.push(verdict(check, cx));
        }
        let is_busy = matches!(self.checked, Checked::Now);
        let check = Act {
            id: "check-network",
            icon: IconName::Radar,
            title: say::CHECK,
            about: if is_busy {
                say::CHECKING
            } else {
                say::CHECK_ABOUT
            },
        };
        let check = self.act(check, cx, |this, _, cx| {
            if !matches!(this.checked, Checked::Now) {
                this.checked = Checked::Now;
                this.send(Command::CheckNetwork);
                cx.notify();
            }
        });

        let save = Act {
            id: "save-log",
            icon: IconName::ScrollText,
            title: say::SAVE_LOG,
            about: say::SAVE_LOG_ABOUT,
        };
        let save = self.act(save, cx, |this, _, _| this.send(Command::SaveDiary));
        let wide = |act| div().mx(dp(-12.)).child(act).into_any_element();
        all.push(wide(check));
        if let Some(space) = self.space {
            all.extend(self.space(space, window, cx));
        }
        all.extend([title(say::BROKEN), note(say::BROKEN_ABOUT, cx), wide(save)]);
        all.extend(cx.try_global::<Version>().map(|Version(version)| {
            let version = say_news::this_is(version);
            div()
                .id("version")
                .test_support()
                .aria_label(version.clone())
                .pt(dp(16.))
                .text_size(dp(13.))
                .text_color(cx.theme().muted_foreground)
                .child(version)
                .into_any_element()
        }));
        all
    }

    fn space(&self, space: Space, window: &mut Window, cx: &mut Context<Self>) -> [AnyElement; 4] {
        let Space { taken, limit } = space;
        let this = cx.weak_entity();
        let choice = Choice::new(
            "space",
            say::SPACE,
            limit,
            SPACES,
            size,
            move |bytes, _, cx| {
                let _ = this.update(cx, |this, _| this.send(Command::GiveSpace(bytes)));
            },
        );
        let taken = say::taken(taken);
        let taken = div()
            .id("taken")
            .test_support()
            .aria_label(taken.clone())
            .pt(dp(10.))
            .text_size(dp(13.))
            .text_color(cx.theme().muted_foreground)
            .child(taken);
        [
            title(say::SPACE),
            note(say::SPACE_ABOUT, cx),
            choice.pills(window, cx),
            taken.into_any_element(),
        ]
    }

    fn way(&self, path: &Path, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let name = self.group.name_of(path.user);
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
            .id(id("way", path.user))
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
