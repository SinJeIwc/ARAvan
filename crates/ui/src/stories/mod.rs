//! The shared album. Every event is a stop on the road of the caravan, so it
//! lies right on the landscape.

mod days;
mod fix;
mod wall;
pub mod when;

use std::collections::HashMap;
use std::sync::Arc;

use aravan_protocol::{BlobHash, ChannelId, EventId, Right, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, Entity, EventEmitter, FontWeight, Pixels, RenderImage,
    SharedString, Subscription, Window, canvas, div, px,
};
use jiff::ZonedDateTime;
use tokio::sync::mpsc::UnboundedSender;

use self::fix::Fixing;
use self::wall::{Part, Wall};
use crate::board::Ask;
use crate::faces::Faces;
use crate::link::{Album, Command, Delivery, File, Group, Photo, Update};
use crate::look::{self, Look as _, dp, gives_way, solid};
use crate::pictures::{Pictures, small_of};
use crate::scene::{Garland, Landscape};
use crate::words::{group, stories as say};

pub enum Event {
    /// Show this photo over the whole window. The others are around it, see
    /// [`Stories::in_order`].
    View(EventId),
}

pub struct Stories {
    commands: UnboundedSender<Command>,
    landscape: Entity<Landscape>,
    faces: Entity<Faces>,
    pictures: Entity<Pictures>,
    group: Group,
    album: Option<Arc<Album>>,
    wall: Wall,
    deliveries: HashMap<BlobHash, Delivery>,
    /// Who has these films, as far as those who are online know. `None` until
    /// they have answered.
    keepers: HashMap<BlobHash, Option<Vec<UserId>>>,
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
            wall: Wall::default(),
            deliveries: HashMap::new(),
            keepers: HashMap::new(),
            is_open: false,
            lively: false,
            _watching: watching,
        }
    }

    pub fn regroup(&mut self, group: Group, cx: &mut Context<Self>) {
        self.group = group;
        cx.notify();
    }

    pub fn tell(&mut self, album: Option<Arc<Album>>, cx: &mut Context<Self>) {
        self.album = album;
        match &self.album {
            Some(album) => self.wall.fill(everything(album), album),
            None => self.close(cx),
        }
        cx.notify();
    }

    pub fn hear(&mut self, update: &Update, cx: &mut Context<Self>) {
        match update {
            Update::Files(files) => {
                for (file, delivery) in files {
                    let old = self.deliveries.insert(*file, *delivery);
                    if old != Some(*delivery) && *delivery == Delivery::Here {
                        // We have it as well now.
                        self.keepers.remove(file);
                    }
                }
            }
            Update::Seen { picture, bytes } => {
                let (picture, bytes) = (*picture, bytes.clone());
                return self
                    .pictures
                    .update(cx, |all, cx| all.come(picture, bytes, cx));
            }
            Update::Keepers { file, by } => {
                self.keepers.insert(*file, Some(by.clone()));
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
        self.is_open = self.album.is_some();
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.is_open = false;
        self.lively = false;
        self.keepers.clear();
        self.pictures.update(cx, Pictures::forget_all);
        self.landscape
            .update(cx, |landscape, cx| landscape.title(None, cx));
        cx.notify();
    }

    fn may_make(&self) -> bool {
        self.group.is_heard() && self.group.may(Right::MakeStories)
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
        let photos = self.wall.photos();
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
        let commands = &self.commands;
        let known = self.keepers.entry(film).or_insert_with(|| {
            let _ = commands.send(Command::AskKeepers(film));
            None
        });
        known.as_deref()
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

    fn may_change(&self, photo: &Photo) -> bool {
        self.group.is_heard()
            && (photo.author == self.group.me || self.group.may(Right::MakeStories))
    }

    fn may_delete(&self, photo: &Photo) -> bool {
        self.group.is_heard() && (photo.author == self.group.me || self.group.may(Right::Clean))
    }

    /// This one and the same of the friends in the same event, which nobody
    /// sees beside it.
    fn copies(&self, photo: &Photo, may: fn(&Self, &Photo) -> bool) -> Vec<EventId> {
        let photos = self.album.iter().flat_map(|album| &album.photos);
        let copies = photos.filter(|copy| {
            let is_same = (copy.file.hash, copy.story) == (photo.file.hash, photo.story);
            is_same && may(self, copy)
        });
        copies.map(|copy| copy.id).collect()
    }

    /// What can be done with this photo: whether it can be changed, and whether
    /// it can be deleted.
    pub fn deeds(&self, photo: &Photo) -> (bool, bool) {
        (self.may_change(photo), self.may_delete(photo))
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
            self.copies(photo, Self::may_change),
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
        let (commands, photos) = (self.commands.clone(), self.copies(photo, Self::may_delete));
        let ask = Ask {
            icon: IconName::Trash,
            title: say::delete_photo_ask(photo.file.plays()).into(),
            about: say::DELETE_PHOTO_ABOUT.into(),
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

    fn new_story(&self, cx: &App) -> Option<Button> {
        let air = look::air(cx);
        let paint = air.button(cx).color(air.hover).foreground(air.text);
        let button = Button::new("new-story")
            .active(gives_way)
            .custom(paint)
            .bg(air.hover)
            .icon(IconName::Plus)
            .label(say::EVENT)
            .h(dp(38.))
            .px(dp(16.));
        self.may_make().then_some(button)
    }

    fn add(&self, cx: &App) -> Option<Button> {
        let air = look::air(cx);
        let button = solid("add-photos", (air.accent, air.on_accent), cx)
            .icon(IconName::ImagePlus)
            .label(say::ADD)
            .h(dp(38.))
            .px(dp(16.));
        self.group.is_heard().then_some(button)
    }

    fn head(&self, album: &Album, cx: &App) -> Div {
        let air = look::air(cx);
        let films = album.photos.iter().filter(|photo| photo.file.plays());
        let films = films.count();
        let all = album.photos.len();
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
            .children((all > 0).then(|| say::count(all - films, films)));
        let buttons = h_flex()
            .flex_none()
            .gap(dp(8.))
            .children(self.new_story(cx))
            .children(self.add(cx));
        h_flex()
            .relative()
            .flex_none()
            .h(dp(62.))
            .px(dp(16.))
            .gap(dp(16.))
            .child(self.measure())
            .child(title)
            .child(count)
            .children((all > 0).then_some(buttons))
    }

    /// Nobody has put anything here yet.
    fn invitation(&self, cx: &App) -> AnyElement {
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
                    .children(self.new_story(cx))
                    .children(self.add(cx)),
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

/// By days, the last one first: people come to see what is new.
fn everything(album: &Album) -> Vec<Part> {
    let today = ZonedDateTime::now().date();
    let mut days = days::days(album, |_| true);
    let known = days.iter().filter(|day| day.day.is_some()).count();
    days[..known].reverse();
    let parts = days.into_iter().map(|day| {
        let date = day.day.and_then(when::date_of);
        let mut names: Vec<&str> = vec![];
        for photo in &day.photos {
            let story = album.photos[*photo].story;
            let story = album.stories.iter().find(|it| Some(it.id) == story);
            let name = story.map(|story| &*story.card.name);
            if let Some(name) = name.filter(|name| !names.contains(name)) {
                names.push(name);
            }
        }
        Part {
            title: date
                .map_or_else(|| say::NO_DATE.into(), |date| when::title(date, today))
                .into(),
            about: names.join(", ").into(),
            is_lost: date.is_none(),
            photos: day.photos,
        }
    });
    parts.collect()
}

impl Render for Stories {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(album) = self.album.clone() else {
            return div();
        };
        self.pictures.update(cx, |all, _| all.begin_frame(window));
        let is_empty = album.stories.is_empty() && album.photos.is_empty();
        self.lively = is_empty;
        let inside = match is_empty {
            true => self.invitation(cx),
            false => {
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
        div().size_full().child(
            v_flex()
                .id("album")
                .test_support()
                .aria_label(say::STORIES)
                .size_full()
                .text_color(look::air(cx).text)
                .child(self.head(&album, cx))
                .child(inside),
        )
    }
}
