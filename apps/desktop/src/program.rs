//! Everything that lives on the main thread: the window, the tray and notices.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use aravan_protocol::ChannelId;
use aravan_ui::look::Taste;
use aravan_ui::{AppWindow, look, window_options, words};
use aravan_updates::home;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Global, QuitMode, SharedString, SystemNotification,
    TaskExt as _, WindowBounds, WindowId,
};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;

use crate::args;
use crate::engine::{Air, Engine, Errand, Notice};
use crate::notices::{Gather, say};
use crate::single::Call;
use crate::tray::{Tray, Wish};

/// How long notices gather before they are shown.
const GATHER: Duration = Duration::from_secs(1);
/// The notice about the screen that is still shown.
const SCREEN: &str = "screen";

pub struct Start {
    pub taste: Taste,
    pub engine: Engine,
    pub notices: UnboundedReceiver<Notice>,
    pub errands: UnboundedReceiver<Errand>,
    pub on_air: watch::Receiver<Air>,
    /// What others say at the door.
    pub calls: Option<UnboundedReceiver<Call>>,
    pub background: bool,
}

struct Program {
    /// Empty when the program is about to end.
    engine: Option<Engine>,
    window: Option<AnyWindowHandle>,
    /// Where the window was before it was closed.
    place: Option<WindowBounds>,
    /// The notices on the screen and the channels they are about.
    shown: HashMap<SharedString, ChannelId>,
    tray: Option<Tray>,
    /// What the friends hear and see.
    air: Air,
    /// The next version of the program, to be started when this one has ended.
    next: Option<PathBuf>,
}

impl Global for Program {}

/// Returns when the program has ended.
pub fn run(start: Start) {
    let app = gpui_kit::application().with_assets(look::Icons);
    app.on_reopen(open);
    app.run(move |cx| {
        cx.set_app_identity("ARAvan.Desktop", "ARAvan");
        crate::strip::dresser(cx);
        look::init(cx);
        look::change(cx, |taste| *taste = start.taste);
        let (tray, wishes) = Tray::new(look::taste(cx).logo).ok().unzip();
        // Without the icon nobody would know that the program is still here.
        cx.set_quit_mode(match tray {
            Some(_) => QuitMode::Explicit,
            None => QuitMode::LastWindowClosed,
        });
        let hidden = start.background && tray.is_some();
        if tray.is_some() {
            cx.on_window_closed(remind_of_the_screen).detach();
        }
        cx.set_global(Program {
            engine: Some(start.engine),
            window: None,
            place: None,
            shown: HashMap::new(),
            tray,
            air: Air::default(),
            next: None,
        });

        cx.on_app_quit(|cx| {
            let program = cx.global_mut::<Program>();
            let (engine, next) = (program.engine.take(), program.next.take());
            if let Some(engine) = engine {
                engine.stop();
            }
            // It waits until nothing is left of this one.
            if let Some(next) = next
                && let Err(e) = home::start(&next, &args::next_start(true))
            {
                tracing::error!("the next version does not start: {e}");
            }
            async {}
        })
        .detach();
        cx.on_system_notification_response(|response, cx| {
            let program = cx.global::<Program>();
            if let (Some(channel), Some(engine)) =
                (program.shown.get(&response.tag), &program.engine)
            {
                engine.show(*channel);
            }
            open(cx);
        });
        look::watch(cx, |cx| {
            let logo = look::taste(cx).logo;
            if let Some(tray) = &mut cx.global_mut::<Program>().tray {
                tray.wear(logo);
            }
        })
        .detach();
        if let Some(wishes) = wishes {
            follow(wishes, cx);
        }
        if let Some(calls) = start.calls {
            answer(calls, cx);
        }
        tell(start.notices, cx);
        run_errands(start.errands, cx);
        follow_the_air(start.on_air, cx);
        if !hidden {
            open(cx);
        }
    });
}

fn follow(mut wishes: UnboundedReceiver<Wish>, cx: &App) {
    cx.spawn(async move |cx| {
        while let Some(wish) = wishes.recv().await {
            cx.update(|cx| match wish {
                Wish::Open => open(cx),
                Wish::Quit => quit(cx),
            });
        }
    })
    .detach();
}

fn answer(mut calls: UnboundedReceiver<Call>, cx: &App) {
    cx.spawn(async move |cx| {
        while let Some(call) = calls.recv().await {
            cx.update(|cx| match call {
                Call::Show => open(cx),
                Call::Leave => quit(cx),
            });
        }
    })
    .detach();
}

fn tell(mut notices: UnboundedReceiver<Notice>, cx: &App) {
    cx.spawn(async move |cx| {
        let mut gather = Gather::default();
        while let Some(first) = notices.recv().await {
            gather.add(first);
            cx.background_executor().timer(GATHER).await;
            while let Ok(notice) = notices.try_recv() {
                gather.add(notice);
            }
            cx.update(|cx| {
                for notice in gather.take() {
                    show(&notice, cx);
                }
            });
        }
    })
    .detach();
}

fn follow_the_air(mut on_air: watch::Receiver<Air>, cx: &App) {
    cx.spawn(async move |cx| {
        while on_air.changed().await.is_ok() {
            let air = *on_air.borrow_and_update();
            cx.update(|cx| {
                let program = cx.global_mut::<Program>();
                program.air = air;
                if let Some(tray) = &program.tray {
                    tray.tell(air);
                }
                if !air.shows {
                    cx.dismiss_system_notification(SCREEN).detach();
                }
            });
        }
    })
    .detach();
}

