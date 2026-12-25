//! Everything that lives on the main thread: the window, the tray and notices.

use std::collections::HashMap;
use std::time::Duration;

use aravan_protocol::ChannelId;
use aravan_ui::look::Taste;
use aravan_ui::{AppWindow, look, window_options};
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, BorrowAppContext as _, Global, QuitMode, SharedString,
    SystemNotification, TaskExt as _, WindowBounds,
};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::engine::{Engine, Errand, Notice};
use crate::notices::{Gather, say};
use crate::tray::{Tray, Wish};

/// How long notices gather before they are shown.
const GATHER: Duration = Duration::from_secs(1);

pub struct Start {
    pub taste: Taste,
    pub engine: Engine,
    pub notices: UnboundedReceiver<Notice>,
    pub errands: UnboundedReceiver<Errand>,
    /// Somebody has started the program once more.
    pub calls: Option<UnboundedReceiver<()>>,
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
    _tray: Option<Tray>,
}

impl Global for Program {}

/// Returns when the program has ended.
pub fn run(start: Start) {
    let app = gpui_kit::application().with_assets(look::Icons);
    app.on_reopen(open);
    app.run(move |cx| {
        cx.set_app_identity("ARAvan.Desktop", "ARAvan");
        look::init(cx);
        look::change(cx, |taste| *taste = start.taste);
        let (tray, wishes) = Tray::new().ok().unzip();
        // Without the icon nobody would know that the program is still here.
        cx.set_quit_mode(match tray {
            Some(_) => QuitMode::Explicit,
            None => QuitMode::LastWindowClosed,
        });
        let hidden = start.background && tray.is_some();
        cx.set_global(Program {
            engine: Some(start.engine),
            window: None,
            place: None,
            shown: HashMap::new(),
            _tray: tray,
        });

        cx.on_app_quit(|cx| {
            let engine = cx.update_global::<Program, _>(|program, _| program.engine.take());
            if let Some(engine) = engine {
                engine.stop();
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
        if let Some(wishes) = wishes {
            follow(wishes, cx);
        }
        if let Some(calls) = start.calls {
            answer(calls, cx);
        }
        tell(start.notices, cx);
        run_errands(start.errands, cx);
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

fn answer(mut calls: UnboundedReceiver<()>, cx: &App) {
    cx.spawn(async move |cx| {
        while let Some(()) = calls.recv().await {
            cx.update(open);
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

/// Only what the person has just asked for in the window comes here.
fn run_errands(mut errands: UnboundedReceiver<Errand>, cx: &App) {
    cx.spawn(async move |cx| {
        while let Some(errand) = errands.recv().await {
            cx.update(|cx| match errand {
                Errand::Show(path) => cx.reveal_path(&path),
                Errand::Open(path) => cx.open_with_system(&path),
                Errand::Browse(page) => cx.open_url(&page),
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
            AppWindow::new(link, window, cx)
        })
    })
    .detach_and_log_err(cx);
}

fn quit(cx: &mut App) {
    // Closing the history takes a moment, and the window would hang.
    if let Some(window) = cx.global::<Program>().window {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
    cx.quit();
}
