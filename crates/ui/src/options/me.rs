//! The tab where a person chooses how friends see them. To add a frame or an
//! entrance, look into [`crate::guise`]: they appear here by themselves.

use std::time::Duration;

use aravan_protocol::{Look, MAX_STATUS_SIGNS};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Context, Entity, Focusable as _, FontWeight, Pixels, ScrollHandle,
    SharedString, Subscription, Window, div, linear_color_stop, linear_gradient, point, px,
};

use super::page::Page;
use super::parts::{note, title};
use crate::controls::{Choice, toggle};
use crate::faces::Faces;
use crate::guise::{Arena, Entrance, Frame, Layer, bytes, paint};
use crate::look::{self, Ground, dp};
use crate::motion::{Moments, Motion};
use crate::naming;
use crate::scene::{Vista, round_corners};
use crate::words::{me as say, options};

/// How long it takes to go back to the card.
const GLIDE: Duration = Duration::from_millis(300);

/// Colours that go well together.
const PAIRS: [[u32; 2]; 8] = [
    [0xff7aa8, 0xffb36b],
    [0xff9a4c, 0xffd36b],
    [0x3fcf9f, 0xffe06b],
    [0x46c7b2, 0xb5efc9],
    [0x5fd6ea, 0xa7b8ff],
    [0x6f9bff, 0x8fe0ff],
    [0xb79cff, 0xff9ad5],
    [0xff9fb8, 0xffe3a0],
];

pub struct MePage {
    faces: Entity<Faces>,
    colours: [Entity<ColorPickerState>; 2],
    name: Entity<InputState>,
    status: Entity<InputState>,
    /// That of the sheet around it.
    scroll: ScrollHandle,
    glides: Moments<()>,
    from: Pixels,
    _watching: Vec<Subscription>,
}

impl Page for MePage {
    fn lead(&self) -> SharedString {
        options::ME_LEAD.into()
    }

    /// The name may still be being written.
    fn end(&mut self, cx: &mut Context<Self>) {
        self.rename(cx);
    }
}

impl MePage {
    pub fn new(
        faces: Entity<Faces>,
        scroll: ScrollHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MePage {
        let mut watching = vec![];
        let colours = [0, 1].map(|n| {
            let state = cx.new(|cx| ColorPickerState::new(window, cx));
            let changed =
                move |this: &mut MePage, _, event: &ColorPickerEvent, cx: &mut Context<MePage>| {
                    if let ColorPickerEvent::Change(Some(colour)) = event {
                        let colour = bytes(*colour);
                        this.try_on(cx, |look| look.colours[n] = colour);
                    }
                };
            watching.push(cx.subscribe(&state, changed));
            state
        });
        let name = cx.new(|cx| {
            let field = InputState::new(window, cx).placeholder(say::OWN_NAME);
            field.validate(naming::fits)
        });
        watching.push(
            cx.subscribe_in(&name, window, |this, _, event, window, cx| {
                if let InputEvent::PressEnter { .. } | InputEvent::Blur = event {
                    this.rename(cx);
                }
                if let InputEvent::Blur = event {
                    this.follow(window, cx);
                }
            }),
        );
        let status = cx.new(|cx| InputState::new(window, cx).placeholder(say::STATUS_EXAMPLE));
        watching.push(
            cx.subscribe_in(&status, window, |this, _, event, window, cx| {
                if let InputEvent::Change = event {
                    this.write_status(window, cx);
                }
            }),
        );
        watching.push(cx.observe_in(&faces, window, |this, _, window, cx| {
            this.follow(window, cx);
            cx.notify();
        }));
        let mut me = MePage {
            faces,
            colours,
            name,
            status,
            scroll,
            glides: Moments::default(),
            from: px(0.),
            _watching: watching,
        };
        me.follow(window, cx);
        me
    }

    /// The look may be changed on another computer, too.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let look = self.faces.read(cx).worn();
        for (state, colour) in self.colours.iter().zip(look.colours) {
            if state.read(cx).value().map(bytes) != Some(colour) {
                state.update(cx, |state, cx| state.set_value(paint(colour), window, cx));
            }
        }
        let name = self.faces.read(cx).me().map(|(_, name)| name);
        let fields = [(&self.name, name.unwrap_or_default())];
        for (field, known) in fields
            .into_iter()
            .chain([(&self.status, look.status.into())])
        {
            // Whoever is writing knows better.
            let writes = field.focus_handle(cx).is_focused(window);
            if !writes && field.read(cx).value() != known {
                field.update(cx, |field, cx| field.set_value(known, window, cx));
            }
        }
    }

