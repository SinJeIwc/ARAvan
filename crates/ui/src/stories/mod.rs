//! The shared album. Every event is a stop on the road of the caravan, so it
//! lies right on the landscape.

mod adding;
mod arrange;
mod card;
mod cover;
mod days;
mod event;
mod fix;
mod months;
mod pile;
mod road;
mod signs;
mod wall;
pub mod when;

pub use pile::{PAPER, PICTURE as PRINT};

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use aravan_protocol::{BlobHash, ChannelId, EventId, Right, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, Entity, EventEmitter, ExternalPaths, FontWeight, Pixels,
    RenderImage, SharedString, Size, Subscription, WeakEntity, Window, canvas, div, px,
};
use jiff::ZonedDateTime;
use jiff::civil::Date;
use tokio::sync::mpsc::UnboundedSender;

use self::adding::{Known, Sorting};
use self::cover::Covering;
use self::fix::Fixing;
use self::road::Road;
use self::wall::{About, Link, Part, Wall};
use crate::board::Ask;
use crate::controls::Choice;
use crate::faces::Faces;
use crate::group::drop_here;
use crate::link::{Adding, Album, Command, Delivery, File, Group, Photo, Update};
use crate::look::{self, Look as _, dp, gives_way, solid};
use crate::pictures::{Pictures, small_of};
use crate::scene::{Garland, Hour, Landscape, Place};
use crate::words::{group, stories as say};

pub enum Event {
    /// Show this photo over the whole window. The others are around it, see
    /// [`Stories::in_order`].
    View(EventId),
}

/// How high the bar at the top is, in points.
const HEAD: f32 = 62.;

/// What is before the eyes.
#[derive(Clone, Copy, PartialEq)]
enum View {
    Road,
    All,
    /// `None` is for those that belong nowhere.
    Event(Option<EventId>),
}

pub struct Stories {
    commands: UnboundedSender<Command>,
    landscape: Entity<Landscape>,
    faces: Entity<Faces>,
    pictures: Entity<Pictures>,
    group: Group,
    album: Option<Arc<Album>>,
    view: View,
    /// Where the way back from an event leads to.
    home: View,
    road: Road,
    /// How large all of this is, as soon as it has been drawn once.
    room: Option<Size<Pixels>>,
    /// With everything on it, scrolled to where the person has left it.
    all: Wall,
    /// With the photos of the open event.
    inside: Wall,
    deliveries: HashMap<BlobHash, Delivery>,
    /// Who has these films, as far as those who are online know.
    keepers: HashMap<BlobHash, Vec<UserId>>,
    /// Those that they have been asked about.
    asked: HashSet<BlobHash>,
    /// The dialog where photos are sorted, while it is open.
    sorting: WeakEntity<Sorting>,
    /// The one where a cover is chosen.
    covering: WeakEntity<Covering>,
    /// The batches that are on their way.
    adding: Option<Adding>,
    /// They are in the middle of the window, unless the settings lie there.
    is_open: bool,
    /// Something is drawn that moves together with the landscape.
    lively: bool,
    _watching: [Subscription; 3],
}

impl EventEmitter<Event> for Stories {}

impl Stories {
    pub fn new(
        commands: UnboundedSender<Command>,
        group: Group,
        landscape: Entity<Landscape>,
        faces: Entity<Faces>,
        cx: &mut Context<Self>,
    ) -> Stories {
        let pictures = cx.new(|_| Pictures::new(commands.clone()));
        let watching = [
            cx.observe(&landscape, |this: &mut Self, _, cx| {
                if this.lively {
                    cx.notify();
                }
            }),
            cx.observe(&faces, |_, _, cx| cx.notify()),
            cx.observe(&pictures, |_, _, cx| cx.notify()),
        ];
        Stories {
            commands,
            landscape,
            faces,
            pictures,
            group,
            album: None,
            view: View::Road,
            home: View::Road,
            road: Road::default(),
            room: None,
            all: Wall::default(),
            inside: Wall::default(),
            deliveries: HashMap::new(),
            keepers: HashMap::new(),
            asked: HashSet::new(),
            sorting: WeakEntity::new_invalid(),
            covering: WeakEntity::new_invalid(),
            adding: None,
            is_open: false,
            lively: false,
            _watching: watching,
        }
    }

