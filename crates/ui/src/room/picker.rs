//! What to show to the friends, and how.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, Role, WeakEntity, Window, div, px};

use super::RoomView;
use crate::controls::{Choice, toggle};
use crate::link::{Command, Exhibit};
use crate::look::{dp, gives_way};
use crate::options::parts::note;
use crate::words::screen as say;

const LINES: [u32; 4] = [720, 1080, 1440, 2160];

/// How the screen is to be shown. Stays the same for the next time.
#[derive(Clone, Copy, PartialEq)]
pub struct Manner {
    sharp: bool,
    lines: u32,
    sound: bool,
}

impl Default for Manner {
    fn default() -> Manner {
        Manner {
            sharp: false,
            lines: 1440,
            sound: true,
        }
    }
}

pub struct Picker {
    room: WeakEntity<RoomView>,
    /// `None` until the program has looked around.
    found: Option<Vec<Exhibit>>,
    chosen: usize,
    manner: Manner,
}

impl Picker {
    pub fn new(room: WeakEntity<RoomView>, manner: Manner) -> Picker {
        Picker {
            room,
            found: None,
            chosen: 0,
            manner,
        }
    }

    pub fn hear(&mut self, found: Vec<Exhibit>, cx: &mut Context<Self>) {
        self.found = Some(found);
        self.chosen = 0;
        cx.notify();
    }

    fn change(&mut self, change: impl FnOnce(&mut Manner), cx: &mut Context<Self>) {
        change(&mut self.manner);
        cx.notify();
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = &self.found else { return };
        let manner = self.manner;
        let order = Command::ShowScreen {
            which: (!found.is_empty()).then_some(self.chosen),
            sharp: manner.sharp,
            lines: manner.lines,
            sound: manner.sound,
        };
        let _ = self.room.update(cx, |room, _| {
            room.manner = manner;
            room.send(order);
        });
        window.close_dialog(cx);
    }

    fn list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        // The rest of the dialog has to fit in as well.
        let free = window.viewport_size().height / (window.rem_size() / 15.) - 440.;
        let place = v_flex().id("exhibits").w_full();
        let place = place.h(dp(free.clamp(110., 268.)));
        let Some(found) = &self.found else {
            let looking = place
                .items_center()
                .justify_center()
                .gap(dp(12.))
                .text_color(cx.theme().muted_foreground);
            let words = div().id("looking").test_support();
            let words = words.aria_label(say::LOOKING).child(say::LOOKING);
            return looking
                .child(Spinner::new())
                .child(words)
                .into_any_element();
        };
        if found.is_empty() {
            let asks = div().id("system-asks").test_support();
            let asks = asks.aria_label(say::SYSTEM_ASKS);
            return asks.child(note(say::SYSTEM_ASKS, cx)).into_any_element();
        }
        let rows = found.iter().enumerate();
        let rows: Vec<_> = rows.map(|(n, it)| self.row(n, it, cx)).collect();
        let place = place.role(Role::ListBox).gap(dp(4.));
        place.overflow_y_scroll().children(rows).into_any_element()
    }

    fn row(&self, n: usize, exhibit: &Exhibit, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let is_chosen = self.chosen == n;
        let (width, height) = exhibit.pixels;
        let size = format!("{width} × {height}");
        let title = exhibit.title.clone();
        let label = match &exhibit.app {
            Some(app) => format!("{title}, {app}, {size}"),
            None => format!("{title}, {size}"),
        };
        let icon = match exhibit.is_window {
            true => IconName::AppWindow,
            false => IconName::Monitor,
        };
        let (paint, ink) = match is_chosen {
            true => (theme.primary, theme.primary_foreground),
            false => (theme.muted, theme.muted_foreground),
        };
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(title),
            )
            .children(exhibit.app.clone().map(|app| {
                div()
                    .truncate()
                    .text_size(dp(13.))
                    .text_color(theme.muted_foreground)
                    .child(app)
            }));
        let icon = h_flex()
            .flex_none()
            .size(dp(36.))
            .justify_center()
            .rounded(theme.radius)
            .bg(paint)
            .text_color(ink)
            .child(Icon::from(icon).size(dp(18.)));
        let size = div()
            .flex_none()
            .text_size(dp(13.))
            .text_color(theme.muted_foreground)
            .child(size);
        h_flex()
            .id(("exhibit", n))
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(label)
            .aria_selected(is_chosen)
            .tab_index(0)
            .flex_none()
            .h(dp(54.))
            .px(dp(9.))
            .gap(dp(12.))
            .rounded(theme.radius)
            .border_2()
            .border_color(theme.primary.opacity(if is_chosen { 1. } else { 0. }))
            .cursor_pointer()
            .hover(|row| row.bg(theme.accent.opacity(0.6)))
            .focus_visible(|row| row.border_color(theme.ring))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.chosen = n;
                cx.notify();
            }))
            .child(icon)
            .child(words)
            .child(size)
            .into_any_element()
    }

    fn settings(&self, window: &mut Window, cx: &mut Context<Self>) -> [AnyElement; 4] {
        let manner = self.manner;
        let this = cx.weak_entity();
        let look = Choice::new(
            "sharp",
            say::MANNER,
            manner.sharp,
            [false, true],
            |sharp| if sharp { say::SHARP } else { say::SMOOTH },
            move |sharp, _, cx| {
                let _ = this.update(cx, |this, cx| this.change(|it| it.sharp = sharp, cx));
            },
        );
        let this = cx.weak_entity();
        let lines = Choice::new(
            "lines",
            say::SIZE,
            manner.lines,
            LINES,
            say::lines,
            move |lines, _, cx| {
                let _ = this.update(cx, |this, cx| this.change(|it| it.lines = lines, cx));
            },
        );
        let this = cx.weak_entity();
        let sound = move |sound, _: &mut Window, cx: &mut gpui_kit::App| {
            let _ = this.update(cx, |this, cx| this.change(|it| it.sound = sound, cx));
        };
        let about = match manner.sharp {
            true => say::SHARP_ABOUT,
            false => say::SMOOTH_ABOUT,
        };
        [
            look.segments(window, cx),
            note(about, cx),
            lines.segments(window, cx),
            toggle(
                "with-sound",
                say::SOUND,
                None,
                manner.sound,
                Some(sound),
                cx,
            ),
        ]
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list(window, cx);
        let settings = self.settings(window, cx);
        v_flex()
            .pt(dp(4.))
            .gap(dp(10.))
            .child(list)
            .children(settings)
            .child(
                Button::new("show")
                    .active(gives_way)
                    .primary()
                    .disabled(self.found.is_none())
                    .icon(IconName::ScreenShare)
                    .label(say::SHOW_IT)
                    .h(dp(46.))
                    .w_full()
                    .on_click(cx.listener(|this, _, window, cx| this.show(window, cx))),
            )
    }
}

impl RoomView {
    pub(super) fn choose_a_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send(Command::Screens);
        let this = cx.weak_entity();
        let picker = cx.new(|_| Picker::new(this.clone(), self.manner));
        self.picker = Some(picker.clone());
        window.open_dialog(cx, move |dialog, _, _| {
            let this = this.clone();
            dialog
                .title(say::SHOW)
                .w(px(520.))
                .p(dp(24.))
                .on_close(move |_, _, cx| {
                    let _ = this.update(cx, |this, _| this.picker = None);
                })
                .child(picker.clone())
        });
    }
}