    fn rename(&self, cx: &mut App) {
        let name = self.name.read(cx).value();
        self.faces.update(cx, |faces, cx| faces.rename(&name, cx));
    }

    fn write_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let written = self.status.read(cx).value();
        let status: String = written.chars().take(MAX_STATUS_SIGNS).collect();
        if status.len() < written.len() {
            let status = status.clone();
            self.status
                .update(cx, |field, cx| field.set_value(status, window, cx));
        }
        self.try_on(cx, |look| look.status = status);
    }

    fn try_on(&self, cx: &mut App, change: impl FnOnce(&mut Look)) {
        self.faces.update(cx, |faces, cx| faces.try_on(change, cx));
    }

    /// Something to be done with a choice.
    fn set<T: 'static>(
        cx: &Context<Self>,
        set: fn(&mut Look, T),
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let this = cx.weak_entity();
        move |value, _, cx| {
            let _ = this.update(cx, |this, cx| this.try_on(cx, |look| set(look, value)));
        }
    }

    /// The friends will see it in a voice room, and the person sees it on the
    /// card right now.
    fn rehearse(&mut self, entrance: Entrance, cx: &mut Context<Self>) {
        self.try_on(cx, |look| look.entrance = entrance.number());
        self.from = self.scroll.offset().y;
        let mut late = Duration::ZERO;
        if self.from < px(0.) {
            match lively(cx) {
                true => {
                    self.glides.begin((), cx);
                    late = GLIDE;
                }
                false => self.scroll.set_offset(point(px(0.), px(0.))),
            }
        }
        let faces = self.faces.read(cx);
        if let Some((me, _)) = faces.me() {
            let guise = faces.guise(me);
            faces.finery().plays().rehearse(&guise, late, cx);
        }
        cx.notify();
    }

    fn glide(&mut self, window: &mut Window, cx: &App) {
        self.glides.go_on(window, cx);
        let Some(since) = self.glides.since(&(), cx) else {
            return;
        };
        let left = 1. - (since / GLIDE.as_secs_f32()).min(1.);
        self.scroll
            .set_offset(point(px(0.), self.from * left.powi(3)));
        if left == 0. {
            // From now on it belongs to the person again.
            self.glides = Moments::default();
        }
    }

    fn card(&self, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let round = theme.radius_lg;
        let view = match look::worn_picture(cx) {
            Some(picture) => Vista::picture(picture),
            None => {
                let (place, hour) = look::outside(cx);
                Vista::new(place, hour)
            }
        };
        let faces = self.faces.read(cx);
        let who = faces.me().map(|(me, name)| {
            let status = faces.guise(me).status;
            let place = (Layer::Panel, Ground::Sheet);
            v_flex()
                .relative()
                .mt(dp(-34.))
                .px(dp(18.))
                .pb(dp(16.))
                .child(faces.dressed(me, 72., Layer::Panel, 1.))
                .child(
                    div()
                        .pt(dp(20.))
                        .truncate()
                        .text_size(dp(22.))
                        .line_height(dp(28.))
                        .font_weight(FontWeight::BOLD)
                        .child(faces.nick((me, name), place, 1., cx)),
                )
                .child(
                    div()
                        .h(dp(20.))
                        .truncate()
                        .line_height(dp(20.))
                        .text_color(theme.muted_foreground)
                        .child(status),
                )
        });
        let arena = faces.finery().arena(Layer::Panel, Arena::Card, round);
        div()
            .id("card")
            .test_support()
            .relative()
            .bg(theme.muted)
            .child(div().h(dp(104.)).w_full().overflow_hidden().child(view))
            .children(who)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(round_corners(round, theme.background)),
            )
            .child(arena)
            .into_any_element()
    }

    fn frames(&self, look: &Look, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let choice = Choice::new(
            "frame",
            say::FRAME,
            Frame::of(look.frame),
            Frame::ALL,
            say::frame,
            Self::set(cx, |look, frame: Frame| look.frame = frame.number()),
        );
        let faces = self.faces.read(cx);
        let samples: Vec<_> = Frame::ALL
            .into_iter()
            .map(|frame| faces.sample(frame, 34., Layer::Panel).into_any_element())
            .collect();
        choice.samples(samples, window, cx)
    }

    fn name(&self, look: &Look, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pairs = PAIRS.map(|pair| pair.map(|colour| gpui_kit::rgb(colour).into()));
        let chosen = pairs
            .iter()
            .position(|pair| pair.map(bytes) == look.colours);
        let this = cx.weak_entity();
        let pair = Choice::new(
            "pair",
            say::PAIR,
            chosen,
            (0..PAIRS.len()).map(Some),
            |number| say::PAIRS[number.unwrap_or_default()],
            move |number, _, cx| {
                let pair = pairs[number.unwrap_or_default()];
                let _ = this.update(cx, |this, cx| {
                    this.try_on(cx, |look| look.colours = pair.map(bytes));
                });
            },
        );
        let paint = move |number: Option<usize>| {
            let [from, to] = pairs[number.unwrap_or_default()];
            linear_gradient(
                90.,
                linear_color_stop(from, 0.25),
                linear_color_stop(to, 0.75),
            )
        };
        let names = [say::FIRST_COLOUR, say::SECOND_COLOUR];
        let own = self.colours.iter().zip(names).enumerate();
        let own = own.map(|(number, (state, name))| {
            let picker = ColorPicker::new(state)
                .accessibility_label(name)
                .anchor(Anchor::TopRight);
            div()
                .id(("own-colour", number))
                .test_support()
                .child(picker)
        });
        let own = h_flex()
            .h(dp(44.))
            .gap(dp(8.))
            .child(div().flex_1().child(say::COLOURS))
            .children(own);
        let act = Self::set(cx, |look, on| look.shines = on);
        vec![
            pair.paints(paint, None, None, window, cx),
            own.into_any_element(),
            toggle("shines", say::SHINES, None, look.shines, Some(act), cx),
        ]
    }

    fn entrances(&self, look: &Look, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let choice = Choice::new(
            "entrance",
            say::ENTRANCE,
            Entrance::of(look.entrance),
            Entrance::ALL,
            say::entrance,
            move |entrance, _, cx| {
                let _ = this.update(cx, |this, cx| this.rehearse(entrance, cx));
            },
        );
        choice.again().pills(window, cx)
    }
}

