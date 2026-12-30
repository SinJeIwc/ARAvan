//! What people look like: their pictures, frames and colours. Whoever has
//! chosen nothing has a drawn picture and a colour of their own.

use std::collections::{BTreeMap, HashMap};

use aravan_protocol::{BlobHash, Look, UserId};
use gpui_kit::{App, Context, Div, EventEmitter, Hsla, SharedString, Styled as _, Window, div};

use crate::badge::Badge;
use crate::guise::{Finery, Frame, Guise, Layer};
use crate::link::Group;
use crate::look::face::{Face, face, hand_out, read};
use crate::look::{Ground, dp};
use crate::words::me as say;

/// To be told to the friends. It stays in the history for ever, so it is told
/// only when the person has asked for it.
pub enum Event {
    Look(Look),
    Name(String),
    /// `None` is the one that the program draws.
    Picture(Option<Vec<u8>>),
}

/// How the person would look to the friends.
#[derive(Clone, PartialEq)]
pub struct Draft {
    pub name: String,
    pub look: Look,
    /// `None` is the one that they have now.
    pub picture: Option<Portrait>,
}

#[derive(Clone, PartialEq)]
pub enum Portrait {
    /// As it is shown here, and as it is sent.
    New(Face, Vec<u8>),
    /// The one that the program draws.
    Drawn,
}

/// The person as they are on the card, while they are choosing.
pub struct Trial {
    pub name: SharedString,
    pub guise: Guise,
    face: Face,
}

/// What the friends have been told, until the group says the same.
#[derive(Default)]
struct Told {
    name: Option<String>,
    look: Option<Look>,
    picture: Option<Portrait>,
}

/// What the group itself says about the person.
struct Said {
    me: UserId,
    name: SharedString,
    look: Option<Look>,
    picture: Option<BlobHash>,
}

#[derive(Default)]
pub struct Faces {
    me: Option<(UserId, SharedString)>,
    draft: Option<Draft>,
    told: Told,
    drawn: BTreeMap<UserId, Face>,
    chosen: HashMap<UserId, BlobHash>,
    /// `None` while the picture is being read, and for ever if it is not one.
    pictures: HashMap<BlobHash, Option<Face>>,
    looks: HashMap<UserId, Look>,
    badges: HashMap<UserId, Badge>,
    finery: Finery,
}

impl EventEmitter<Event> for Faces {}

impl Faces {
    pub fn me(&self) -> Option<(UserId, SharedString)> {
        let (me, name) = self.me.clone()?;
        let told = self.told.name.clone().map(SharedString::from);
        Some((me, told.unwrap_or(name)))
    }

    fn is_me(&self, user: UserId) -> bool {
        self.me.as_ref().is_some_and(|(me, _)| *me == user)
    }

    // ---------- choosing ----------

    /// How the friends see the person.
    fn known(&self) -> Draft {
        let Some((me, name)) = self.me() else {
            return Draft {
                name: String::new(),
                look: Look::default(),
                picture: None,
            };
        };
        let look = self.look_of(me).cloned();
        Draft {
            name: name.into(),
            look: look.unwrap_or_else(|| Guise::new(me, None).look()),
            picture: None,
        }
    }

    /// How the person wants to look.
    pub fn wanted(&self) -> Draft {
        self.draft.clone().unwrap_or_else(|| self.known())
    }

    pub fn try_on(&mut self, change: impl FnOnce(&mut Draft), cx: &mut Context<Self>) {
        let before = self.wanted();
        let mut draft = before.clone();
        change(&mut draft);
        if draft.picture == Some(Portrait::Drawn) && !self.has_own_picture() {
            draft.picture = None;
        }
        if draft != before {
            if draft.picture != before.picture {
                give_back(before.picture, cx);
            }
            self.draft = Some(draft);
            cx.notify();
        }
    }

