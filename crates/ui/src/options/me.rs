//! The tab where a person chooses how friends see them. To add a frame or an
//! entrance, look into [`crate::guise`]: they appear here by themselves.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use aravan_protocol::{Look, MAX_STATUS_SIGNS};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Context, Entity, FontWeight, Pixels, ScrollHandle, SharedString,
    Subscription, Task, Window, canvas, div, linear_color_stop, linear_gradient, point, px,
};

use super::page::Page;
use super::parts::{note, title};
use super::unsaved::Unsaved;
use crate::controls::{Choice, toggle};
use crate::crop::{self, Piece, Source};
use crate::faces::{Draft, Faces, Portrait};
use crate::guise::{Arena, Entrance, Frame, Layer, bytes, paint};
use crate::look::face::{avatar, read};
use crate::look::{self, Ground, dp, gives_way};
use crate::motion::{Moments, Motion};
use crate::scene::{Vista, round_corners};
use crate::words::{me as say, options};
use crate::{board, files};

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
    /// The photo that has just been chosen.
    preparing: Option<Task<()>>,
    /// What the new picture was cut out of, until it is saved.
    piece: Option<Piece>,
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

    fn unsaved(&self, cx: &App) -> Option<Unsaved> {
        let faces = self.faces.read(cx);
        let what = faces.unsaved();
        let trouble = match faces.is_nameless() {
            true => Some(say::NAMELESS),
            false => self.preparing.as_ref().map(|_| say::PREPARING),
        };
        if what.is_empty() && trouble.is_none() {
            return None;
        }
        Some(Unsaved {
            fits: trouble.is_none(),
            words: trouble.map_or_else(|| options::unsaved(&what).into(), Into::into),
        })
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.piece = None;
        self.faces.update(cx, |faces, cx| faces.save(cx));
    }

    fn forget(&mut self, cx: &mut Context<Self>) {
        self.preparing = None;
        self.piece = None;
        self.faces.update(cx, |faces, cx| faces.forget(cx));
    }
}