fn lively(cx: &App) -> bool {
    look::taste(cx).motion.allowed(cx) == Motion::All
}

impl Render for MePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.glide(window, cx);
        let look = self.faces.read(cx).worn();
        let field = |state, id: &'static str, label: &'static str| {
            let field = Input::new(state).id(id).aria_label(label);
            field.large().h(dp(42.))
        };
        let own_name = field(&self.name, "own-name", say::OWN_NAME);
        let status = field(&self.status, "status-field", say::STATUS);
        let about = match lively(cx) {
            true => say::ENTRANCE_ABOUT,
            false => say::ENTRANCE_CALM,
        };
        let mut settings = vec![
            div().pt(dp(22.)).child(self.card(cx)).into_any_element(),
            title(say::FRAME),
            self.frames(&look, window, cx),
            title(say::NAME),
            own_name.into_any_element(),
            div().h(dp(10.)).into_any_element(),
        ];
        settings.extend(self.name(&look, window, cx));
        settings.extend([
            title(say::STATUS),
            status.into_any_element(),
            title(say::ENTRANCE),
            div()
                .id("about-entrance")
                .test_support()
                .aria_label(about)
                .child(note(about, cx))
                .into_any_element(),
            self.entrances(&look, window, cx),
        ]);
        v_flex().w_full().children(settings)
    }
}
