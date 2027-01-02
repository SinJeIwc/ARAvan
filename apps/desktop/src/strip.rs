//! Dressing the strip over a game.
//!
//! The window crate opens the strip and draws the camels on it, but it knows
//! of no system and cannot ask this one for anything. Here is what Windows
//! has to be asked: let clicks through to the game, stay over everything,
//! and keep out of screen capture, so that a person showing their screen
//! does not show the strip to the very friends who are on it.
//!
//! The window is found by its name. That is the whole reason the strip has
//! one: a name is the only handle on a window that a safe library gives, and
//! nothing here is worth a line of `unsafe`.

use std::time::Duration;

use aravan_ui::{Dress, STRIP_TITLE};
use gpui_kit::App;

/// The system learns about a new window a moment after it is opened, and how
/// long a moment is nobody says. So we try again for about two seconds and
/// then let it be: an undressed strip is still a strip, it simply takes
/// clicks the game should have had.
const AGAIN: Duration = Duration::from_millis(250);
const TRIES: usize = 8;

/// Left for the window crate at the start of the program.
pub fn dresser(cx: &mut App) {
    cx.set_global(Dress(dress));
}

fn dress(cx: &mut App) {
    cx.spawn(async move |cx| {
        for _ in 0..TRIES {
            if put_on() {
                return;
            }
            cx.background_executor().timer(AGAIN).await;
        }
    })
    .detach();
}

/// Whether the strip is dressed. On every system but Windows there is
/// nothing to put on, and saying so at once ends the waiting.
#[cfg(not(windows))]
fn put_on() -> bool {
    true
}

#[cfg(windows)]
fn put_on() -> bool {
    use winsafe::{COLORREF, HWND, HwndPlace, POINT, SIZE, co};

    let Ok(Some(strip)) = HWND::FindWindow(None, Some(STRIP_TITLE)) else {
        return false;
    };
    // A window of the same name in another program is none of our business.
    let (_, whose) = strip.GetWindowThreadProcessId();
    if whose != std::process::id() {
        return false;
    }
    // The styles are written whole, so what is already there has to stay.
    // LAYERED and TRANSPARENT together are what lets a click through;
    // NOACTIVATE keeps the game in front, and TOOLWINDOW keeps the strip out
    // of the list of windows a person switches between.
    let styles = strip.style_ex()
        | co::WS_EX::LAYERED
        | co::WS_EX::TRANSPARENT
        | co::WS_EX::NOACTIVATE
        | co::WS_EX::TOOLWINDOW;
    strip.set_style_ex(styles);
    // Without this a layered window is simply not shown.
    let seen = COLORREF::from_rgb(0, 0, 0);
    if strip
        .SetLayeredWindowAttributes(seen, 255, co::LWA::ALPHA)
        .is_err()
    {
        return false;
    }
    let over = strip.SetWindowPos(
        HwndPlace::Place(co::HWND_PLACE::TOPMOST),
        POINT::default(),
        SIZE::default(),
        co::SWP::NOMOVE | co::SWP::NOSIZE | co::SWP::NOACTIVATE,
    );
    // Not every system lets a window out of screen capture, and the older
    // ones refuse. The strip is still worth having: it only means that a
    // friend watching our screen sees it too.
    let _ = strip.SetWindowDisplayAffinity(co::WDA::EXCLUDEFROMCAPTURE);
    over.is_ok()
}
