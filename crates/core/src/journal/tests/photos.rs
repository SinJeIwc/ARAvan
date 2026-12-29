//! What is left on the disk of a photo that was deleted.

use super::*;
use aravan_protocol::{Attachment, BlobHash, Taken};

pub fn photo(name: &str) -> Body {
    Body::PhotoAdd {
        story: None,
        file: Attachment {
            hash: BlobHash::of(name.as_bytes()),
            size: 10,
            name: name.into(),
            mime: "image/jpeg".into(),
            preview: None,
            pixels: None,
        },
        taken: Taken::Unknown,
        seconds: None,
    }
}

/// An album in a file.
fn album(dir: &std::path::Path) -> (Journal, Identity, Option<ChannelId>) {
    let (mut journal, anya) = founded(Store::open(&dir.join("history.db")).unwrap());
    let made = Body::ChannelCreate {
        name: "Истории".into(),
        kind: ChannelKind::Stories,
    };
    let made = journal.write(&anya, None, made, NOW).unwrap();
    (journal, anya, Some(ChannelId(made.id)))
}

#[test]
fn deleted_photo_leaves_no_words() {
    let dir = tempfile::tempdir().unwrap();
    let (mut journal, anya, channel) = album(dir.path());
    let gone = photo("мы в бассейне.jpg");
    let gone = journal.write(&anya, channel, gone, NOW).unwrap();
    let kept = photo("костёр на озере.jpg");
    journal.write(&anya, channel, kept, NOW).unwrap();
    assert!(is_in_files(dir.path(), "в бассейне"));

    let target = gone.id;
    // A message is deleted in another way, and this is not a message.
    let wrong = Body::MessageDelete { target };
    journal.write(&anya, channel, wrong, NOW).unwrap();
    assert!(is_in_files(dir.path(), "в бассейне"));
    let deleted = Body::PhotoDelete { target };
    journal.write(&anya, channel, deleted, NOW).unwrap();
    assert!(!is_in_files(dir.path(), "в бассейне"));
    assert!(is_in_files(dir.path(), "костёр на озере"));
    assert!(!has_text(&journal, &gone));
    assert_judged(&journal);
}

#[test]
fn deleted_stories_erase_their_photos() {
    let dir = tempfile::tempdir().unwrap();
    let (mut journal, anya, channel) = album(dir.path());
    let story = Body::StoryCreate(Default::default());
    journal.write(&anya, channel, story, NOW).unwrap();
    let gone = photo("мы в бассейне.jpg");
    let gone = journal.write(&anya, channel, gone, NOW).unwrap();
    let dropped = Body::ChannelDelete;
    journal.write(&anya, channel, dropped, NOW).unwrap();
    assert!(!is_in_files(dir.path(), "в бассейне"));
    assert!(!has_text(&journal, &gone));
    assert_eq!(journal.album(&anya.user()).unwrap(), None);
    assert_judged(&journal);

    // Somebody was adding one without a connection.
    let late = photo("поздний снимок.jpg");
    let late = journal.write(&anya, channel, late, NOW).unwrap();
    assert!(!has_text(&journal, &late));
    assert!(!is_in_files(dir.path(), "поздний снимок"));
}
