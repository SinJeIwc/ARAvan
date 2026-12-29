//! Two friends may make Stories at the same time. The later ones are not shown,
//! and whoever has put photos there moves them into the others.

use std::collections::{HashMap, HashSet};

use aravan_protocol::{Body, Right, VerifiedEvent};

use super::{Journal, JournalError};
use crate::album::Story;
use crate::identity::Identity;

/// Two events are the same if a person would say so.
fn name(story: &Story) -> String {
    story.card.name.to_lowercase()
}

impl Journal {
    /// Moves our photos from where nobody sees them, with the events they are
    /// in. An event that is there already takes them as they are.
    pub fn gather_strays(
        &mut self,
        identity: &Identity,
        now_ms: u64,
    ) -> Result<Vec<VerifiedEvent>, JournalError> {
        let mut albums = self.albums()?.into_iter().map(|album| album.id);
        let Some(shown) = albums.next() else {
            return Ok(vec![]);
        };
        let others: Vec<_> = albums.collect();
        let me = identity.user();
        let may_make = self.timeline.rights(&me).has(Right::MakeStories);
        let stories = self.stories(&shown)?;
        let photos = self.kept_photos(&shown, &stories)?.into_iter();
        let mut there: HashSet<_> = photos
            .map(|(_, photo)| (photo.story, photo.file.hash))
            .collect();
        let mut by_name: HashMap<_, _> = stories.iter().map(|it| (name(it), it.id)).collect();
        let mut draft = self.draft(identity, None, None, now_ms);
        for other in others {
            let stories = self.stories(&other)?;
            for (sign, photo) in self.kept_photos(&other, &stories)? {
                if sign.author != me {
                    continue;
                }
                draft.channel = Some(shown);
                let from = stories.iter().find(|story| Some(story.id) == photo.story);
                let known = from.and_then(|from| by_name.get(&name(from)).copied());
                let story = match (known, from) {
                    (None, Some(from)) if may_make => {
                        let made = Body::StoryCreate(from.card.clone());
                        let made = self.put(&mut draft, made)?;
                        by_name.insert(name(from), made);
                        Some(made)
                    }
                    _ => known,
                };
                if there.insert((story, photo.file.hash)) {
                    let added = Body::PhotoAdd {
                        story,
                        file: photo.file,
                        taken: photo.taken,
                        seconds: photo.seconds,
                    };
                    self.put(&mut draft, added)?;
                }
                draft.channel = Some(other);
                self.put(&mut draft, Body::PhotoDelete { target: sign.id })?;
            }
        }
        self.save_own(draft.events)
    }
}