    pub fn regroup(&mut self, group: Group, cx: &mut Context<Self>) {
        let online = |group: &Group| -> Vec<UserId> {
            let online = group.people.iter().filter(|person| person.online);
            online.map(|person| person.id).collect()
        };
        if online(&self.group) != online(&group) {
            // What the others have said is shown until they say it again.
            self.asked.clear();
        }
        self.group = group;
        cx.notify();
    }

    pub fn tell(&mut self, album: Option<Arc<Album>>, window: &mut Window, cx: &mut Context<Self>) {
        self.album = album;
        if self.album.is_none() {
            self.close(cx);
        }
        if let View::Event(story) = self.view
            && !self.has(story)
        {
            self.view = self.home;
        }
        self.fill();
        let places = self.places(None);
        let _ = self.sorting.update(cx, |sorting, cx| {
            sorting.retell(places, window, cx);
        });
        cx.notify();
    }

    /// Without events there is no road.
    fn view(&self) -> View {
        match self.view {
            View::Road if self.road.is_empty() => View::All,
            view => view,
        }
    }

    /// Whether there is such an event, or photos that belong nowhere.
    pub fn has(&self, story: Option<EventId>) -> bool {
        self.album.as_ref().is_some_and(|album| match story {
            Some(_) => album.stories.iter().any(|it| Some(it.id) == story),
            None => album.photos.iter().any(|photo| photo.story.is_none()),
        })
    }

    fn fill(&mut self) {
        let Some(album) = &self.album else {
            return;
        };
        self.road.fill(album);
        match self.view() {
            View::Road => {}
            View::All => self.all.fill(everything(album), album),
            View::Event(story) => self.inside.fill(event::by_days(album, story), album),
        }
    }

    fn wall_here(&self) -> &Wall {
        match self.view {
            View::Event(_) => &self.inside,
            _ => &self.all,
        }
    }

    fn wall_here_mut(&mut self) -> &mut Wall {
        match self.view {
            View::Event(_) => &mut self.inside,
            _ => &mut self.all,
        }
    }

    fn show(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        self.fill();
        cx.notify();
    }

    pub fn open_event(&mut self, story: Option<EventId>, cx: &mut Context<Self>) {
        if self.has(story) {
            // The way back is to where this event is on the road.
            if let Some(story) = story {
                self.road.go_to(story);
            }
            self.inside = Wall::default();
            self.show(View::Event(story), cx);
        }
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        self.show(self.home, cx);
    }