// Closing the window to play is fine, forgetting about the friends is not.
fn remind_of_the_screen(cx: &mut App, closed: WindowId) {
    let program = cx.global::<Program>();
    let is_ours = program.window.is_some_and(|w| w.window_id() == closed);
    if is_ours && program.air.shows {
        cx.show_system_notification(SystemNotification {
            tag: SCREEN.into(),
            title: words::tray::STILL_SHOWS.into(),
            body: words::tray::HOW_TO_STOP.into(),
            actions: vec![],
        });
    }
}

/// Only what the person has just asked for in the window comes here.
fn run_errands(mut errands: UnboundedReceiver<Errand>, cx: &App) {
    cx.spawn(async move |cx| {
        while let Some(errand) = errands.recv().await {
            cx.update(|cx| match errand {
                Errand::Show(path) => cx.reveal_path(&path),
                Errand::Open(path) => cx.open_with_system(&path),
                Errand::Browse(page) => cx.open_url(&page),
                Errand::Restart(place) => {
                    cx.global_mut::<Program>().next = Some(place);
                    quit(cx);
                }
            });
        }
    })
    .detach();
}

fn show(notice: &Notice, cx: &mut App) {
    let (title, body) = say(notice);
    // The next notice about the same channel takes the place of this one.
    let tag: SharedString = format!("{:x}", u128_of(&notice.channel)).into();
    cx.global_mut::<Program>()
        .shown
        .insert(tag.clone(), notice.channel);
    cx.show_system_notification(SystemNotification {
        tag,
        title,
        body,
        actions: vec![],
    });
}

/// Windows allows a tag to have no more than 64 letters.
fn u128_of(channel: &ChannelId) -> u128 {
    let mut half = [0; 16];
    half.copy_from_slice(&channel.0.0[..16]);
    u128::from_be_bytes(half)
}

fn open(cx: &mut App) {
    let program = cx.global_mut::<Program>();
    // Whoever has come to the window needs no notices.
    let seen: Vec<_> = program.shown.drain().map(|(tag, _)| tag).collect();
    let (window, place) = (program.window, program.place);
    cx.dismiss_system_notification(SCREEN).detach();
    for tag in seen {
        cx.dismiss_system_notification(&tag).detach();
    }
    let there = window.and_then(|window| {
        let front = window.update(cx, |_, window, _| window.activate_window());
        front.ok()
    });
    let engine = cx.global::<Program>().engine.as_ref();
    let Some(link) = engine.filter(|_| there.is_none()).map(Engine::attach) else {
        return;
    };
    let mut options = window_options(cx);
    if let Some(place) = place {
        options.window_bounds = Some(place);
    }
    gpui_kit::open_window(options, cx, |window, cx| {
        cx.global_mut::<Program>().window = Some(window.window_handle());
        window.activate_window();
        cx.new(|cx| {
            cx.observe_window_bounds(window, |_, window, cx| {
                cx.global_mut::<Program>().place = Some(window.window_bounds());
            })
            .detach();
            cx.observe_window_activation(window, |_, window, cx| {
                if let Some(engine) = &cx.global::<Program>().engine {
                    engine.set_in_front(window.is_window_active());
                }
            })
            .detach();
            AppWindow::new(link, window, cx)
        })
    })
    .detach_and_log_err(cx);
}

fn quit(cx: &mut App) {
    // With the program ends the screen, too.
    cx.global_mut::<Program>().air = Air::default();
    // Closing the history takes a moment, and the window would hang.
    if let Some(window) = cx.global::<Program>().window {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
    cx.quit();
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Empty, TestAppContext};

    use super::*;

    const SHOWS: Air = Air {
        in_a_room: true,
        shows: true,
    };

    /// Closes the window and returns what is said about it.
    fn closed(cx: &mut TestAppContext, air: Air, close: fn(&mut App)) -> Vec<SharedString> {
        let window = cx.add_window(|_, _| Empty).into();
        cx.update(|cx| {
            cx.set_app_identity("ARAvan.Desktop", "ARAvan");
            cx.set_global(Program {
                engine: None,
                window: Some(window),
                place: None,
                shown: HashMap::new(),
                tray: None,
                air,
                next: None,
            });
            cx.on_window_closed(remind_of_the_screen).detach();
            close(cx);
        });
        cx.run_until_parked();
        let notices = cx.delivered_system_notifications().into_iter();
        notices.map(|notice| notice.title).collect()
    }

    fn close(cx: &mut App) {
        let window = cx.global::<Program>().window.unwrap();
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }

    #[gpui_kit::test]
    fn closed_window_reminds_of_the_screen(cx: &mut TestAppContext) {
        assert_eq!(closed(cx, SHOWS, close), [words::tray::STILL_SHOWS]);
        // The friends do not see it any more.
        let (air, on_air) = watch::channel(SHOWS);
        cx.update(|cx| follow_the_air(on_air, cx));
        air.send_replace(Air::default());
        cx.run_until_parked();
        assert!(cx.delivered_system_notifications().is_empty());
    }

    #[gpui_kit::test]
    fn there_is_nothing_to_remind_of(cx: &mut TestAppContext) {
        let talks = Air {
            shows: false,
            ..SHOWS
        };
        assert!(closed(cx, talks, close).is_empty());
    }

    #[gpui_kit::test]
    fn end_of_the_program_is_the_end_of_the_screen(cx: &mut TestAppContext) {
        assert!(closed(cx, SHOWS, quit).is_empty());
    }
}
