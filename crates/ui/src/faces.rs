//! What people look like: their pictures, frames and colours. Whoever has
//! chosen nothing has a drawn picture and a colour of their own.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use aravan_protocol::{BlobHash, Look, UserId};
use gpui_kit::{App, Context, Div, RenderImage, SharedString, Styled as _, Window};

use crate::guise::{Finery, Guise, Layer};
use crate::link::Person;
use crate::look::face::{face, hand_out, read};
use crate::look::{Ground, dp};

#[derive(Default)]
pub struct Faces {
    drawn: BTreeMap<UserId, Arc<RenderImage>>,
    chosen: HashMap<UserId, BlobHash>,
    /// `None` while the picture is being read, and for ever if it is not one.
    pictures: HashMap<BlobHash, Option<Arc<RenderImage>>>,
    looks: HashMap<UserId, Look>,
    finery: Finery,
}

impl Faces {
    pub fn finery(&self) -> &Finery {
        &self.finery
    }

    /// The picture in its frame. `seen` is how much of it can be seen: the
    /// frame is not in the tree and does not know.
    pub fn dressed(&self, user: UserId, points: f32, layer: Layer, seen: f32) -> Div {
        let (guise, face) = (self.guise(user), face(self.of(user), points));
        let frame = (guise.frame, guise.colours);
        self.finery
            .framed(face, frame, layer, seen)
            .size(dp(points))
    }

    pub fn of(&self, user: UserId) -> Arc<RenderImage> {
        let own = self.chosen.get(&user);
        let own = own.and_then(|hash| self.pictures.get(hash).cloned().flatten());
        own.or_else(|| self.drawn.get(&user).cloned())
            .unwrap_or_else(|| hand_out(&[user]).remove(&user).expect("one for one"))
    }

    pub fn guise(&self, user: UserId) -> Guise {
        Guise::new(user, self.looks.get(&user))
    }

    /// The name in their colours.
    pub fn nick(
        &self,
        (user, name): (UserId, SharedString),
        place: (Layer, Ground),
        seen: f32,
        cx: &App,
    ) -> Div {
        self.finery.nick(name, &self.guise(user), place, seen, cx)
    }

    pub fn meet(&mut self, people: &[Person], window: &mut Window, cx: &mut Context<Self>) {
        let looks = people.iter();
        let looks = looks.filter_map(|person| Some((person.id, person.look.clone()?)));
        self.looks = looks.collect();
        let ids: Vec<_> = people.iter().map(|person| person.id).collect();
        self.drawn = hand_out(&ids);
        self.chosen.clear();
        for person in people {
            let Some(avatar) = &person.avatar else {
                continue;
            };
            self.chosen.insert(person.id, avatar.hash);
            if self.pictures.contains_key(&avatar.hash) {
                continue;
            }
            self.pictures.insert(avatar.hash, None);
            let (hash, data) = (avatar.hash, avatar.data.clone());
            let reading = cx.background_executor().spawn(async move { read(&data) });
            cx.spawn(async move |faces, cx| {
                let picture = reading.await;
                let _ = faces.update(cx, |faces, cx| {
                    // It may have been replaced in the meantime.
                    if let Some(place) = faces.pictures.get_mut(&hash) {
                        *place = picture;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        let chosen = &self.chosen;
        self.pictures.retain(|hash, picture| {
            let used = chosen.values().any(|chosen| chosen == hash);
            if !used && let Some(picture) = picture.take() {
                // Otherwise it would stay in the memory of the video card.
                let _ = window.drop_image(picture);
            }
            used
        });
        cx.notify();
    }
}