    fn way_back(&self) -> &'static str {
        match self.home {
            View::Road if !self.road.is_empty() => say::TO_ROAD,
            _ => say::TO_ALL,
        }
    }

    /// `false` if this key means nothing here.
    pub fn press(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        match (self.view(), key) {
            (View::Event(_), "escape") => self.go_back(cx),
            (View::Road, key) => return self.walk_by_key(key, cx),
            _ => return false,
        }
        true
    }

    /// What is outside the window, with the hour if the event has its own, and
    /// which stop on the road it is.
    pub fn spot(&self) -> (Place, Option<Hour>, usize) {
        let is_far = matches!(self.view(), View::All | View::Event(None));
        let here = self.album.as_ref().filter(|_| !is_far).and_then(|album| {
            let (at, stop) = self.road.middle()?;
            let story = &album.stories[stop.story];
            Some((event::place_of(story), event::hour_of(story), at + 1))
        });
        here.unwrap_or((Place::Dunes, None, 0))
    }

    pub fn hear(&mut self, update: &Update, window: &mut Window, cx: &mut Context<Self>) {
        match update {
            Update::Shots { shots, left } => {
                let _ = self.sorting.update(cx, |sorting, cx| {
                    sorting.come(shots, *left, window, cx);
                });
                return;
            }
            Update::Space(space) => {
                let _ = { &self.sorting }.update(cx, |it, cx| it.washes(space.washes, cx));
                return;
            }
            Update::Adding(adding) => {
                self.adding = Some(adding.clone()).filter(|adding| !adding.is_over());
            }
            Update::Files(files) => {
                for (file, delivery) in files {
                    let old = self.deliveries.insert(*file, *delivery);
                    if old != Some(*delivery) && *delivery == Delivery::Here {
                        // We have it as well now.
                        self.keepers.remove(file);
                        self.asked.remove(file);
                    }
                }
            }
            Update::Seen { picture, bytes } => {
                let (picture, bytes) = (*picture, bytes.clone());
                if let Some(bytes) = bytes.clone() {
                    let _ = self.covering.update(cx, |covering, cx| {
                        covering.come(picture, bytes, window, cx);
                    });
                }
                return self
                    .pictures
                    .update(cx, |all, cx| all.come(picture, bytes, cx));
            }
            Update::Keepers { file, by } => {
                self.keepers.insert(*file, by.clone());
            }
            _ => return,
        }
        cx.notify();
    }

    pub fn album(&self) -> Option<&Arc<Album>> {
        self.album.as_ref()
    }

    /// The channel of the album, if this is it.
    pub fn is_here(&self, channel: ChannelId) -> bool {
        self.album.as_ref().map(|album| album.channel) == Some(channel)
    }

    /// The channel that is being read, if they are open.
    pub fn shown(&self) -> Option<ChannelId> {
        let album = self.album.as_ref().filter(|_| self.is_open)?;
        Some(album.channel)
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        if !self.is_open {
            self.home = View::Road;
            self.road.go_to_the_end();
        }
        self.is_open = self.album.is_some();
        self.go_back(cx);
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.is_open = false;
        self.lively = false;
        self.keepers.clear();
        self.asked.clear();
        self.pictures.update(cx, Pictures::forget_all);
        self.road.piles.forget(cx);
        self.landscape
            .update(cx, |landscape, cx| landscape.title(None, cx));
        cx.notify();
    }

    fn may_make(&self) -> bool {
        self.group.is_heard() && self.group.may(Right::MakeStories)
    }

    // ---------- adding ----------

    /// Where photos may go.
    fn places(&self, into: Option<EventId>) -> adding::Album {
        let Some(album) = &self.album else {
            return adding::Album::default();
        };
        let known = self.road.stops().map(|stop| Known {
            id: stop.id,
            name: album.stories[stop.story].card.name.clone().into(),
            days: stop.days,
            stretches: stop.stretches.clone(),
        });
        adding::Album {
            stories: known.collect(),
            may_make: self.may_make(),
            into,
        }
    }

    /// Asks where they go. Without files it asks for them first.
    pub fn add_photos(&mut self, files: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.takes_photos() {
            return;
        }
        let into = match self.view {
            View::Event(story) => story,
            _ => None,
        };
        let sorting = self.sort(into, window, cx);
        if !files.is_empty() {
            sorting.update(cx, |sorting, cx| sorting.examine(files, cx));
        }
    }

    /// The same for a picture that somebody has sent to the chat.
    pub fn add_file(&mut self, file: &File, window: &mut Window, cx: &mut Context<Self>) {
        if self.takes_photos() {
            self.sort(None, window, cx);
            let (file, name) = (file.hash, file.name.clone());
            let _ = self.commands.send(Command::ExamineFile { file, name });
        }
    }

    /// There is an album, and this person may put something into it.
    pub fn takes_photos(&self) -> bool {
        self.group.is_heard() && self.album.is_some()
    }

    fn sort(
        &mut self,
        into: Option<EventId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Sorting> {
        let sorting = Sorting::ask(self.commands.clone(), self.places(into), window, cx);
        self.sorting = sorting.downgrade();
        sorting
    }

    // ---------- photos ----------

    pub fn photo(&self, photo: EventId) -> Option<&Photo> {
        let photos = &self.album.as_ref()?.photos;
        photos.iter().find(|known| known.id == photo)
    }

    /// Those that are before the eyes, as they go one after another.
    pub fn in_order(&self) -> Vec<Photo> {
        let Some(album) = &self.album else {
            return vec![];
        };
        let photos = self.wall_here().photos();
        photos.map(|photo| album.photos[photo].clone()).collect()
    }

    pub fn story_name(&self, story: Option<EventId>) -> Option<&str> {
        let mut stories = self.album.as_ref()?.stories.iter();
        let story = stories.find(|known| Some(known.id) == story)?;
        Some(&story.card.name)
    }

    fn delivery(&self, file: BlobHash) -> Delivery {
        let delivery = self.deliveries.get(&file).copied();
        delivery.unwrap_or(Delivery::Waiting)
    }

    /// The small picture, if it has come.
    pub fn small(&self, file: &File, cx: &mut App) -> Option<Arc<RenderImage>> {
        let small = small_of(file)?;
        self.pictures.update(cx, |all, _| all.show(small)).image()
    }

    /// Who of those that are online keeps this film. The first time they are
    /// asked, and the answer comes later.
    pub fn keepers(&mut self, film: BlobHash) -> Option<&[UserId]> {
        if self.asked.insert(film) {
            let _ = self.commands.send(Command::AskKeepers(film));
        }
        self.keepers.get(&film).map(Vec::as_slice)
    }

    /// The only one who has this film.
    pub fn only(&mut self, photo: &Photo) -> Option<SharedString> {
        if !photo.file.plays() {
            // The others come to everybody by themselves.
            return None;
        }
        let film = photo.file.hash;
        let is_here = self.delivery(film) == Delivery::Here;
        let only = match (is_here, self.keepers(film)?) {
            (true, []) => return Some(say::ONLY_YOU.into()),
            (false, [only]) => *only,
            _ => return None,
        };
        Some(say::only(&self.group.name_of(only)).into())
    }

    fn may_change(&self, author: UserId) -> bool {
        self.group.is_heard() && (author == self.group.me || self.group.may(Right::MakeStories))
    }

    fn may_delete(&self, author: UserId) -> bool {
        self.group.is_heard() && (author == self.group.me || self.group.may(Right::Clean))
    }

    /// Those of this photo and its copies that we may touch.
    fn ours(&self, photo: &Photo, may: fn(&Self, UserId) -> bool) -> Vec<EventId> {
        let all = std::iter::once((photo.id, photo.author));
        let all = all.chain(photo.copies.iter().copied());
        let ours = all.filter(|(_, author)| may(self, *author));
        ours.map(|(id, _)| id).collect()
    }

    /// What can be done with this photo: whether it can be changed, and whether
    /// it can be deleted. Another date of a copy that nobody sees would change
    /// nothing.
    pub fn deeds(&self, photo: &Photo) -> (bool, bool) {
        let deleted = self.ours(photo, Self::may_delete);
        (self.may_change(photo.author), !deleted.is_empty())
    }

    pub fn fix(&self, photo: EventId, window: &mut Window, cx: &mut App) {
        let (Some(album), Some(photo)) = (&self.album, self.photo(photo)) else {
            return;
        };
        let road = days::road(album).into_iter().rev();
        let stories = road.map(|stop| {
            let story = &album.stories[stop.story];
            (Some(story.id), story.card.name.clone().into())
        });
        let nowhere = (None, SharedString::from(say::WITHOUT));
        Fixing::ask(
            self.commands.clone(),
            self.ours(photo, Self::may_change),
            (photo.taken, photo.story),
            std::iter::once(nowhere).chain(stories).collect(),
            window,
            cx,
        );
    }

    pub fn ask_to_delete(&self, photo: EventId, window: &mut Window, cx: &mut App) {
        let Some(photo) = self.photo(photo) else {
            return;
        };
        let (commands, photos) = (self.commands.clone(), self.ours(photo, Self::may_delete));
        let about = match photos.len() <= photo.copies.len() {
            true => say::DELETE_COPY_ABOUT,
            false => say::DELETE_PHOTO_ABOUT,
        };
        let ask = Ask {
            icon: IconName::Trash,
            title: say::delete_photo_ask(photo.file.plays()).into(),
            about: about.into(),
            yes: group::DELETE,
            no: None,
            bad: true,
        };
        let delete = move |_: &mut Window, _: &mut App| {
            let _ = commands.send(Command::DeletePhotos(photos.clone()));
        };
        ask.ask(delete, window, cx);
    }

    // ---------- the screen ----------

    fn see_the_room(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let stories = cx.weak_entity();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let (stories, room) = (stories.clone(), bounds.size);
            // While the window is being drawn, nothing can ask to be redrawn.
            cx.defer(move |cx| {
                let _ = stories.update(cx, |this, cx| {
                    if this.room != Some(room) {
                        this.room = Some(room);
                        cx.notify();
                    }
                });
            });
        };
        canvas(measure, |_, _, _, _| ()).absolute().inset(px(0.))
    }

    /// Words lie right on the landscape, and it has to know where.
    fn measure(&self) -> impl IntoElement + use<> {
        let landscape = self.landscape.clone();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            // While the window is being drawn, nothing can ask to be redrawn.
            cx.defer(move |cx| {
                landscape.update(cx, |landscape, cx| landscape.title(Some(bounds), cx));
            });
        };
        canvas(measure, |_, _, _, _| ()).absolute().inset(px(0.))
    }

    fn new_story(&self, is_short: bool, cx: &Context<Self>) -> Option<Button> {
        let air = look::air(cx);
        let paint = air.button(cx).color(air.hover).foreground(air.text);
        let button = Button::new("new-story")
            .active(gives_way)
            .custom(paint)
            .bg(air.hover)
            .icon(IconName::Plus)
            .on_click(cx.listener(|this, _, window, cx| this.ask_for_event(window, cx)));
        self.may_make()
            .then(|| worded(button, say::EVENT, is_short))
    }

    fn add(&self, is_short: bool, cx: &Context<Self>) -> Option<Button> {
        let air = look::air(cx);
        let button = solid("add-photos", (air.accent, air.on_accent), cx)
            .icon(IconName::ImagePlus)
            .on_click(cx.listener(|this, _, window, cx| this.add_photos(vec![], window, cx)));
        self.group
            .is_heard()
            .then(|| worded(button, say::ADD, is_short))
    }

    /// The road or all photos.
    fn views(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let choose = cx.listener(|this, view: &View, _, cx| {
            this.home = *view;
            this.show(*view, cx);
        });
        let views = Choice::new(
            "stories-view",
            say::VIEW,
            self.view(),
            [View::Road, View::All],
            |view| match view {
                View::Road => say::ROAD,
                _ => say::ALL,
            },
            move |view, window, cx| choose(&view, window, cx),
        );
        let theme = cx.theme();
        let (back, round) = (theme.panel(), theme.radius);
        // They look the way they do on a sheet, so they lie on a small one.
        div()
            .flex_none()
            .w(dp(212.))
            .rounded(round)
            .bg(back)
            .child(views.segments(window, cx))
            .into_any_element()
    }

    fn head(
        &self,
        album: &Album,
        room: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let has_road = !self.road.is_empty();
        let views = has_road.then(|| self.views(window, cx));
        let wide = room.width / dp(1.).to_pixels(window.rem_size());
        // All that is written here needs that much.
        let (is_short, is_narrow) = (wide < 810., wide < 520.);
        let air = look::air(cx);
        let films = album.photos.iter().filter(|photo| photo.file.plays());
        let films = films.count();
        let all = album.photos.len();
        let has_count = !is_short || !has_road;
        let title = div()
            .flex_none()
            .text_size(dp(24.))
            .line_height(dp(32.))
            .font_weight(FontWeight::BOLD)
            .child(say::STORIES);
        let count = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_color(air.muted)
            .children((all > 0 && has_count).then(|| say::count(all - films, films)));
        let buttons = h_flex()
            .flex_none()
            .gap(dp(8.))
            .children(self.new_story(is_short, cx))
            .children(self.add(is_narrow, cx));
        h_flex()
            .relative()
            .flex_none()
            .h(dp(HEAD))
            .px(dp(16.))
            .gap(dp(16.))
            .child(self.measure())
            .children((!is_narrow || !has_road).then_some(title))
            .children(views)
            .child(count)
            .children((all > 0).then_some(buttons))
    }

    /// Nobody has put anything here yet.
    fn invitation(&self, cx: &Context<Self>) -> AnyElement {
        let landscape = self.landscape.read(cx);
        let garland = div()
            .w_full()
            .h(dp(120.))
            .child(Garland::new(landscape.time() as f32));
        let words = v_flex()
            .w(dp(460.))
            .max_w_full()
            .items_center()
            .gap(dp(8.))
            .p(dp(26.))
            .rounded(dp(24.))
            .bg(look::plate())
            .text_center()
            .child(
                div()
                    .text_size(dp(21.))
                    .line_height(dp(28.))
                    .font_weight(FontWeight::BOLD)
                    .child(say::EMPTY),
            )
            .child(
                div()
                    .line_height(dp(22.))
                    .text_color(look::air(cx).muted)
                    .child(say::EMPTY_ABOUT),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_center()
                    .pt(dp(10.))
                    .gap(dp(8.))
                    .children(self.new_story(false, cx))
                    .children(self.add(false, cx)),
            );
        v_flex()
            .id("album-empty")
            .test_support()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .items_center()
            .child(garland)
            .child(div().flex_1())
            .child(words.flex_none())
            .child(div().flex_1())
            .child(div().flex_1())
            .into_any_element()
    }
}

