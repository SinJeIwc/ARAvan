//! Looks that are put on with one press.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Window, div, px, relative, transparent_black};

use super::LookPage;
use crate::board::{Answer, Ask, Kind, Naming};
use crate::controls::Choice;
use crate::link::Command;
use crate::look::{
    self, Set, Swatch, Talk, Taste, add_set, dp, gives_way, own_sets, ready_sets, swatch,
};
use crate::scene::{Hour, Place, Scene, Vista};
use crate::words::look as say;

impl LookPage {
    pub(super) fn sets(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let ready = ready_sets();
        let first = ready.len();
        let sets: Vec<Set> = ready.into_iter().chain(own_sets(cx).to_vec()).collect();
        let now = look::taste(cx);
        let worn = sets.iter().rposition(|set| with(&set.taste, now) == *now);
        let cards: Vec<_> = sets
            .iter()
            .enumerate()
            .map(|(number, set)| {
                let own = number.checked_sub(first);
                (card(&set.taste, cx), own.map(|own| cross(own, set, cx)))
            })
            .collect();
        let this = cx.weak_entity();
        let names = sets.clone();
        let choice = Choice::new(
            "set",
            say::SETS,
            worn,
            (0..sets.len()).map(Some),
            move |set| names[set.unwrap_or(0)].name.clone(),
            move |set, window, cx| {
                let set = set.and_then(|set| sets.get(set));
                if let Some(set) = set {
                    let _ = this.update(cx, |page, cx| page.put_on(&set.taste, window, cx));
                }
            },
        );
        let keep = Button::new("keep-set")
            .active(gives_way)
            .icon(IconName::Plus)
            .label(say::KEEP_SET)
            .h(dp(40.))
            .on_click(cx.listener(|_, _, window, cx| ask_to_keep(window, cx)));
        v_flex()
            .pt(dp(22.))
            .gap(dp(12.))
            .child(choice.cards(cards, window, cx))
            .child(h_flex().child(keep))
            .into_any_element()
    }

    pub(super) fn put_on(&mut self, new: &Taste, window: &mut Window, cx: &mut Context<Self>) {
        self.preparing = None;
        look::change(cx, |taste| *taste = with(new, taste));
        self.follow(window, cx);
    }
}

fn with(new: &Taste, old: &Taste) -> Taste {
    Taste {
        // A matter of health and not of beauty.
        motion: old.motion,
        // One camel is chosen for good, looks come and go.
        logo: old.logo,
        ..new.clone()
    }
}

fn keep(page: &LookPage, sets: Vec<Set>, cx: &mut Context<LookPage>) {
    page.send(Command::Sets(sets.clone()));
    look::keep_sets(sets, cx);
}

fn ask_to_keep(window: &mut Window, cx: &mut Context<LookPage>) {
    let kind = Kind {
        icon: IconName::Palette,
        suggests: 0,
        name: say::KEEP_SET,
        nameless: say::KEEP_SET,
        field: say::SET_NAME,
        example: say::SET_EXAMPLE,
    };
    let naming = Naming {
        kinds: vec![kind],
        special: None,
        chosen: 0,
        name: None,
        act: say::SAVE_SET,
        delete: None,
        dress: None,
    };
    let this = cx.weak_entity();
    let then = move |answer, window: &mut Window, cx: &mut App| {
        let Answer::Name { name, .. } = answer else {
            return;
        };
        let _ = this.update(cx, |this, cx| {
            let mut sets = own_sets(cx).to_vec();
            let Some(new) = Set::named(&name, look::taste(cx).clone()) else {
                return;
            };
            match add_set(&mut sets, new) {
                true => keep(this, sets, cx),
                false => window.push_notification(Notification::warning(say::TOO_MANY_SETS), cx),
            }
        });
    };
    naming.ask(then, window, cx);
}

/// Deletes one's own set.
fn cross(number: usize, set: &Set, cx: &mut Context<LookPage>) -> AnyElement {
    let name = set.name.clone();
    let theme = cx.theme();
    let (back, hover) = (theme.background, theme.muted);
    let paint = ButtonCustomVariant::new(cx)
        .color(transparent_black())
        .foreground(theme.foreground)
        .hover(hover)
        .active(hover);
    let button = Button::new(("delete-set", number))
        .active(gives_way)
        .custom(paint)
        .accessibility_label(say::delete_set(&name))
        .size(dp(20.))
        .p_0()
        .rounded_full()
        .child(Icon::from(IconName::X).size(dp(12.)))
        .on_click(cx.listener(move |_, _, window, cx| {
            let ask = Ask {
                icon: IconName::Trash,
                title: (say::delete_set(&name) + "?").into(),
                about: say::DELETE_SET_ABOUT.into(),
                yes: say::DELETE_SET,
                no: Some(say::KEEP),
                bad: true,
            };
            let (this, name) = (cx.weak_entity(), name.clone());
            let then = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    let mut sets = own_sets(cx).to_vec();
                    sets.retain(|set| set.name != name);
                    keep(this, sets, cx);
                });
            };
            ask.ask(then, window, cx);
        }));
    // The kit lets a little of what is behind through its own colours.
    let button = div().rounded_full().bg(back).child(button);
    button.into_any_element()
}

/// The window in small: what is outside and the corner of the sheet.
fn card(taste: &Taste, cx: &App) -> AnyElement {
    let hour = taste.hour.unwrap_or_else(Hour::now);
    let place = taste.place.unwrap_or(Place::Dunes);
    let picture = look::picture(cx).filter(|_| taste.picture);
    let (view, swatch) = match picture {
        Some(picture) => {
            let swatch = swatch(taste, &picture.whole(), cx);
            (Vista::picture(picture), swatch)
        }
        None => {
            let swatch = swatch(taste, &Scene::new(place, hour), cx);
            (Vista::new(place, hour), swatch)
        }
    };
    let Swatch { paper, ink, accent } = swatch;
    // As round as the sheet of a real window would be, only four times less.
    let round = px(f32::from(taste.radius) / 2.);
    let line = |long: f32, colour| {
        let line = div().h(dp(4.)).w(relative(long)).rounded_full();
        line.bg(colour)
    };
    let faint = ink.opacity(0.45);
    let sheet = v_flex()
        .absolute()
        .left(relative(0.34))
        .right(dp(7.))
        .top(dp(18.))
        .bottom_0()
        .p(dp(7.))
        .gap(dp(5.))
        .rounded_t(round)
        .bg(paper)
        .map(|sheet| match taste.talk {
            Talk::Bubbles => sheet
                .child(line(0.6, ink.opacity(0.2)).h(dp(9.)))
                .child(line(0.6, accent).h(dp(9.)).ml_auto()),
            _ => sheet
                .child(line(0.45, accent))
                .child(line(0.95, faint))
                .child(line(0.7, faint)),
        });
    div()
        .relative()
        .size_full()
        .child(view)
        .child(sheet)
        .into_any_element()
}
