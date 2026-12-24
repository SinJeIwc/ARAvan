//! Pictures of people: their own if they have one, a drawn one otherwise.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use aravan_protocol::{BlobHash, UserId};
use gpui_kit::{Context, RenderImage, Window};

use super::GroupScreen;
use crate::link::Person;
use crate::look::face::{hand_out, read};

#[derive(Default)]
pub struct Faces {
    drawn: BTreeMap<UserId, Arc<RenderImage>>,
    chosen: HashMap<UserId, BlobHash>,
    /// `None` while the picture is being read, and for ever if it is not one.
    pictures: HashMap<BlobHash, Option<Arc<RenderImage>>>,
}

impl Faces {
    pub fn of(&self, user: UserId) -> Arc<RenderImage> {
        let own = self.chosen.get(&user);
        let own = own.and_then(|hash| self.pictures.get(hash).cloned().flatten());
        own.or_else(|| self.drawn.get(&user).cloned())
            .unwrap_or_else(|| hand_out(&[user]).remove(&user).expect("one for one"))
    }

    pub fn meet(&mut self, people: &[Person], window: &mut Window, cx: &mut Context<GroupScreen>) {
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
            cx.spawn(async move |screen, cx| {
                let picture = reading.await;
                let _ = screen.update(cx, |screen, cx| {
                    // It may have been replaced in the meantime.
                    if let Some(place) = screen.faces.pictures.get_mut(&hash) {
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
    }
}