/// A button of the header. In a narrow window there is only its icon.
fn worded(button: Button, words: &'static str, is_short: bool) -> Button {
    let button = button.h(dp(38.));
    match is_short {
        true => button
            .w(dp(42.))
            .p_0()
            .accessibility_label(words)
            .tooltip(words),
        false => button.label(words).px(dp(16.)),
    }
}

/// By days, the last one first: people come to see what is new.
fn everything(album: &Album) -> Vec<Part> {
    let today = ZonedDateTime::now().date();
    let mut days = days::days(album, |_| true);
    let known = days.iter().filter(|day| day.day.is_some()).count();
    days[..known].reverse();
    let mut number = 0;
    let parts = days.into_iter().map(|day| {
        let date = day.day.and_then(when::date_of);
        let mut links: Vec<Link> = vec![];
        for photo in &day.photos {
            let story = album.photos[*photo].story;
            if links.iter().any(|link| link.story == story) {
                continue;
            }
            let known = album.stories.iter().find(|it| Some(it.id) == story);
            let name = known.map_or(say::WITHOUT, |story| &*story.card.name);
            links.push(Link {
                number,
                story,
                name: name.to_string().into(),
            });
            number += 1;
        }
        Part {
            title: title(date, today),
            about: About::Stories(links),
            is_lost: date.is_none(),
            photos: day.photos,
        }
    });
    parts.collect()
}

