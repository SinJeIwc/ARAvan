//! A new version of the program. It waits quietly in the bar until the person
//! wants to know.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, FontWeight, Global, SharedString, Window, div, relative};
use tokio::sync::mpsc::UnboundedSender;

use crate::board::{Ask, Sign, about, board, body, button, foot};
use crate::link::{Command, News, Step};
use crate::look::dp;
use crate::words::news as say;

const WIDE: f32 = 480.;

type Commands = UnboundedSender<Command>;

/// What a restart would cost right now.
#[derive(Clone, Copy, Default)]
pub struct Cost {
    pub call: bool,
    /// Something is written or still on its way.
    pub words: bool,
    /// The person has changed how they look and has not saved it.
    pub profile: bool,
}

/// What the bar says about it. The cost is asked for when it matters.
pub fn sign(
    news: &News,
    cost: impl Fn(&App) -> Cost + 'static,
    commands: &Commands,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let (label, icon): (SharedString, _) = match news.step {
        Step::ByHand | Step::Offered => (say::is_out(&news.version).into(), IconName::Download),
        Step::Coming(percent) => (say::is_coming(percent).into(), IconName::Download),
        Step::Ready => (say::RESTART.into(), IconName::RefreshCw),
        Step::Changing => (say::CHANGING.into(), IconName::RefreshCw),
    };
    let come = match news.step {
        Step::Coming(percent) => f32::from(percent) / 100.,
        _ => 1.,
    };
    let (told, commands) = (news.clone(), commands.clone());
    h_flex()
        .id("news")
        .test_support()
        .role(gpui_kit::Role::Button)
        .aria_label(label.clone())
        // Otherwise the person would drag the window.
        .occlude()
        .relative()
        .flex_none()
        .overflow_hidden()
        .h(dp(28.))
        .mr(dp(12.))
        .px(dp(12.))
        .gap(dp(7.))
        .rounded_full()
        .text_size(dp(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .map(|sign| match news.step {
            Step::Coming(_) | Step::Changing => {
                sign.bg(theme.popover).text_color(theme.popover_foreground)
            }
            _ => sign
                .bg(theme.primary)
                .hover(|sign| sign.bg(theme.primary_hover))
                .active(|sign| sign.bg(theme.primary_active))
                .text_color(theme.primary_foreground),
        })
        .when(matches!(news.step, Step::Coming(_)), |sign| {
            sign.child(
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .h(dp(3.))
                    .w(relative(come))
                    .bg(theme.primary),
            )
        })
        .child(Icon::from(icon).size(dp(14.)))
        .child(label)
        .when(news.step != Step::Changing, |sign| {
            sign.cursor_pointer()
                .on_click(move |_, window, cx| match told.step {
                    Step::Ready => restart(cost(cx), &commands, window, cx),
                    _ => tell(told.clone(), commands.clone(), window, cx),
                })
        })
        .into_any_element()
}

fn restart(cost: Cost, commands: &Commands, window: &mut Window, cx: &mut App) {
    let title = match cost {
        Cost { call: true, .. } => say::TEAR_THE_CALL,
        Cost { words: true, .. } | Cost { profile: true, .. } => say::RESTART_NOW,
        _ => {
            let _ = commands.send(Command::Restart);
            return;
        }
    };
    let why = [
        (cost.call, say::IN_A_CALL),
        (cost.words, say::UNSENT),
        (cost.profile, say::UNSAVED),
    ];
    let why = why.into_iter().filter_map(|(is, why)| is.then_some(why));
    let why: SharedString = why.chain([say::LATER]).collect::<Vec<_>>().join(" ").into();
    let ask = Ask {
        icon: IconName::RefreshCw,
        title: title.into(),
        about: why,
        yes: say::RESTART,
        no: Some(say::NOT_NOW),
        bad: false,
    };
    let commands = commands.clone();
    let then = move |_: &mut Window, _: &mut App| {
        let _ = commands.send(Command::Restart);
    };
    ask.ask(then, window, cx);
}

fn tell(news: News, commands: Commands, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let words = v_flex()
            .id("about-news")
            .gap(dp(6.))
            .line_height(dp(22.))
            .children(news.about.lines().filter_map(line));
        let act = |id: &'static str, label: &'static str, command: fn() -> Command| {
            let commands = commands.clone();
            button(id)
                .primary()
                .label(label)
                .on_click(move |_, window, cx| {
                    let _ = commands.send(command());
                    window.close_dialog(cx);
                })
        };
        let act = match news.step {
            Step::Offered => Some(act("fetch-news", say::FETCH, || Command::FetchNews)),
            Step::ByHand => Some(act("release-page", say::OPEN_THE_PAGE, || {
                Command::ReleasePage
            })),
            Step::Coming(_) | Step::Ready | Step::Changing => None,
        };
        let hint = match news.step {
            Step::ByHand => Some(say::BY_HAND),
            _ => None,
        };
        let not_now = button("not-now")
            .ghost()
            .label(if act.is_some() {
                say::NOT_NOW
            } else {
                say::CLOSE
            })
            .on_click(|_, window, cx| window.close_dialog(cx));
        let sign = Sign {
            icon: IconName::Download,
            name: Some(say::is_out(&news.version).into()),
            bad: false,
        };
        board(dialog, WIDE, sign, window, cx)
            .child(
                body()
                    .child(words)
                    .children(hint.map(|hint| about(hint, cx))),
            )
            .footer(foot().child(not_now).children(act))
    });
}

/// One line of the news. Its author has only lists and headings.
fn line(text: &str) -> Option<AnyElement> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let said = |text: &str| {
        div()
            .id(SharedString::from(text.to_string()))
            .test_support()
            .aria_label(text.to_string())
            .min_w_0()
            .child(text.to_string())
    };
    if let Some(item) = text.strip_prefix("- ") {
        let dot = div().flex_none().child("•");
        return Some(
            h_flex()
                .items_start()
                .gap(dp(10.))
                .child(dot)
                .child(said(item).flex_1())
                .into_any_element(),
        );
    }
    let heading = text.trim_start_matches('#').trim_start();
    Some(match heading.len() == text.len() {
        true => said(text).into_any_element(),
        false => said(heading)
            .pt(dp(8.))
            .font_weight(FontWeight::SEMIBOLD)
            .into_any_element(),
    })
}

/// Of this program, as it calls itself.
pub struct Version(pub SharedString);

impl Global for Version {}