    /// What the friends do not know yet, in words.
    pub fn unsaved(&self) -> Vec<&'static str> {
        let Some(draft) = &self.draft else {
            return vec![];
        };
        let known = self.known();
        let (mine, theirs) = (&draft.look, &known.look);
        let changes = [
            (draft.name.trim() != known.name, say::ITS_NAME),
            (draft.picture.is_some(), say::ITS_PICTURE),
            (mine.frame != theirs.frame, say::ITS_FRAME),
            (mine.colours != theirs.colours, say::ITS_COLOURS),
            (mine.shines != theirs.shines, say::ITS_SHINE),
            (mine.status.trim() != theirs.status.trim(), say::ITS_STATUS),
            (mine.entrance != theirs.entrance, say::ITS_ENTRANCE),
        ];
        let changed = changes.into_iter().filter(|(changed, _)| *changed);
        changed.map(|(_, what)| what).collect()
    }

    /// Nobody can be without a name, so it cannot be saved like that.
    pub fn is_nameless(&self) -> bool {
        let mut draft = self.draft.iter();
        draft.any(|draft| draft.name.trim().is_empty())
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_nameless() {
            return;
        }
        let known = self.known();
        let Some(mut draft) = self.draft.take() else {
            return;
        };
        let name = draft.name.trim();
        if name != known.name {
            cx.emit(Event::Name(name.into()));
            self.told.name = Some(name.into());
        }
        draft.look.status = draft.look.status.trim().into();
        if draft.look != known.look {
            cx.emit(Event::Look(draft.look.clone()));
            self.told.look = Some(draft.look);
        }
        if let Some(picture) = draft.picture {
            cx.emit(Event::Picture(match &picture {
                Portrait::New(_, bytes) => Some(bytes.clone()),
                Portrait::Drawn => None,
            }));
            give_back(self.told.picture.replace(picture), cx);
        }
        cx.notify();
    }

    /// The friends have not heard it, so it waits to be saved again.
    pub fn refused(&mut self, cx: &mut Context<Self>) {
        let mut draft = self.wanted();
        let told = std::mem::take(&mut self.told);
        match draft.picture {
            Some(_) => give_back(told.picture, cx),
            None => draft.picture = told.picture,
        }
        if draft.picture == Some(Portrait::Drawn) && !self.has_own_picture() {
            draft.picture = None;
        }
        self.draft = Some(draft);
        cx.notify();
    }

    pub fn forget(&mut self, cx: &mut Context<Self>) {
        if let Some(draft) = self.draft.take() {
            give_back(draft.picture, cx);
            cx.notify();
        }
    }

    pub fn trial(&self) -> Option<Trial> {
        let ((me, _), draft) = (self.me()?, self.wanted());
        Some(Trial {
            name: draft.name.into(),
            guise: Guise::new(me, Some(&draft.look)),
            face: match draft.picture {
                Some(Portrait::New(picture, _)) => picture,
                Some(Portrait::Drawn) => self.drawn_for(me),
                None => self.of(me),
            },
        })
    }

    /// Whether they have chosen one, or would have.
    pub fn trial_has_picture(&self) -> bool {
        let draft = self.draft.as_ref();
        match draft.and_then(|draft| draft.picture.as_ref()) {
            Some(picture) => *picture != Portrait::Drawn,
            None => self.has_own_picture(),
        }
    }

    fn has_own_picture(&self) -> bool {
        match (&self.told.picture, &self.me) {
            (Some(picture), _) => *picture != Portrait::Drawn,
            (None, Some((me, _))) => self.chosen.contains_key(me),
            (None, None) => false,
        }
    }

    // ---------- how everybody looks ----------

    pub fn finery(&self) -> &Finery {
        &self.finery
    }

    /// The picture in its frame. `seen` is how much of it can be seen: the
    /// frame is not in the tree and does not know.
    pub fn dressed(&self, user: UserId, points: f32, layer: Layer, seen: f32) -> Div {
        let guise = self.guise(user);
        let frame = (guise.frame, guise.colours);
        self.framed(self.of(user), frame, points, layer, seen)
    }

    /// The same for the person as they are on the card.
    pub fn tried(&self, trial: &Trial, points: f32, layer: Layer) -> Div {
        let frame = (trial.guise.frame, trial.guise.colours);
        self.framed(trial.face.clone(), frame, points, layer, 1.)
    }

    /// The person as they are on the card, but in that frame.
    pub fn sample(&self, frame: Frame, points: f32, layer: Layer) -> Div {
        let Some(trial) = self.trial() else {
            return div();
        };
        self.framed(trial.face, (frame, trial.guise.colours), points, layer, 1.)
    }

    fn framed(
        &self,
        picture: Face,
        frame: (Frame, [Hsla; 2]),
        points: f32,
        layer: Layer,
        seen: f32,
    ) -> Div {
        self.finery
            .framed(face(picture, points), frame, layer, seen)
            .size(dp(points))
    }

    pub fn of(&self, user: UserId) -> Face {
        match self.told.picture.as_ref().filter(|_| self.is_me(user)) {
            Some(Portrait::New(picture, _)) => return picture.clone(),
            Some(Portrait::Drawn) => return self.drawn_for(user),
            None => (),
        }
        let own = self.chosen.get(&user);
        own.and_then(|hash| self.pictures.get(hash).cloned().flatten())
            .unwrap_or_else(|| self.drawn_for(user))
    }

    fn drawn_for(&self, user: UserId) -> Face {
        let drawn = self.drawn.get(&user).cloned();
        drawn.unwrap_or_else(|| hand_out(&[user]).remove(&user).expect("one for one"))
    }

    fn look_of(&self, user: UserId) -> Option<&Look> {
        let told = self.told.look.as_ref().filter(|_| self.is_me(user));
        told.or_else(|| self.looks.get(&user))
    }

    pub fn guise(&self, user: UserId) -> Guise {
        Guise::new(user, self.look_of(user))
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

    /// Their role, if they have one.
    pub fn badge(&self, user: UserId) -> Option<&Badge> {
        self.badges.get(&user)
    }

    // ---------- news ----------

    pub fn meet(&mut self, group: &Group, window: &mut Window, cx: &mut Context<Self>) {
        let people = &group.people;
        let me = people.iter().find(|person| person.id == group.me);
        let (before, known) = (self.said(), self.known());
        self.me = me.map(|me| (me.id, me.name.clone().into()));
        let looks = people.iter();
        let looks = looks.filter_map(|person| Some((person.id, person.look.clone()?)));
        self.looks = looks.collect();
        let badges = people.iter();
        let badges = badges.filter_map(|person| Some((person.id, Badge::of(person, group)?)));
        self.badges = badges.collect();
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
            if self.is_me(person.id)
                && let Some(picture) = self.come_back(&avatar.data)
            {
                self.pictures.insert(avatar.hash, Some(picture));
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
                for image in picture.images() {
                    let _ = window.drop_image(image);
                }
            }
            used
        });
        self.catch_up(before, known, cx);
        cx.notify();
    }

    /// The picture that was told, if this is it: it has been read already.
    fn come_back(&mut self, data: &[u8]) -> Option<Face> {
        match self.told.picture.take() {
            Some(Portrait::New(picture, bytes)) if bytes == data => Some(picture),
            other => {
                self.told.picture = other;
                None
            }
        }
    }

    fn said(&self) -> Option<Said> {
        let (me, name) = self.me.clone()?;
        Some(Said {
            me,
            name,
            look: self.looks.get(&me).cloned(),
            picture: self.chosen.get(&me).copied(),
        })
    }

    /// Either what was told has come back, or the person has changed their mind
    /// on another computer.
    fn catch_up(&mut self, before: Option<Said>, known: Draft, cx: &mut Context<Self>) {
        let (Some(before), Some(now)) = (before, self.said()) else {
            return;
        };
        if before.me != now.me {
            // Somebody else: the window has joined another group.
            give_back(std::mem::take(&mut self.told).picture, cx);
            self.forget(cx);
            return;
        }
        if before.name != now.name {
            self.told.name = None;
        }
        if before.look != now.look {
            self.told.look = None;
        }
        if before.picture != now.picture {
            give_back(self.told.picture.take(), cx);
        }
        let now = self.known();
        if let Some(draft) = &mut self.draft {
            // What the person has not touched is as it is there.
            let (mine, old, new) = (&mut draft.look, known.look, now.look);
            follow(&mut draft.name, known.name, now.name);
            follow(&mut mine.frame, old.frame, new.frame);
            follow(&mut mine.colours, old.colours, new.colours);
            follow(&mut mine.shines, old.shines, new.shines);
            follow(&mut mine.status, old.status, new.status);
            follow(&mut mine.entrance, old.entrance, new.entrance);
        }
    }
}

fn follow<T: PartialEq>(mine: &mut T, old: T, new: T) {
    if *mine == old {
        *mine = new;
    }
}

/// Otherwise it would stay in the memory of the video card.
fn give_back(picture: Option<Portrait>, cx: &mut Context<Faces>) {
    if let Some(Portrait::New(picture, _)) = picture {
        // Not right now: the window may be busy with this very change.
        cx.defer(move |cx| {
            for image in picture.images() {
                cx.drop_image(image, None);
            }
        });
    }
}
