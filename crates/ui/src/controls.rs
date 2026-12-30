//! Ways to choose one of several things. The arrows go through them, and Tab
//! goes past.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Radio, RadioGroup, Toggle};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Entity, Fill, FocusHandle, FontWeight, Hsla, Pixels,
    SharedString, Window, div, px, relative,
};

use crate::look::{self, dp, gives_way};
use crate::motion::slide;
use crate::rows::{BETWEEN, ROW, mark};
use crate::scene::round_corners;

type Act<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

pub struct Choice<T> {
    kind: &'static str,
    label: &'static str,
    chosen: T,
    items: Vec<(T, SharedString)>,
    act: Act<T>,
    again: bool,
}

impl<T: Copy + PartialEq + 'static> Choice<T> {
    pub fn new<N: Into<SharedString>>(
        kind: &'static str,
        label: &'static str,
        chosen: T,
        items: impl IntoIterator<Item = T>,
        name: impl Fn(T) -> N,
        act: impl Fn(T, &mut Window, &mut App) + 'static,
    ) -> Choice<T> {
        Choice {
            kind,
            label,
            chosen,
            items: items
                .into_iter()
                .map(|item| (item, name(item).into()))
                .collect(),
            act: Rc::new(act),
            again: false,
        }
    }

    /// Something happens when the chosen one is chosen once more, too.
    pub fn again(mut self) -> Choice<T> {
        self.again = true;
        self
    }

    fn group(&self) -> RadioGroup {
        RadioGroup::new(self.kind).aria_label(self.label)
    }

    /// Buttons that are yet to be given a look. `round` is that of the ring
    /// around the one that has the focus.
    fn buttons(&self, round: Pixels, window: &mut Window, cx: &mut App) -> Vec<Button<T>> {
        let items = self.items.iter().enumerate();
        items
            .map(|(number, (item, name))| {
                let id: ElementId = (self.kind, number).into();
                let (focus, ring) = focus(&id, round, window, cx);
                let (act, item) = (self.act.clone(), *item);
                let chosen = item == self.chosen;
                // The kit does not tell about a click on the chosen one.
                let again = (chosen && self.again).then(|| act.clone());
                let radio = Radio::new(id)
                    .when_some(again, |radio, act| {
                        radio.on_click(move |_, window, cx| act(item, window, cx))
                    })
                    .track_focus(&focus)
                    .checked(chosen)
                    .accessibility_label(name.clone())
                    .set_position(number + 1, self.items.len())
                    .relative()
                    .cursor_pointer()
                    .on_change(move |_, _, window, cx| act(item, window, cx));
                Button {
                    radio,
                    item,
                    name: name.clone(),
                    chosen,
                    ring,
                }
            })
            .collect()
    }

    /// All in one row, and what lies under the chosen one slides to it.
    pub fn segments(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.theme();
        let (radius, inner) = (theme.radius, theme.radius * 0.8);
        let (back, thumb) = (theme.muted, theme.primary);
        let (on, off) = (theme.primary_foreground, theme.muted_foreground);
        let chosen = self.items.iter().position(|(item, _)| *item == self.chosen);
        let place = slide((self.kind, "thumb"), chosen.unwrap_or(0) as f32, window, cx);
        let share = 1. / self.items.len() as f32;
        let buttons = self.buttons(inner, window, cx).into_iter();
        let buttons = buttons.map(|button| {
            let colour = if button.chosen { on } else { off };
            let name = button.name.clone();
            button.with(name).radio(|radio| {
                radio
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .h(dp(32.))
                    .text_color(colour)
            })
        });
        let thumb = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(relative(place * share))
            .w(relative(share))
            .rounded(inner)
            .bg(thumb);
        self.group()
            .w_full()
            .p(px(3.))
            .rounded(radius)
            .bg(back)
            .text_size(dp(13.5))
            .font_weight(FontWeight::MEDIUM)
            .child(h_flex().relative().w_full().child(thumb).children(buttons))
            .into_any_element()
    }

    /// One under another, right on the landscape. Something may stand above a
    /// row, and it says how high it is.
    pub fn list(
        self,
        rows: impl IntoIterator<Item = (IconName, Option<(f32, AnyElement)>)>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let radius = cx.theme().radius;
        let air = look::air(cx);
        let buttons = self.buttons(radius, window, cx).into_iter().zip(rows);
        let (mut top, mut place) = (0., 0.);
        let mut all = vec![];
        for (button, (icon, above)) in buttons {
            if let Some((height, above)) = above {
                let above = v_flex().h(dp(height)).justify_end().child(above);
                all.push(above.into_any_element());
                top += height;
            }
            let (chosen, name) = (button.chosen, button.name.clone());
            if chosen {
                place = top / (ROW + BETWEEN);
            }
            top += ROW + BETWEEN;
            let icon = Icon::from(icon).size(dp(18.));
            let name = div().min_w_0().truncate().child(name);
            let row = h_flex().size_full().gap(dp(13.)).child(icon).child(name);
            let row = button.with(row).radio(|radio| {
                radio
                    .h(dp(ROW))
                    .px(dp(14.))
                    .rounded(radius)
                    .text_color(if chosen { air.text } else { air.muted })
                    .active(gives_way)
                    .map(|radio| match chosen {
                        true => radio.font_weight(FontWeight::SEMIBOLD),
                        false => radio
                            .font_weight(FontWeight::MEDIUM)
                            .hover(|radio| radio.bg(air.hover.opacity(0.5))),
                    })
            });
            all.push(div().pb(dp(BETWEEN)).child(row).into_any_element());
        }
        let mark = mark("list-mark", place, window, cx);
        self.group()
            .relative()
            .flex_none()
            .child(mark)
            .children(all)
            .into_any_element()
    }

    /// Answers to a question, one under another. Each says what follows from
    /// it.
    pub fn answers(
        self,
        abouts: impl IntoIterator<Item = &'static str>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = cx.theme();
        let (radius, back, hover) = (theme.radius, theme.muted, theme.accent);
        let (on, off, faint) = (theme.primary, theme.border, theme.muted_foreground);
        let buttons = self.buttons(radius, window, cx).into_iter().zip(abouts);
        let buttons = buttons.map(|(button, about)| {
            let chosen = button.chosen;
            let name = div()
                .line_height(dp(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(button.name.clone());
            let about = div()
                .text_size(dp(13.))
                .line_height(dp(18.))
                .text_color(faint)
                .child(about);
            button.with(name).with(about).radio(|radio| {
                radio
                    .flex()
                    .flex_col()
                    .items_start()
                    .w_full()
                    .px(dp(14.))
                    .py(dp(10.))
                    .rounded(radius)
                    .border_1()
                    .border_color(if chosen { on } else { off })
                    .active(gives_way)
                    .map(|radio| match chosen {
                        true => radio.bg(on.opacity(0.16)),
                        false => radio.bg(back).hover(|radio| radio.bg(hover)),
                    })
            })
        });
        self.group()
            .flex()
            .flex_col()
            .gap(dp(8.))
            .children(buttons)
            .into_any_element()
    }

    /// Beside each name there is its colour and how many there are of it. They
    /// stand one under another, or beside each other if the place is wide.
    pub fn counted(
        self,
        rows: impl IntoIterator<Item = (Hsla, Option<usize>)>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = cx.theme();
        let (radius, hover) = (theme.radius, theme.muted);
        let (on, off) = (theme.foreground, theme.muted_foreground);
        let buttons = self.buttons(radius, window, cx).into_iter().zip(rows);
        let buttons = buttons.map(|(button, (paint, count))| {
            let (chosen, name) = (button.chosen, button.name.clone());
            let dot = div().flex_none().size(dp(15.)).rounded_full().bg(paint);
            let count = count.map(|count| {
                let count = div().flex_none().child(count.to_string());
                count.font_weight(FontWeight::NORMAL).text_color(off)
            });
            let row = h_flex()
                .size_full()
                .gap(dp(11.))
                .child(dot)
                .child(div().flex_1().min_w_0().truncate().child(name))
                .children(count);
            button.with(row).radio(|radio| {
                radio
                    .flex_grow_1()
                    .flex_basis(dp(200.))
                    .min_w_0()
                    .max_w(dp(226.))
                    .h(dp(46.))
                    .px(dp(13.))
                    .rounded(radius)
                    .text_color(if chosen { on } else { off })
                    .active(gives_way)
                    .map(|radio| match chosen {
                        true => radio.bg(paint.opacity(0.21)),
                        false => radio.hover(|radio| radio.bg(hover)),
                    })
            })
        });
        self.group()
            .flex()
            .flex_wrap()
            .gap(dp(4.))
            .font_weight(FontWeight::SEMIBOLD)
            .children(buttons)
            .into_any_element()
    }

    /// As many in a row as there is room for.
    pub fn pills(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.theme();
        let (paint, on) = (theme.primary, theme.primary_foreground);
        let (back, hover, text) = (theme.muted, theme.accent, theme.foreground);
        let round = (theme.radius * 1.3).min(px(17.));
        let buttons = self.buttons(round, window, cx).into_iter();
        let buttons = buttons.map(|button| {
            let (chosen, name) = (button.chosen, button.name.clone());
            button.with(name).radio(|radio| {
                radio
                    .flex()
                    .items_center()
                    .h(dp(34.))
                    .px(dp(14.))
                    .rounded(round)
                    .map(|radio| match chosen {
                        true => radio.bg(paint).text_color(on),
                        false => radio
                            .bg(back)
                            .text_color(text)
                            .hover(|radio| radio.bg(hover)),
                    })
            })
        });
        self.group()
            .flex()
            .flex_wrap()
            .gap(dp(7.))
            .text_size(dp(13.5))
            .font_weight(FontWeight::MEDIUM)
            .children(buttons)
            .into_any_element()
    }

    /// Pictures with their names on them, in the colour that is read there.
    /// The first one is twice as wide.
    pub fn views(
        self,
        views: impl IntoIterator<Item = (AnyElement, Hsla)>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        // As wide as two of the others with what is between them.
        let size = |number| [if number == 0 { 375. } else { 183. }, 86.];
        let buttons = self.pictures(views, [11., 6.], size, window, cx);
        self.group()
            .flex()
            .flex_wrap()
            .gap(dp(9.))
            .text_size(dp(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .children(buttons)
            .into_any_element()
    }

    /// The same, but all of one size and in one row of a dialog.
    pub fn small_views(
        self,
        views: impl IntoIterator<Item = (AnyElement, Hsla)>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let buttons = self.pictures(views, [8., 3.], |_| [80., 56.], window, cx);
        // Widths are rounded to pixels, and five of them may need one more.
        let buttons = buttons.into_iter().map(|button| button.flex_1().min_w_0());
        self.group()
            .flex()
            .gap(dp(7.4))
            .text_size(dp(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .children(buttons)
            .into_any_element()
    }

    /// `at` is where the name is on them.
    fn pictures(
        &self,
        views: impl IntoIterator<Item = (AnyElement, Hsla)>,
        at: [f32; 2],
        size: impl Fn(usize) -> [f32; 2],
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<Radio> {
        let radius = cx.theme().radius;
        let buttons = self.buttons(radius, window, cx).into_iter().zip(views);
        let buttons = buttons.enumerate();
        let buttons = buttons.map(|(number, (button, (view, colour)))| {
            let frame = Frame::new((self.kind, number), button.chosen, radius, window, cx);
            let ([left, top], [wide, high]) = (at, size(number));
            let name = div()
                .absolute()
                .left(dp(left))
                .top(dp(top))
                .text_color(colour)
                .child(button.name.clone());
            button
                .with(frame.around(view))
                .with(name)
                .radio(|radio| radio.flex_none().w(dp(wide)).h(dp(high)))
        });
        buttons.collect()
    }

    /// Only icons, in rows that are as wide as a dialog. The chosen one lies on
    /// `paint` and has the colour that is read there.
    pub fn icons(
        self,
        icon: impl Fn(T) -> IconName,
        (paint, ink): (Hsla, Hsla),
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = cx.theme();
        let round = theme.radius * 0.8;
        let (back, hover, text) = (theme.muted, theme.accent, theme.muted_foreground);
        let buttons = self.buttons(round, window, cx).into_iter();
        let buttons = buttons.map(|button| {
            let (chosen, icon) = (button.chosen, Icon::from(icon(button.item)));
            button.with(icon.size(dp(20.))).radio(|radio| {
                radio
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(dp(42.))
                    .rounded(round)
                    .active(gives_way)
                    .map(|radio| match chosen {
                        true => radio.bg(paint).text_color(ink),
                        false => radio
                            .bg(back)
                            .text_color(text)
                            .hover(|radio| radio.bg(hover)),
                    })
            })
        });
        self.group()
            .grid()
            .grid_cols(9)
            .gap(dp(6.))
            .children(buttons)
            .into_any_element()
    }

    /// Pictures with their names below. Something else may lie on the corner of
    /// a picture and be pressed.
    pub fn cards(
        self,
        cards: impl IntoIterator<Item = (AnyElement, Option<AnyElement>)>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let radius = cx.theme().radius;
        let (on, off) = (cx.theme().foreground, cx.theme().muted_foreground);
        let buttons = self.buttons(radius, window, cx).into_iter().zip(cards);
        let buttons: Vec<_> = buttons
            .enumerate()
            .map(|(number, (button, (card, corner)))| {
                let frame = Frame::new((self.kind, number), button.chosen, radius, window, cx);
                let name = button.name.clone();
                let words = if button.chosen { on } else { off };
                let card = div()
                    .relative()
                    .w_full()
                    .h(dp(74.))
                    .child(frame.around(card));
                let name = div().w_full().truncate().text_center().child(name);
                let radio = button.with(card).with(name).radio(|radio| {
                    radio
                        .flex()
                        .flex_col()
                        .gap(dp(4.))
                        .w_full()
                        .text_color(words)
                });
                let corner = corner.map(|corner| {
                    div()
                        .occlude()
                        .absolute()
                        .top(dp(5.))
                        .right(dp(5.))
                        .child(corner)
                });
                div()
                    .relative()
                    .flex_none()
                    .w(dp(119.))
                    .child(radio)
                    .children(corner)
            })
            .collect();
        self.group()
            .flex()
            .flex_wrap()
            .gap(dp(9.))
            .text_size(dp(12.5))
            .line_height(dp(17.))
            .font_weight(FontWeight::MEDIUM)
            .children(buttons)
            .into_any_element()
    }

    /// Small pictures with their names below.
    pub fn samples(
        self,
        samples: impl IntoIterator<Item = AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let theme = cx.theme();
        let (radius, back) = (theme.radius, theme.muted);
        let (on, off) = (theme.foreground, theme.muted_foreground);
        let buttons = self.buttons(radius, window, cx).into_iter().zip(samples);
        let buttons: Vec<_> = buttons
            .enumerate()
            .map(|(number, (button, sample))| {
                let frame = Frame::new((self.kind, number), button.chosen, radius, window, cx);
                let name = button.name.clone();
                let view = v_flex()
                    .size_full()
                    .items_center()
                    .justify_between()
                    .pt(dp(16.))
                    .pb(dp(6.))
                    .bg(back)
                    .text_color(if button.chosen { on } else { off })
                    .child(sample)
                    .child(name);
                button
                    .with(frame.around(view))
                    .radio(|radio| radio.flex_none().w(dp(87.)).h(dp(84.)))
            })
            .collect();
        self.group()
            .flex()
            .flex_wrap()
            .gap(dp(8.))
            .text_size(dp(12.))
            .line_height(dp(16.))
            .font_weight(FontWeight::MEDIUM)
            .children(buttons)
            .into_any_element()
    }

    /// Round pictures with their names below.
    pub fn discs<V: IntoElement>(
        self,
        view: impl Fn(T) -> V,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let (on, off) = (cx.theme().foreground, cx.theme().muted_foreground);
        let across = dp(48.);
        let round = across.to_pixels(window.rem_size()) / 2.;
        let buttons = self.buttons(px(8.), window, cx).into_iter().enumerate();
        let buttons: Vec<_> = buttons
            .map(|(number, button)| {
                let frame = Frame::new((self.kind, number), button.chosen, round, window, cx);
                let view = div()
                    .relative()
                    .size(across)
                    .child(frame.around(view(button.item)));
                let (chosen, name) = (button.chosen, button.name.clone());
                button.with(view).with(name).radio(|radio| {
                    radio
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(dp(6.))
                        .text_color(if chosen { on } else { off })
                })
            })
            .collect();
        self.group()
            .flex()
            .flex_wrap()
            .gap(dp(22.))
            .text_size(dp(12.5))
            .font_weight(FontWeight::MEDIUM)
            .children(buttons)
            .into_any_element()
    }

    /// Only colours, their names are for those who cannot see them. `mark` is
    /// on the first one.
    pub fn paints<P: Into<Fill>>(
        self,
        paint: impl Fn(T) -> P,
        mark: Option<Icon>,
        after: Option<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let ring = cx.theme().foreground;
        let marks = std::iter::once(mark).chain(std::iter::repeat_with(|| None));
        let buttons = self.buttons(px(15.), window, cx).into_iter().zip(marks);
        let buttons = buttons.map(|(button, mark)| {
            let dot = h_flex().size_full().justify_center().rounded_full();
            let mark = mark.map(|mark| mark.size(dp(14.)));
            let dot = dot.bg(paint(button.item)).children(mark);
            let chosen = button.chosen;
            button.with(dot).radio(|radio| {
                radio
                    .size(dp(30.))
                    .rounded_full()
                    .p(px(4.))
                    .border_2()
                    .border_color(ring.opacity(if chosen { 1. } else { 0. }))
            })
        });
        h_flex()
            .gap(dp(10.))
            .child(self.group().flex().gap(dp(4.)).children(buttons))
            .children(after)
            .into_any_element()
    }
}

/// The focus of something with this name, and the ring around it while the
/// person is using the keys. `round` is that of what is inside.
fn focus(
    id: &ElementId,
    round: Pixels,
    window: &mut Window,
    cx: &mut App,
) -> (FocusHandle, Option<Div>) {
    let own = ElementId::NamedChild(Arc::new(id.clone()), "focus".into());
    let focus = window.use_keyed_state(own, cx, |_, cx| cx.focus_handle());
    let focus = focus.read(cx).clone();
    let by_keys = focus.is_focused(window) && window.last_input_was_keyboard();
    let ring = by_keys.then(|| {
        let ring = div().absolute().inset(px(-3.)).border_2();
        ring.border_color(cx.theme().ring).rounded(round + px(3.))
    });
    (focus, ring)
}

/// One of several things that may all be on. `paint` is what it lies on then.
/// Without `act` it stays as it is.
pub struct Chip {
    pub id: ElementId,
    pub name: SharedString,
    pub picture: AnyElement,
    pub is_on: bool,
    pub paint: Hsla,
}

impl Chip {
    pub fn draw(
        self,
        act: Option<impl Fn(bool, &mut Window, &mut App) + 'static>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        const HIGH: f32 = 38.;
        let round = dp(HIGH / 2.);
        let (focus, ring) = focus(&self.id, round.to_pixels(window.rem_size()), window, cx);
        let theme = cx.theme();
        let (back, hover) = (theme.muted, theme.accent);
        let (on, off) = (theme.foreground, theme.muted_foreground);
        let name = div().max_w(dp(170.)).truncate().child(self.name.clone());
        Toggle::new(self.id)
            .track_focus(&focus)
            .accessibility_label(self.name)
            .pressed(self.is_on)
            .disabled(act.is_none())
            .relative()
            .flex_none()
            .h(dp(HIGH))
            .gap(dp(8.))
            .pl(dp(5.))
            .pr(dp(13.))
            .rounded(round)
            .font_weight(FontWeight::MEDIUM)
            .line_height(dp(20.))
            .text_color(if self.is_on { on } else { off })
            .bg(if self.is_on {
                self.paint.opacity(0.25)
            } else {
                back
            })
            .when(act.is_some(), |chip| {
                let chip = chip.cursor_pointer().active(gives_way);
                chip.when(!self.is_on, |chip| chip.hover(|chip| chip.bg(hover)))
            })
            .when_some(act, |chip, act| {
                chip.on_change(move |on, _, window, cx| act(on, window, cx))
            })
            .child(self.picture)
            .child(name)
            .children(ring)
            .into_any_element()
    }
}

struct Button<T> {
    radio: Radio,
    item: T,
    name: SharedString,
    chosen: bool,
    ring: Option<Div>,
}

impl<T> Button<T> {
    fn with(mut self, child: impl IntoElement) -> Self {
        self.radio = self.radio.child(child);
        self
    }

    fn radio(self, dress: impl FnOnce(Radio) -> Radio) -> Radio {
        dress(self.radio).children(self.ring)
    }
}

/// What tells the chosen picture from the others.
struct Frame {
    width: f32,
    colour: Hsla,
    around: Hsla,
    radius: Pixels,
}

impl Frame {
    fn new(
        id: (&'static str, usize),
        chosen: bool,
        radius: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Frame {
        let id = ElementId::NamedChild(Arc::new(id.into()), "frame".into());
        Frame {
            width: slide((id, "width"), if chosen { 3. } else { 0. }, window, cx).max(0.),
            colour: cx.theme().primary,
            around: cx.theme().background,
            radius,
        }
    }

    fn around(self, view: impl IntoElement) -> impl IntoElement {
        let ring = (self.width > 0.1).then(|| {
            div()
                .absolute()
                .inset_0()
                .rounded(self.radius)
                .border(px(self.width))
                .border_color(self.colour)
        });
        div()
            .absolute()
            .inset_0()
            .child(div().absolute().inset_0().overflow_hidden().child(view))
            .child(round_corners(self.radius, self.around))
            .children(ring)
    }
}

/// `value` is what it is now, in words.
pub fn slider(
    label: &'static str,
    value: String,
    state: &Entity<SliderState>,
    cx: &App,
) -> AnyElement {
    scale(label, None, value, state, true, cx)
}

/// With a sign beside the words. Unless it `is_free`, nobody can move it now.
pub fn slider_and(
    label: &'static str,
    more: Popover,
    value: String,
    state: &Entity<SliderState>,
    is_free: bool,
    cx: &App,
) -> AnyElement {
    scale(label, Some(more), value, state, is_free, cx)
}

fn scale(
    label: &'static str,
    more: Option<Popover>,
    value: String,
    state: &Entity<SliderState>,
    is_free: bool,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let label_and_more = h_flex()
        // The sign is taller than the words, and the next slider has none.
        .h(dp(20.))
        .gap(dp(4.))
        .child(div().text_color(muted).child(label))
        .children(more);
    let words = h_flex()
        .justify_between()
        .text_size(dp(14.))
        .child(label_and_more)
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .when(!is_free, |value| value.text_color(muted))
                .child(value),
        );
    v_flex()
        .flex_1()
        .min_w(dp(200.))
        .gap(dp(8.))
        .child(words)
        .child(bare_slider(label, state, cx).disabled(!is_free))
        .into_any_element()
}

/// Without any words around it.
pub fn bare_slider(label: &'static str, state: &Entity<SliderState>, cx: &App) -> Slider {
    let paint = cx.theme().primary;
    Slider::new(state)
        .accessibility_label(label)
        .bg(paint)
        .text_color(paint)
}

/// Something that is on or off. Without `act` nobody can change it now. `more`
/// is a sign beside the words.
pub fn toggle(
    id: &'static str,
    label: &'static str,
    more: Option<Popover>,
    on: bool,
    act: Option<impl Fn(bool, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> AnyElement {
    let words = Words {
        label,
        about: None,
        more,
    };
    switch(id, words, on, act, cx)
}

/// The same with a line below that says what it is about.
pub fn toggle_about(
    id: &'static str,
    label: &'static str,
    about: &'static str,
    on: bool,
    act: Option<impl Fn(bool, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> AnyElement {
    let words = Words {
        label,
        about: Some(about),
        more: None,
    };
    switch(id, words, on, act, cx)
}

struct Words {
    label: &'static str,
    about: Option<&'static str>,
    more: Option<Popover>,
}

fn switch(
    id: &'static str,
    Words { label, about, more }: Words,
    on: bool,
    act: Option<impl Fn(bool, &mut Window, &mut App) + 'static>,
    cx: &App,
) -> AnyElement {
    let about = about.map(|about| {
        div()
            .pb(dp(4.))
            .text_size(dp(13.))
            .line_height(dp(18.))
            .text_color(cx.theme().muted_foreground)
            .child(about)
    });
    let words = match act {
        Some(_) => cx.theme().foreground,
        None => cx.theme().muted_foreground,
    };
    let act = act.map(Rc::new);
    let switch = Switch::new(id)
        .accessibility_label(label)
        .checked(on)
        .disabled(act.is_none());
    let switch = match act.clone() {
        Some(act) => switch.on_change(move |on, window, cx| act(*on, window, cx)),
        None => switch,
    };
    // The words can be clicked as well.
    let words = div()
        .id(ElementId::NamedChild(Arc::new(id.into()), "words".into()))
        .when(more.is_none(), |words| words.flex_1())
        .min_w_0()
        .text_color(words)
        .child(label)
        .children(about)
        .when_some(act, |words, act| {
            words
                .cursor_pointer()
                .on_click(move |_, window, cx| act(!on, window, cx))
        });
    h_flex()
        .min_h(dp(42.))
        .gap(dp(12.))
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(dp(4.))
                .child(words)
                .children(more),
        )
        .child(switch)
        .into_any_element()
}
