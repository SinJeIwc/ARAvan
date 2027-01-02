//! What to show to the friends, and how.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, FontWeight, Role, WeakEntity, Window, div};

use super::RoomView;
use crate::board::{Board, Sign, board, body, button, foot, show};
use crate::controls::{Choice, toggle};
use crate::link::{Command, Exhibit, SoundChange};
use crate::look::dp;
use crate::options::parts::note;
use crate::words::screen as say;

const LINES: [u32; 4] = [720, 1080, 1440, 2160];
/// Pictures in a second.
pub const FPS: [u32; 3] = [30, 60, 120];
const WIDE: f32 = 520.;
/// How much the dialog takes without the list, in points.
const REST: f32 = 608.;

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
    /// Which row the person pressed, `None` while they have pressed none.
    /// Then the button means a screen, whatever stands in the list: a camera
    /// is shown because somebody chose it, never because it was first.
    chosen: Option<usize>,
    manner: Manner,
    /// Kept by the program, because the settings show it too.
    fps: u32,
    /// The cameras of this computer, which stand at the top of the same list.
    /// To everybody watching a face and a desktop are the same thing --
    /// pictures -- so they are chosen in the same place.
    cameras: Option<Vec<Exhibit>>,
}

impl Picker {
    pub fn new(room: WeakEntity<RoomView>, manner: Manner, fps: u32) -> Picker {
        Picker {
            room,
            found: None,
            chosen: None,
            manner,
            fps,
            cameras: None,
        }
    }

    /// Everything that can be shown, the cameras first. `None` while the
    /// program is still looking. The cameras are not waited for: if that
    /// answer is slow or never comes, a screen can still be shown.
    /// The screens come first, and not only because the button asks about a
    /// screen. The first row is the chosen one until the person says
    /// otherwise, and a camera standing there would put a face into the room
    /// of anybody who pressed "show" without looking.
    fn all(&self) -> Option<Vec<(bool, &Exhibit)>> {
        let screens = self.found.as_ref()?.iter().map(|one| (false, one));
        let cameras = self.cameras.iter().flatten().map(|one| (true, one));
        Some(screens.chain(cameras).collect())
    }

    pub fn hear(&mut self, found: Vec<Exhibit>, cx: &mut Context<Self>) {
        self.found = Some(found);
        self.chosen = None;
        cx.notify();
    }

    pub fn hear_cameras(&mut self, cameras: Vec<Exhibit>, cx: &mut Context<Self>) {
        self.cameras = Some(cameras);
        self.chosen = None;
        cx.notify();
    }

    fn change(&mut self, change: impl FnOnce(&mut Manner), cx: &mut Context<Self>) {
        change(&mut self.manner);
        cx.notify();
    }

