//! Chooses what lies above everything else in the pile of an event: one of its
//! photos or any picture from this computer, and which part of it.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use aravan_protocol::{BlobHash, EventId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, RenderImage, Role, ScrollHandle, Subscription, Task, Window, div,
    img, point, px,
};
use image::ImageFormat;
use tokio::sync::mpsc::UnboundedSender;

use super::road::best;
use super::{Stories, event, when};
use crate::board::{Board, Sign, about, board, body, button, cancel, foot, show};
use crate::crop::{Crop, Frame, Piece, Source};
use crate::files;
use crate::link::{Album, Command, Delivery, File, NewCover, Photo, Story};
use crate::look::{self, dp};
use crate::pictures::{Pictures, Shown, small_of};
use crate::words::stories as say;

/// What is in the frame.
#[derive(Clone, Copy, PartialEq)]
enum Chosen {
    /// One of the event, by its place in the strip.
    Photo(usize),
    /// From this computer, or the cover that was made of such a picture.
    Other,
}

struct Offered {
    id: EventId,
    file: File,
    small: BlobHash,
    label: String,
    is_here: bool,
}

pub struct Covering {
    commands: UnboundedSender<Command>,
    story: EventId,
    photos: Vec<Offered>,
    has_own: bool,
    chosen: Option<Chosen>,
    /// It stands in the frame until there is something better.
    awaited: Option<BlobHash>,
    pictures: Entity<Pictures>,
    crop: Entity<Crop>,
    /// Those in the strip.
    tiny: HashMap<BlobHash, Arc<RenderImage>>,
    strip: ScrollHandle,
    /// Reads the photo itself or a file from this computer.
    reading: Option<Task<()>>,
    /// The person waits for the second one.
    opening: bool,
    _watching: [Subscription; 2],
}

const WIDE: f32 = 640.;
/// Everything in the dialog except for the picture, and what is above it.
const AROUND: f32 = 480.;
/// One photo in the strip, and what is between two of them.
const HIGH: f32 = 60.;
const TILE: f32 = 84.;
const GAP: f32 = 8.;
/// The button before the strip.
const OWN: f32 = 116.;

impl Stories {
    pub(super) fn story(&self, story: EventId) -> Option<&Story> {
        let mut stories = self.album.as_ref()?.stories.iter();
        stories.find(|known| known.id == story)
    }

    /// Whether this photo may become a cover: only in its own event.
    pub fn may_cover(&self, photo: &Photo) -> bool {
        let story = photo.story.and_then(|story| self.story(story));
        small_of(&photo.file).is_some() && story.is_some_and(|it| self.may_change_event(it))
    }

    /// `photo` is the one to begin with.
    pub fn choose_cover(
        &mut self,
        story: EventId,
        photo: Option<EventId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(album), Some(story)) = (self.album.clone(), self.story(story).cloned()) else {
            return;
        };
        let covering = cx.new(|cx| Covering::new(self, &album, &story, window, cx));
        covering.update(cx, |it, cx| it.begin(&album, &story, photo, window, cx));
        self.covering = covering.downgrade();
        show(covering, |_| (), window, cx);
    }
}

impl Covering {
    fn new(
        stories: &Stories,
        album: &Album,
        story: &Story,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Covering {
        let today = jiff::ZonedDateTime::now().date();
        let of_event = event::by_days(album, Some(story.id)).into_iter();
        let photos = of_event.flat_map(|day| day.photos).filter_map(|n| {
            let photo = &album.photos[n];
            let when = when::moment(photo.taken, today);
            Some(Offered {
                id: photo.id,
                small: small_of(&photo.file)?,
                label: say::shot(&stories.group.name_of(photo.author), when.as_deref()),
                is_here: stories.delivery(photo.file.hash) == Delivery::Here,
                file: photo.file.clone(),
            })
        });
        let crop = cx.new(|cx| Crop::new(Frame::Print, AROUND, cx));
        let watching = [
            cx.observe(&crop, |_, _, cx| cx.notify()),
            cx.observe_in(&stories.pictures, window, |this, _, window, cx| {
                this.look(window, cx);
                cx.notify();
            }),
        ];
        cx.on_release(|this, cx| {
            for image in std::mem::take(&mut this.tiny).into_values() {
                // Not right now: the window may be busy with this very change.
                cx.defer(move |cx| cx.drop_image(image, None));
            }
        })
        .detach();
        Covering {
            commands: stories.commands.clone(),
            story: story.id,
            photos: photos.collect(),
            has_own: story.cover.is_some(),
            chosen: None,
            awaited: None,
            pictures: stories.pictures.clone(),
            crop,
            tiny: HashMap::new(),
            strip: ScrollHandle::new(),
            reading: None,
            opening: false,
            _watching: watching,
        }
    }

    /// With this photo, or with what is on the cover now.
    fn begin(
        &mut self,
        album: &Album,
        story: &Story,
        photo: Option<EventId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = |photo| self.photos.iter().position(|it| it.id == photo);
        let cover = story.cover;
        let photo = photo.or(cover.and_then(|cover| cover.photo));
        let chosen = photo.and_then(place);
        if chosen.is_none()
            && let Some(cover) = cover
        {
            (self.chosen, self.awaited) = (Some(Chosen::Other), Some(cover.picture));
            return self.look(window, cx);
        }
        let usual = || {
            let first = *best(album, story.id, None).first()?;
            self.photos.iter().position(|it| it.small == first)
        };
        if let Some(chosen) = chosen.or_else(usual) {
            let step = f32::from(self.step(window));
            let seen = f32::from(self.seen(window));
            let left = (chosen as f32 + 0.5) * step - seen / 2.;
            let most = (self.photos.len() as f32 * step - seen).max(0.);
            let left = left.clamp(0., most);
            self.strip.set_offset(point(px(-left), px(0.)));
            self.choose(chosen, window, cx);
        }
    }

    fn choose(&mut self, photo: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.chosen == Some(Chosen::Photo(photo)) {
            return;
        }
        self.crop.update(cx, Crop::clear);
        (self.reading, self.opening) = (None, false);
        let offered = &self.photos[photo];
        (self.chosen, self.awaited) = (Some(Chosen::Photo(photo)), Some(offered.small));
        if !offered.file.plays() {
            let whole = offered.file.hash;
            if !offered.is_here {
                let _ = self.commands.send(Command::Fetch(whole));
            }
            let _ = self.commands.send(Command::See(whole));
        }
        self.look(window, cx);
        cx.notify();
    }

    /// Whether the small one has come.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(awaited) = self.awaited else { return };
        let shown = self.pictures.update(cx, |all, _| all.show(awaited));
        if let Shown::Ready(image) = shown
            && let Some(source) = Source::of(&image)
        {
            self.awaited = None;
            self.put(source, window, cx);
        }
    }