/// As it is shown here, and as it is sent.
fn portrait(piece: &Piece) -> Option<Portrait> {
    let bytes = avatar(piece.picture(crop::Frame::Round)?)?;
    Some(Portrait::New(read(&bytes)?, bytes))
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
            field.validate(board::fits)
        });
        watching.push(cx.subscribe(&name, |this, _, event, cx| {
            if let InputEvent::Change = event {
                let name = this.name.read(cx).value();
                this.change(cx, |draft| draft.name = name.into());
            }
        }));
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
            preparing: None,
            piece: None,
            scroll,
            glides: Moments::default(),
            from: px(0.),
            _watching: watching,
        };
        me.follow(window, cx);
        me
    }

    /// It may be changed on another computer, and what was tried may be taken
    /// back.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Draft { name, look, .. } = self.faces.read(cx).wanted();
        for (state, colour) in self.colours.iter().zip(look.colours) {
            if state.read(cx).value().map(bytes) != Some(colour) {
                state.update(cx, |state, cx| state.set_value(paint(colour), window, cx));
            }
        }
        for (field, wanted) in [(&self.name, name), (&self.status, look.status)] {
            if field.read(cx).value().as_ref() != wanted {
                field.update(cx, |field, cx| field.set_value(wanted, window, cx));
            }
        }
    }

    pub fn take_picture(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let opened = files::picture(
            file,
            Source::open,
            window,
            cx,
            |this, source, window, cx| {
                this.preparing = None;
                if let Some(source) = source {
                    Self::crop(Piece::new(source), window, cx);
                }
                cx.notify();
            },
        );
        self.preparing = Some(opened);
        cx.notify();
    }

    fn crop(piece: Piece, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let done = move |piece: Piece, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                let picture = portrait(&piece);
                this.piece = Some(piece);
                this.change(cx, |draft| draft.picture = picture);
                cx.notify();
            });
        };
        crop::ask(say::PICTURE, piece, crop::Frame::Round, done, window, cx);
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

    fn change(&self, cx: &mut App, change: impl FnOnce(&mut Draft)) {
        self.faces.update(cx, |faces, cx| faces.try_on(change, cx));
    }

    fn try_on(&self, cx: &mut App, change: impl FnOnce(&mut Look)) {
        self.change(cx, |draft| change(&mut draft.look));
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
        if let Some(trial) = faces.trial() {
            faces.finery().plays().rehearse(&trial.guise, late, cx);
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
        let end = Rc::<Cell<Pixels>>::default();
        let who = faces.trial().map(|trial| {
            let place = (Layer::Panel, Ground::Air);
            let badge = faces.me().and_then(|(me, _)| {
                let badge = faces.badge(me)?;
                Some(badge.draw(me, Ground::Air, cx))
            });
            let (name, status) = (trial.name.trim().to_string(), trial.guise.status.clone());
            let nick = faces
                .finery()
                .nick(name.clone().into(), &trial.guise, place, 1., cx);
            let air = look::air(cx);
            let end = end.clone();
            let ends = canvas(
                move |bounds, _, _| end.set(bounds.right()),
                |_, (), _, _| (),
            );
            let words = v_flex()
                .relative()
                .min_w_0()
                .gap(dp(2.))
                .child(ends.absolute().inset_0())
                .child(
                    h_flex()
                        .gap(dp(10.))
                        .child(
                            div()
                                .id("card-name")
                                .test_support()
                                .aria_label(name)
                                .min_w_0()
                                .truncate()
                                .text_size(dp(26.))
                                .line_height(dp(34.))
                                .font_weight(FontWeight::BOLD)
                                .child(nick),
                        )
                        .children(badge),
                )
                .child(
                    div()
                        .id("card-status")
                        .test_support()
                        .aria_label(status.clone())
                        .h(dp(22.))
                        .truncate()
                        .line_height(dp(22.))
                        .text_color(air.text)
                        .child(status),
                );
            h_flex()
                .relative()
                .size_full()
                .px(dp(34.))
                .gap(dp(28.))
                .child(faces.tried(&trial, 92., Layer::Panel))
                .child(words)
        });
        let arena = faces.finery().arena(Layer::Panel, Arena::Card, round);
        div()
            .id("card")
            .test_support()
            .relative()
            .h(dp(154.))
            .bg(theme.muted)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .child(view.written(end)),
            )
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

    fn picture(&self, cx: &mut Context<Self>) -> AnyElement {
        let choose = Button::new("choose-picture")
            .active(gives_way)
            .h(dp(42.))
            .px(dp(16.))
            .icon(IconName::ImagePlus)
            .label(say::CHOOSE_PICTURE)
            .loading(self.preparing.is_some())
            .on_click(
                cx.listener(|_, _, window, cx| files::choose(window, cx, Self::take_picture)),
            );
        let has_picture = self.faces.read(cx).trial_has_picture();
        let again = self.piece.clone().map(|piece| {
            Button::new("crop-picture")
                .active(gives_way)
                .h(dp(42.))
                .px(dp(16.))
                .icon(IconName::Crop)
                .label(say::CROP_PICTURE)
                .on_click(cx.listener(move |_, _, window, cx| {
                    Self::crop(piece.clone(), window, cx);
                }))
        });
        let give_up = has_picture.then(|| {
            Button::new("no-picture")
                .active(gives_way)
                .h(dp(42.))
                .px(dp(16.))
                .label(say::DRAWN_PICTURE)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.piece = None;
                    this.change(cx, |draft| draft.picture = Some(Portrait::Drawn));
                }))
        });
        h_flex()
            .flex_wrap()
            .gap(dp(10.))
            .child(choose)
            .children(again)
            .children(give_up)
            .into_any_element()
    }

    fn colours(&self, look: &Look, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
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
        let look = self.faces.read(cx).wanted().look;
        let field = |state, id: &'static str, label: &'static str| {
            let field = Input::new(state).id(id).aria_label(label);
            div()
                .flex_1()
                .min_w(dp(220.))
                .child(field.large().h(dp(42.)))
        };
        let words = h_flex()
            .flex_wrap()
            .gap(dp(12.))
            .child(field(&self.name, "own-name", say::OWN_NAME))
            .child(field(&self.status, "status-field", say::STATUS));
        let about = match lively(cx) {
            true => say::ENTRANCE_ABOUT,
            false => say::ENTRANCE_CALM,
        };
        let mut settings = vec![
            div().pt(dp(22.)).child(self.card(cx)).into_any_element(),
            title(say::NAME_AND_STATUS),
            words.into_any_element(),
            title(say::PICTURE),
            self.picture(cx),
            title(say::TWO_COLOURS),
        ];
        settings.extend(self.colours(&look, window, cx));
        settings.extend([
            title(say::FRAME),
            self.frames(&look, window, cx),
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