    /// Which row the button means. Nothing pressed: the first screen, and
    /// nothing at all where there are no screens. A system that hands out
    /// the screen itself (the portal in Wayland) sends an empty list, and
    /// there the button must still mean a screen -- not the camera that
    /// would otherwise be the only row in sight.
    fn picked(&self) -> Option<usize> {
        let screens = self.found.as_ref().map_or(0, Vec::len);
        self.chosen.or_else(|| (screens > 0).then_some(0))
    }

    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(all) = self.all() else { return };
        let (manner, fps) = (self.manner, self.fps);
        // A camera is its own kind of source, and its number counts from the
        // first camera, which stands after all the screens.
        let screens = self.found.as_ref().map_or(0, Vec::len);
        let picked = self.picked();
        if let Some((true, _)) = picked.and_then(|n| all.get(n)) {
            let order = Command::ShowCamera {
                which: picked.unwrap_or(screens) - screens,
                lines: manner.lines,
                fps,
            };
            let _ = self.room.update(cx, |room, _| room.send(order));
            return window.close_dialog(cx);
        }
        let order = Command::ShowScreen {
            which: picked.filter(|_| screens > 0),
            sharp: manner.sharp,
            lines: manner.lines,
            fps,
            sound: manner.sound,
        };
        let _ = self.room.update(cx, |room, _| {
            room.manner = manner;
            if room.fps != fps {
                room.fps = fps;
                room.send(Command::Sound(SoundChange::Fps(fps)));
            }
            room.send(order);
        });
        window.close_dialog(cx);
    }

    fn list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let free = window.viewport_size().height / (window.rem_size() / 15.) - REST;
        let place = v_flex().id("exhibits").w_full();
        let place = place.h(dp(free.clamp(110., 268.)));
        let Some(found) = self.all() else {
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
        let rows = found.into_iter().enumerate();
        let rows: Vec<_> = rows
            .map(|(n, (is_camera, it))| self.row(n, is_camera, it, cx))
            .collect();
        let place = place.role(Role::ListBox).gap(dp(4.));
        place.overflow_y_scroll().children(rows).into_any_element()
    }

    fn row(
        &self,
        n: usize,
        is_camera: bool,
        exhibit: &Exhibit,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let is_chosen = self.picked() == Some(n);
        let (width, height) = exhibit.pixels;
        let size = format!("{width} × {height}");
        let title = exhibit.title.clone();
        // A camera says nothing about its size until it is open, so its name
        // and the word for what it is are all there is to go by.
        let label = match (is_camera, &exhibit.app) {
            (true, _) => format!("{title}, {}", say::CAMERA),
            (false, Some(app)) => format!("{title}, {app}, {size}"),
            (false, None) => format!("{title}, {size}"),
        };
        let icon = match (is_camera, exhibit.is_window) {
            (true, _) => IconName::Camera,
            (false, true) => IconName::AppWindow,
            (false, false) => IconName::Monitor,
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
        // Nothing is known about a camera's size until it is open, and a
        // bare "0 × 0" would only look like a fault.
        let size = match is_camera {
            true => say::CAMERA.to_owned(),
            false => size,
        };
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
                this.chosen = Some(n);
                cx.notify();
            }))
            .child(icon)
            .child(words)
            .child(size)
            .into_any_element()
    }

    fn settings(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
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
        let fps = Choice::new(
            "fps",
            say::FPS,
            self.fps,
            FPS,
            say::fps,
            move |fps, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.fps = fps;
                    cx.notify();
                });
            },
        );
        // Letters stay sharp with fewer pictures than any of these.
        let fps = (!manner.sharp).then(|| fps.segments(window, cx));
        let this = cx.weak_entity();
        let sound = move |sound, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.change(|it| it.sound = sound, cx));
        };
        let about = match manner.sharp {
            true => say::SHARP_ABOUT,
            false => say::SMOOTH_ABOUT,
        };
        let mut all = vec![
            look.segments(window, cx),
            note(about, cx),
            lines.segments(window, cx),
        ];
        all.extend(fps);
        all.push(toggle(
            "with-sound",
            say::SOUND,
            None,
            manner.sound,
            Some(sound),
            cx,
        ));
        all
    }
}

impl Board for Picker {
    fn board(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let list = self.list(window, cx);
        let settings = self.settings(window, cx);
        let sign = Sign {
            icon: IconName::ScreenShare,
            name: Some(say::SHOW.into()),
            bad: false,
        };
        let show = button("show")
            .primary()
            .flex_1()
            .disabled(self.all().is_none())
            .icon(IconName::ScreenShare)
            .label(say::SHOW_IT)
            .on_click(cx.listener(|this, _, window, cx| this.show(window, cx)));
        board(dialog, WIDE, sign, window, cx)
            .child(body().gap(dp(10.)).child(list).children(settings))
            .footer(foot().child(show))
    }
}

impl RoomView {
    pub(super) fn choose_a_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send(Command::Screens);
        self.send(Command::Cameras);
        let this = cx.weak_entity();
        let picker = cx.new(|_| Picker::new(this.clone(), self.manner, self.fps));
        self.picker = Some(picker.clone());
        let gone = move |cx: &mut App| {
            let _ = this.update(cx, |this, _| this.picker = None);
        };
        show(picker, gone, window, cx);
    }
}
