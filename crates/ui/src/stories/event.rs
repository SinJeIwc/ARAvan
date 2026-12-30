//! One event: what is outside there, when it was and who has taken photos, and
//! under that the photos themselves.

use aravan_protocol::{EventId, StoryCard, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, FontWeight, SharedString, Window, div, px, white};
use jiff::ZonedDateTime;

use super::card::{Asked, Carding};
use super::wall::{About, Part};
use super::{Stories, days, when};
use crate::files;
use crate::link::{Album, Command, Story};
use crate::look::face::face;
use crate::look::{self, Look as _, dp, gives_way, signs, solid};
use crate::scene::{Hour, Place, Vista, round_corners};
use crate::words::stories as say;

/// Between the landscape and the edge of the sheet, as in dialogs.
const EDGE: f32 = 6.;
const FACE: f32 = 28.;
/// Around a face.
const RIM: f32 = 2.;
/// Between the name and what is said under it, and under both.
const BETWEEN: f32 = 4.;
const BELOW: f32 = 12.;
const BUTTON: f32 = 38.;
/// Between the buttons and the edges.
const ASIDE: f32 = 10.;
/// How much a face covers the one before it.
const OVER: f32 = 7.;

pub fn place_of(story: &Story) -> Place {
    Place::chosen(story.card.place, &story.id)
}

/// `None` is as the person has it anyway.
pub fn hour_of(story: &Story) -> Option<Hour> {
    signs::nth(&Hour::ALL, story.card.hour)
}

/// From the first day to the last one: this is how it was.
pub fn by_days(album: &Album, story: Option<EventId>) -> Vec<Part> {
    let today = ZonedDateTime::now().date();
    let days = days::days(album, |photo| photo.story == story);
    let parts = days.into_iter().map(|day| {
        let date = day.day.and_then(when::date_of);
        Part {
            title: super::title(date, today),
            about: About::Count(count(album, &day.photos)),
            is_lost: date.is_none(),
            photos: day.photos,
        }
    });
    parts.collect()
}

pub fn count(album: &Album, photos: &[usize]) -> SharedString {
    let films = photos.iter().filter(|n| album.photos[**n].file.plays());
    let films = films.count();
    say::count(photos.len() - films, films).into()
}

/// Everybody who has added something, in the order of their first photos.
pub fn who(album: &Album, story: Option<EventId>) -> Vec<UserId> {
    let mut who = vec![];
    for photo in album.photos.iter().filter(|photo| photo.story == story) {
        if !who.contains(&photo.author) {
            who.push(photo.author);
        }
    }
    who
}

impl Stories {
    pub fn event(
        &self,
        story: Option<EventId>,
        album: &Album,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (panel, text) = (theme.panel(), theme.foreground);
        let radius = theme.radius_lg;
        let known = album.stories.iter().find(|it| Some(it.id) == story);
        let name = known.map_or(say::WITHOUT, |story| &*story.card.name);
        v_flex()
            .id("event")
            .test_support()
            .aria_label(SharedString::from(name.to_string()))
            .size_full()
            .rounded_t(radius)
            .overflow_hidden()
            .bg(panel)
            .text_color(text)
            .child(self.cover(known, name, album, window, cx))
            .child(self.wall(cx))
            .into_any_element()
    }

    fn cover(
        &self,
        story: Option<&Story>,
        name: &str,
        album: &Album,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let (theme, rem) = (cx.theme(), window.rem_size());
        let room = window.viewport_size();
        let round = (theme.radius_lg - dp(EDGE).to_pixels(rem)).max(px(0.));
        let title = (room.width * 0.03).clamp(dp(25.).to_pixels(rem), dp(38.).to_pixels(rem));
        let words = title * 1.2 + dp(BETWEEN + FACE + RIM * 2. + BELOW).to_pixels(rem);
        let view = story.map(|story| {
            let hour = hour_of(story).unwrap_or(look::outside(cx).1);
            // Between the buttons.
            let view = Vista::new(place_of(story), hour).high_sun(0.5);
            let view = view.lettered(words + dp(6.).to_pixels(rem));
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .child(view)
                .child(round_corners(round, theme.panel()))
        });
        let least = words + dp(EDGE + ASIDE + BUTTON + 6.).to_pixels(rem);
        let high = match view {
            Some(_) => (room.height * 0.28).min(dp(250.).to_pixels(rem)).max(least),
            None => least,
        };
        let name = div()
            .truncate()
            .text_size(title)
            .line_height(title * 1.2)
            .font_weight(FontWeight::BOLD)
            .child(SharedString::from(name.to_string()));
        let words = v_flex()
            .absolute()
            .left(dp(20.))
            .right(dp(20.))
            .bottom(dp(BELOW))
            .gap(dp(BETWEEN))
            .when(view.is_some(), |words| words.text_color(white()))
            .child(name)
            .child(self.facts(story.map(|story| story.id), album, cx));
        let buttons = h_flex()
            .absolute()
            .top(dp(ASIDE))
            .left(dp(ASIDE))
            .right(dp(ASIDE))
            .gap(dp(8.))
            .children(self.deeds_of(story, cx));
        let cover = div()
            .relative()
            .size_full()
            .when(view.is_some(), |cover| cover.bg(theme.muted))
            .children(view)
            .child(words)
            .child(buttons);
        div()
            .flex_none()
            .h(high)
            .pt(dp(EDGE))
            .px(dp(EDGE))
            .child(cover)
    }