    fn put(&mut self, source: Source, window: &mut Window, cx: &mut Context<Self>) {
        self.crop.update(cx, |crop, cx| match crop.piece() {
            // The person may have moved it already.
            Some(_) => crop.sharpen(source, cx),
            None => crop.show(Piece::new(source), window, cx),
        });
    }

    /// The photo itself is here.
    pub fn come(
        &mut self,
        picture: BlobHash,
        bytes: Arc<[u8]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Chosen::Photo(photo)) = self.chosen else {
            return;
        };
        if self.photos[photo].file.hash != picture || self.reading.is_some() {
            return;
        }
        let opened = cx
            .background_executor()
            .spawn(async move { Source::open(&bytes) });
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            // Some photos cannot be opened here, and the small one stays.
            let Ok(source) = opened.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                this.awaited = None;
                this.put(source, window, cx);
            });
        }));
    }

    fn take_file(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let opened = files::picture(
            file,
            Source::open,
            window,
            cx,
            |this, source, window, cx| {
                this.opening = false;
                if let Some(source) = source {
                    (this.chosen, this.awaited) = (Some(Chosen::Other), None);
                    let piece = Piece::new(source);
                    this.crop
                        .update(cx, |crop, cx| crop.show(piece, window, cx));
                }
                cx.notify();
            },
        );
        (self.reading, self.opening) = (Some(opened), true);
        cx.notify();
    }

    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let piece = self.crop.read(cx).piece().filter(|_| !self.opening);
        let Some(picture) = piece.and_then(written) else {
            return;
        };
        let photo = match self.chosen {
            Some(Chosen::Photo(photo)) => Some(self.photos[photo].id),
            _ => None,
        };
        self.send(Some(NewCover { picture, photo }), window, cx);
    }

    fn send(&self, cover: Option<NewCover>, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        let story = self.story;
        let _ = self.commands.send(Command::SetCover { story, cover });
    }

    // ---------- the strip ----------

    fn step(&self, window: &Window) -> gpui_kit::Pixels {
        dp(TILE + GAP).to_pixels(window.rem_size())
    }

    /// How much of the strip is seen at once.
    fn seen(&self, window: &Window) -> gpui_kit::Pixels {
        let known = self.strip.bounds().size.width;
        match known > px(0.) {
            true => known,
            // It has not been drawn yet.
            false => dp(WIDE - 48. - OWN - GAP).to_pixels(window.rem_size()),
        }
    }

    /// There may be hundreds of them, so only those are drawn that are seen.
    fn strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let step = self.step(window);
        let first = (-self.strip.offset().x / step).max(0.) as usize;
        let count = (self.seen(window) / step).ceil() as usize + 1;
        let all = self.photos.len();
        let seen = first.min(all)..(first + count).min(all);
        let tiles: Vec<_> = seen
            .map(|n| {
                let tile = self.tile(n, window, cx);
                div().absolute().top_0().left(step * n as f32).child(tile)
            })
            .collect();
        div()
            .id("cover-photos")
            .test_support()
            .flex_1()
            .min_w_0()
            .h(dp(HIGH))
            .overflow_x_scroll()
            .track_scroll(&self.strip)
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h_full()
                    .w(step * all as f32 - dp(GAP).to_pixels(window.rem_size()))
                    .children(tiles),
            )
            .into_any_element()
    }

    fn tiny(
        &mut self,
        small: BlobHash,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        if let Some(tiny) = self.tiny.get(&small) {
            return Some(tiny.clone());
        }
        let image = self.pictures.update(cx, |all, _| all.show(small)).image()?;
        let wide = f32::from(dp(TILE).to_pixels(window.rem_size())) * window.scale_factor();
        let tiny = Piece::new(Source::of(&image)?).small(Frame::Print, wide.round() as u32)?;
        self.tiny.insert(small, tiny.clone());
        Some(tiny)
    }

    fn tile(&mut self, n: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let image = self.tiny(self.photos[n].small, window, cx);
        let (offered, theme) = (&self.photos[n], cx.theme());
        let is_chosen = self.chosen == Some(Chosen::Photo(n));
        let ring = if is_chosen {
            theme.primary
        } else {
            theme.transparent
        };
        let film = offered.file.plays().then(|| {
            let sign = Icon::from(IconName::Play).size(dp(12.));
            let sign = div().p(dp(4.)).rounded_full().bg(look::plate()).child(sign);
            let sign = sign.text_color(look::paper());
            div().absolute().right(dp(5.)).bottom(dp(5.)).child(sign)
        });
        div()
            .id(("cover-photo", n))
            .test_support()
            .role(Role::Button)
            .aria_label(offered.label.clone())
            .aria_selected(is_chosen)
            .tab_index(0)
            .relative()
            .w(dp(TILE))
            .h(dp(HIGH))
            .rounded(theme.radius)
            .overflow_hidden()
            .bg(theme.muted)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.choose(n, window, cx)))
            .children(image.map(|image| img(image).size_full().rounded(theme.radius)))
            .children(film)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(theme.radius)
                    .border(px(3.))
                    .border_color(ring),
            )
            .focus_visible(|tile| tile.border_2().border_color(theme.ring))
            .into_any_element()
    }

    /// Any other picture.
    fn own(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (accent, muted) = (theme.primary, theme.muted_foreground);
        let is_chosen = self.chosen == Some(Chosen::Other);
        let choose = cx.listener(|_, _, window, cx| files::choose(window, cx, Self::take_file));
        let edge = if is_chosen { accent } else { theme.border };
        v_flex()
            .id("cover-file")
            .test_support()
            .role(Role::Button)
            .aria_label(say::COVER_FROM_FILE)
            .aria_selected(is_chosen)
            .tab_index(0)
            .flex_none()
            .w(dp(OWN))
            .h(dp(HIGH))
            .items_center()
            .justify_center()
            .gap(dp(4.))
            .rounded(theme.radius)
            .border_2()
            .when(!is_chosen, |own| own.border_dashed())
            .border_color(edge)
            .text_size(dp(13.))
            .line_height(dp(16.))
            .text_color(muted)
            .cursor_pointer()
            .hover(|own| own.border_color(accent))
            .focus_visible(|own| own.border_color(theme.ring))
            .on_click(choose)
            .child(Icon::from(IconName::ImagePlus).size(dp(19.)))
            .child(say::COVER_FROM_FILE)
            .into_any_element()
    }
}

