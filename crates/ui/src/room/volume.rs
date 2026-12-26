//! How loud a friend is played here. Nobody else knows about it.

use aravan_protocol::{DeviceId, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Anchor, Context, Entity, FontWeight, Subscription, div};

use super::RoomView;
use crate::link::{Command, Seat};
use crate::look::{self, dp, gives_way};
use crate::words::room as say;

/// In percent.
const LOUDEST: f32 = 200.;
const STEP: f32 = 5.;

/// What is being turned right now.
pub struct Knob {
    device: DeviceId,
    slider: Entity<SliderState>,
    _watching: Subscription,
}

impl RoomView {
    fn volume_of(&self, friend: UserId) -> f32 {
        self.volumes.get(&friend).copied().unwrap_or(1.)
    }

    fn take_the_knob(&mut self, seat: &Seat, cx: &mut Context<Self>) {
        let friend = seat.user;
        let now = self.volume_of(friend) * 100.;
        let slider = cx.new(|_| {
            let slider = SliderState::new().min(0.).max(LOUDEST).step(STEP);
            slider.default_value(now)
        });
        let watching = cx.subscribe(&slider, move |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(value) = event {
                this.turn(friend, value.end(), cx);
            }
        });
        self.knob = Some(Knob {
            device: seat.device,
            slider,
            _watching: watching,
        });
        cx.notify();
    }

    fn turn(&mut self, friend: UserId, percent: f32, cx: &mut Context<Self>) {
        let volume = (percent / STEP).round() * STEP / 100.;
        if volume != self.volume_of(friend) {
            self.volumes.insert(friend, volume);
            self.send(Command::Volume { friend, volume });
            cx.notify();
        }
    }

    /// Seen when the mouse is over the tile, or when it is not as usual.
    pub(super) fn volume(&self, seat: &Seat, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let device = seat.device;
        let volume = self.volume_of(seat.user);
        let knob = self.knob.as_ref().filter(|knob| knob.device == device);
        let open = knob.is_some();
        let label = say::volume(volume);
        let icon = match volume == 0. {
            true => IconName::VolumeX,
            false => IconName::Volume2,
        };
        let air = look::air(cx);
        let button = Button::new(super::id("volume", &device.0))
            .active(gives_way)
            .custom(air.button(cx).foreground(air.text))
            .icon(icon)
            .accessibility_label(label.clone())
            .tooltip(label.clone())
            .size(dp(32.));
        let slider = knob.map(|knob| knob.slider.clone());
        let name = self.name_of(seat.user);
        let this = cx.weak_entity();
        let seat = seat.clone();
        let popover = Popover::new(super::id("volume-of", &device.0))
            .anchor(Anchor::TopRight)
            .open(open)
            .on_open_change(move |open, _, cx| {
                let _ = this.update(cx, |this, cx| match open {
                    true => this.take_the_knob(&seat, cx),
                    false => {
                        this.knob = None;
                        cx.notify();
                    }
                });
            })
            .trigger(button)
            .content(move |_, _, cx| {
                let (paint, muted) = (cx.theme().primary, cx.theme().muted_foreground);
                let slider = slider.as_ref().map(|slider| {
                    Slider::new(slider)
                        .accessibility_label(say::VOLUME)
                        .w_full()
                        .bg(paint)
                        .text_color(paint)
                });
                let line = h_flex()
                    .justify_between()
                    .gap(dp(12.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(muted)
                            .child(say::percent(volume)),
                    );
                v_flex()
                    .w(dp(220.))
                    .p(dp(4.))
                    .gap(dp(12.))
                    .text_color(cx.theme().popover_foreground)
                    .child(line)
                    .children(slider)
            });
        div()
            .when(!open && volume == 1., |button| {
                button
                    .opacity(0.)
                    .group_hover("tile", |button| button.opacity(1.))
            })
            .child(popover)
    }
}