fn title(day: Option<Date>, today: Date) -> SharedString {
    match day {
        Some(day) => when::title(day, today).into(),
        None => say::NO_DATE.into(),
    }
}

impl Render for Stories {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(album) = self.album.clone() else {
            return div();
        };
        self.pictures.update(cx, |all, _| all.begin_frame(window));
        let is_empty = album.stories.is_empty() && album.photos.is_empty();
        self.lively = is_empty;
        let is_heard = self.group.is_heard();
        let sign = (IconName::ImagePlus, say::DROP_TO_ADD);
        let drop_here = is_heard.then(|| {
            let finery = self.faces.read(cx).finery();
            drop_here("album", sign, finery, cx)
        });
        let all = v_flex()
            .id("album")
            .test_support()
            .aria_label(say::STORIES)
            .group("album")
            .relative()
            .size_full()
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                this.add_photos(files.paths().to_vec(), window, cx);
            }));
        let on_the_way = self.on_the_way(cx);
        if let View::Event(story) = self.view {
            // Nothing is written right on the landscape here.
            self.landscape
                .update(cx, |landscape, cx| landscape.title(None, cx));
            let event = self.event(story, &album, window, cx);
            let all = all.child(event).children(on_the_way).children(drop_here);
            return div().size_full().child(all);
        }
        let room = self.room.unwrap_or_else(|| window.viewport_size());
        let inside = match (is_empty, self.view()) {
            (true, _) => self.invitation(cx),
            (_, View::Road) => self.road(&album, room, window, cx),
            _ => {
                let theme = cx.theme();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .rounded_t(theme.radius_lg)
                    .overflow_hidden()
                    .bg(theme.panel())
                    .text_color(theme.foreground)
                    .child(self.wall(cx))
                    .into_any_element()
            }
        };
        let inside = v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .child(self.see_the_room(cx))
            .child(inside);
        div().size_full().child(
            all.text_color(look::air(cx).text)
                .child(self.head(&album, room, window, cx))
                .children(self.notes(&album, cx))
                .child(inside)
                .children(on_the_way)
                .children(drop_here),
        )
    }
}