/// The core makes it smaller itself, so nothing should be lost before that.
fn written(piece: &Piece) -> Option<Vec<u8>> {
    let mut png = Cursor::new(vec![]);
    let picture = piece.picture(Frame::Print)?;
    picture.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

impl Board for Covering {
    fn board(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let sign = Sign {
            icon: IconName::Wallpaper,
            name: Some(say::COVER.into()),
            bad: false,
        };
        if let Some(awaited) = self.awaited {
            // What is not before the eyes is not read.
            self.pictures.update(cx, |all, _| all.show(awaited));
        }
        let photos = match self.photos.is_empty() {
            true => about(say::COVER_NO_PHOTOS, cx).flex_1().into_any_element(),
            false => self.strip(window, cx),
        };
        let choice = h_flex().gap(dp(GAP)).child(self.own(cx)).child(photos);
        let usual = self.has_own.then(|| {
            button("usual-cover")
                .ghost()
                .label(say::USUAL_COVER)
                .on_click(cx.listener(|this, _, window, cx| this.send(None, window, cx)))
        });
        let is_ready = self.crop.read(cx).piece().is_some() && !self.opening;
        let done = button("done")
            .primary()
            .label(say::SET_COVER)
            .loading(self.opening)
            .disabled(!is_ready)
            .on_click(cx.listener(|this, _, window, cx| this.done(window, cx)));
        let entered = cx.listener(|this, (): &(), window, cx| this.done(window, cx));
        board(dialog, WIDE, sign, window, cx)
            .on_ok(move |_, window, cx| {
                entered(&(), window, cx);
                false
            })
            // In a low window what is below has to be scrolled to.
            .child(body().child(choice).child(self.crop.clone()))
            .footer(
                foot()
                    .children(usual)
                    .child(div().flex_1())
                    .child(cancel())
                    .child(done),
            )
    }
}
