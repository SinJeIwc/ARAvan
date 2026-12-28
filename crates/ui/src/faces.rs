//! What people look like: their pictures, frames and colours. Whoever has
//! chosen nothing has a drawn picture and a colour of their own.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use aravan_protocol::{BlobHash, Look, UserId};
use gpui_kit::{
    App, Context, Div, EventEmitter, RenderImage, SharedString, Styled as _, Task, Window, div,
};

use crate::guise::{Finery, Frame, Guise, Layer};
use crate::link::Group;
use crate::look::face::{face, hand_out, read};
use crate::look::{Ground, dp};

/// Everything a person tries on would be told to all friends otherwise, and
/// kept for ever.
const MADE_UP_MIND: Duration = Duration::from_secs(2);

pub enum Event {
    /// To be told to the friends.
    Look(Look),
    Name(String),
}

#[derive(Default)]
pub struct Faces {
    me: Option<(UserId, SharedString)>,
    /// The name they have just taken, until the group says the same.
    named: Option<String>,
    /// How the person has just decided to look, until the group says the same.
    draft: Option<Look>,
    /// There is one while the draft has not been sent.
    sending: Option<Task<()>>,
    drawn: BTreeMap<UserId, Arc<RenderImage>>,
    chosen: HashMap<UserId, BlobHash>,
    /// `None` while the picture is being read, and for ever if it is not one.
    pictures: HashMap<BlobHash, Option<Arc<RenderImage>>>,
    looks: HashMap<UserId, Look>,
    finery: Finery,
}

impl EventEmitter<Event> for Faces {}

impl Faces {
    pub fn me(&self) -> Option<(UserId, SharedString)> {
        self.me.clone()
    }

    /// How the friends will see the person.
    pub fn worn(&self) -> Look {
        self.draft.clone().unwrap_or_else(|| self.known())
    }

    /// How they have seen the person until now.
    fn known(&self) -> Look {
        let Some((me, _)) = &self.me else {
            return Look::default();
        };
        let known = self.looks.get(me).cloned();
        known.unwrap_or_else(|| Guise::new(*me, None).look())
    }

    /// It is not tried on: every name stays in the history for ever.
    pub fn rename(&mut self, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        let known = self.me.as_ref().map(|(_, name)| name.as_ref());
        let known = self.named.as_deref().or(known);
        if !name.is_empty() && known.is_some_and(|known| known != name) {
            self.named = Some(name.into());
            cx.emit(Event::Name(name.into()));
        }
    }

    pub fn try_on(&mut self, change: impl FnOnce(&mut Look), cx: &mut Context<Self>) {
        let before = self.worn();
        let mut look = before.clone();
        change(&mut look);
        if look == before {
            return;
        }
        self.draft = Some(look);
        self.sending = Some(cx.spawn(async move |faces, cx| {
            cx.background_executor().timer(MADE_UP_MIND).await;
            let _ = faces.update(cx, |faces, cx| {
                if let Some(look) = faces.unsent() {
                    cx.emit(Event::Look(look));
                }
            });
        }));
        cx.notify();
    }

    /// What the friends have not been told yet. It is asked for only once.
    pub fn unsent(&mut self) -> Option<Look> {
        drop(self.sending.take()?);
        let mut look = self.draft.take()?;
        look.status = look.status.trim().into();
        if look == self.known() {
            return None;
        }
        self.draft = Some(look.clone());
        Some(look)
    }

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

    /// The person's own picture as it would look in that frame.
    pub fn sample(&self, frame: Frame, points: f32, layer: Layer) -> Div {
        let Some((me, _)) = self.me else {
            return div();
        };
        let (face, colours) = (face(self.of(me), points), self.guise(me).colours);
        self.finery
            .framed(face, (frame, colours), layer, 1.)
            .size(dp(points))
    }

    pub fn of(&self, user: UserId) -> Arc<RenderImage> {
        let own = self.chosen.get(&user);
        let own = own.and_then(|hash| self.pictures.get(hash).cloned().flatten());
        own.or_else(|| self.drawn.get(&user).cloned())
            .unwrap_or_else(|| hand_out(&[user]).remove(&user).expect("one for one"))
    }

    pub fn guise(&self, user: UserId) -> Guise {
        let is_me = self.me.as_ref().is_some_and(|(me, _)| *me == user);
        let draft = self.draft.as_ref().filter(|_| is_me);
        Guise::new(user, draft.or_else(|| self.looks.get(&user)))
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

    pub fn meet(&mut self, group: &Group, window: &mut Window, cx: &mut Context<Self>) {
        let people = &group.people;
        let me = people.iter().find(|person| person.id == group.me);
        let before = self.known();
        self.me = me.map(|me| (me.id, me.name.clone().into()));
        self.named = None;
        let looks = people.iter();
        let looks = looks.filter_map(|person| Some((person.id, person.look.clone()?)));
        self.looks = looks.collect();
        // Either the draft has come back, or the person has changed their mind
        // on another computer.
        if self.sending.is_none() && self.known() != before {
            self.draft = None;
        }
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