    /// When it was, how much there is and who has been there.
    fn facts(&self, story: Option<EventId>, album: &Album, cx: &App) -> Div {
        let today = ZonedDateTime::now().date();
        let stop = self.road.middle().filter(|_| story.is_some());
        let days = stop.and_then(|(_, stop)| stop.days_in_words(today));
        let photos: Vec<_> = self.wall_here().photos().collect();
        let count = match photos.is_empty() {
            true => say::NO_PHOTOS.into(),
            false => count(album, &photos),
        };
        let fact = |id: &'static str, words: SharedString| {
            div()
                .id(id)
                .test_support()
                .aria_label(words.clone())
                .flex_none()
                .child(words)
        };
        let who = who(album, story);
        let names: Vec<_> = who.iter().map(|user| self.group.name_of(*user)).collect();
        let faces = h_flex()
            .id("event-who")
            .test_support()
            .aria_label(names.join(", "))
            .flex_none()
            .child(self.faces_of(&who, FACE, cx));
        h_flex()
            .h(dp(FACE + RIM * 2.))
            .gap(dp(14.))
            .overflow_hidden()
            .children(days.map(|days| fact("event-days", days)))
            .child(fact("event-count", count))
            .children((!who.is_empty()).then_some(faces))
    }

    /// One over another, and a number if there are too many.
    pub fn faces_of(&self, who: &[UserId], size: f32, cx: &App) -> Div {
        const MOST: usize = 6;
        let shown = if who.len() > MOST {
            MOST - 1
        } else {
            who.len()
        };
        let faces = who[..shown].iter().enumerate().map(|(at, user)| {
            div()
                .flex_none()
                .when(at > 0, |face| face.ml(dp(-OVER)))
                .p(dp(RIM))
                .rounded_full()
                .bg(look::paper())
                .child(face(self.faces.read(cx).of(*user), size))
        });
        let more = (who.len() > shown).then(|| {
            let more = format!("+{}", who.len() - shown);
            div().ml(dp(6.)).child(more)
        });
        h_flex().flex_none().children(faces).children(more)
    }

    /// What lies on the cover: back on the left, and the rest on the right.
    fn deeds_of(&self, story: Option<&Story>, cx: &Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let is_seen = story.is_some();
        let on_view = |id: &'static str| match is_seen {
            true => solid(id, (look::plate(), white()), cx),
            false => Button::new(id).ghost().active(gives_way),
        };
        let icon = |id: &'static str, icon, what: &'static str| {
            on_view(id)
                .size(dp(BUTTON))
                .p_0()
                .rounded_full()
                .child(Icon::from(icon).size(dp(18.)))
                .accessibility_label(what)
                .tooltip(what)
        };
        let back = on_view("event-back")
            .icon(IconName::ChevronLeft)
            .label(self.way_back())
            .h(dp(BUTTON))
            .px(dp(14.))
            .rounded_full()
            .on_click(cx.listener(|this, _, _, cx| this.go_back(cx)));
        let id = story.map(|story| story.id);
        let save = icon("event-save", IconName::FolderDown, say::SAVE_EVENT).on_click(cx.listener(
            move |_, _, window, cx| {
                files::choose_folder(window, cx, move |this, folder, _, _| {
                    let story = id;
                    let _ = this.commands.send(Command::SaveStory { story, folder });
                });
            },
        ));
        let change = story.filter(|story| self.may_change_event(story)).map(|_| {
            icon("event-change", IconName::Pencil, say::CHANGE_EVENT)
                .on_click(cx.listener(move |this, _, window, cx| this.change_event(id, window, cx)))
        });
        let cover = id.filter(|_| change.is_some()).map(|id| {
            icon("event-cover", IconName::Wallpaper, say::CHANGE_COVER).on_click(
                cx.listener(move |this, _, window, cx| this.choose_cover(id, None, window, cx)),
            )
        });
        let add = solid("add-photos", (theme.primary, theme.primary_foreground), cx)
            .icon(IconName::ImagePlus)
            .label(say::ADD)
            .h(dp(BUTTON))
            .px(dp(16.))
            .on_click(cx.listener(|this, _, window, cx| this.add_photos(vec![], window, cx)));
        let add = (self.group.is_heard() && is_seen).then_some(add);
        let has_photos = self.wall_here().photos().next().is_some();
        let mut deeds = vec![back.into_any_element(), div().flex_1().into_any_element()];
        deeds.extend(has_photos.then(|| save.into_any_element()));
        deeds.extend(cover.map(IntoElement::into_any_element));
        deeds.extend(change.map(IntoElement::into_any_element));
        deeds.extend(add.map(IntoElement::into_any_element));
        deeds
    }

    pub(super) fn may_change_event(&self, story: &Story) -> bool {
        self.group.is_heard() && (story.author == self.group.me || self.may_make())
    }

    fn change_event(&self, story: Option<EventId>, window: &mut Window, cx: &mut App) {
        let stories = self.album.iter().flat_map(|album| &album.stories);
        let Some(story) = { stories }.find(|it| Some(it.id) == story) else {
            return;
        };
        let hour = hour_of(story).unwrap_or(look::outside(cx).1);
        let asked = Asked {
            story: Some(story.id),
            card: story.card.clone(),
            usual: (place_of(story), hour),
        };
        Carding::ask(self.commands.clone(), asked, window, cx);
    }

    /// The place is the one that the fewest events have.
    pub fn ask_for_event(&self, window: &mut Window, cx: &mut App) {
        let stories = self.album.iter().flat_map(|album| &album.stories);
        let places: Vec<_> = stories.map(|story| place_of(story).number()).collect();
        let place = signs::rarest(Place::Sea.number(), signs::places(), &places);
        let place = signs::nth(&Place::ALL, place).unwrap_or(Place::Sea);
        let asked = Asked {
            story: None,
            card: StoryCard::default(),
            usual: (place, Hour::now()),
        };
        Carding::ask(self.commands.clone(), asked, window, cx);
    }
}
