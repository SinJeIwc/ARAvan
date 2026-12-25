//! Files and pictures on their way to the window.

use aravan_core::files::{Attached, Danger};
use aravan_ui::link::Delivery;

use super::*;

fn noise(size: usize) -> Vec<u8> {
    let mut x: u32 = 1;
    let step = || {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        x.to_be_bytes()
    };
    let mut bytes: Vec<u8> = std::iter::repeat_with(step)
        .take(size.div_ceil(4))
        .flatten()
        .collect();
    bytes.truncate(size);
    bytes
}

pub fn png(side: u32) -> Vec<u8> {
    let dots = noise((side * side * 3) as usize);
    let picture = image::RgbImage::from_raw(side, side, dots).unwrap();
    let mut png = vec![];
    let format = image::ImageFormat::Png;
    picture
        .write_to(&mut std::io::Cursor::new(&mut png), format)
        .unwrap();
    png
}

pub fn write(home: &Home, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = home.dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// The last a window knows about a message with one file when it has come.
async fn delivered(link: &mut Link) -> (Message, Vec<Delivery>) {
    let (mut last, mut way) = (None, vec![]);
    loop {
        let update = hear(link, |update| match update {
            Update::Message { .. } | Update::Files(_) => Some(update),
            _ => None,
        });
        match update.await {
            Update::Message { message, .. } => {
                assert!(!way.is_empty(), "nothing is known about the file");
                last = Some(message);
            }
            Update::Files(files) => way.extend(files.into_iter().map(|(_, now)| now)),
            _ => {}
        }
        if matches!(way.last(), Some(Delivery::Here)) {
            return (last.expect("a file without a message"), way);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn file_travels_with_its_progress() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let film = write(&table, "кино.mp4", &noise(3 << 20));
    let sent = borya.send_files(channel, "держи", None, vec![film]);
    sent.await.unwrap();
    let (message, way) = delivered(&mut link).await;
    let file = &message.files[0];
    assert_eq!((&*file.name, file.size), ("кино.mp4", 3 << 20));
    assert!(file.picture.is_none() && file.danger.is_none() && !file.blocked);
    let come = way.iter().filter_map(|now| match now {
        Delivery::Coming(come) => Some(*come),
        _ => None,
    });
    let come: Vec<_> = come.collect();
    assert!(come.is_sorted() && come.iter().all(|come| *come <= 3 << 20));
}

/// The sender has not told, and the window must not offer to open it as if it
/// was a photo.
#[tokio::test(flavor = "multi_thread")]
async fn disguised_program_is_named_when_it_comes() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let program = write(&table, "фото.jpg", &[b"MZ", &noise(200_000)[..]].concat());
    let sent = borya.send_files(channel, "", None, vec![program]);
    sent.await.unwrap();
    let (message, _) = delivered(&mut link).await;
    let file = &message.files[0];
    assert_eq!(file.danger, Some("это программа"));
    assert!(file.picture.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn picture_is_told_when_it_is_here() {
    let (home, table) = (Home::new(), Home::new());
    let (_program, mut link, borya, channel) = two_friends(&home).await;
    let (small, large) = (png(20), png(400));
    let seen = |update| match update {
        Update::Seen { picture, bytes } => Some((picture, bytes)),
        _ => None,
    };
    // Nobody has sent it yet.
    let hash = BlobHash::of(&small);
    order(&link, Command::See(hash));
    let files = vec![
        write(&table, "а.png", &small),
        write(&table, "б.png", &large),
    ];
    borya.send_files(channel, "", None, files).await.unwrap();
    let message = message(&mut link).await;
    let shapes: Vec<_> = message
        .files
        .iter()
        .map(|file| file.picture.unwrap())
        .collect();
    assert_eq!((shapes[0].preview, shapes[0].pixels), (hash, (20, 20)));
    assert_eq!(shapes[1].pixels, (400, 400));
    assert_ne!(shapes[1].preview, message.files[1].hash);
    let (picture, bytes) = hear(&mut link, seen).await;
    assert!(picture == hash && *bytes.unwrap() == *small);
    order(&link, Command::See(shapes[1].preview));
    let (picture, bytes) = hear(&mut link, seen).await;
    assert!(picture == shapes[1].preview && bytes.unwrap().len() <= 100 * 1024);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_what_can_be_seen_is_a_picture() {
    let attached = Attached {
        hash: BlobHash([1; 32]),
        name: "дача.png".into(),
        size: 1000,
        mime: "image/png".into(),
        preview: None,
        pixels: Some((4, 3)),
        danger: None,
        blocked: false,
    };
    let picture = |change: &dyn Fn(&mut Attached)| {
        let mut attached = attached.clone();
        change(&mut attached);
        super::super::files::told(attached)
            .picture
            .map(|picture| picture.preview)
    };
    let (own, small) = (BlobHash([1; 32]), BlobHash([2; 32]));
    assert_eq!(picture(&|_| ()), Some(own));
    assert_eq!(picture(&|file| file.preview = Some(small)), Some(small));
    assert_eq!(picture(&|file| file.mime = "image/svg+xml".into()), None);
    assert_eq!(picture(&|file| file.pixels = None), None);
    assert_eq!(picture(&|file| file.danger = Some(Danger::Program)), None);
    assert_eq!(picture(&|file| file.blocked = true), None);
    assert_eq!(
        picture(&|file| file.size = 26 << 20),
        None,
        "does not come by itself"
    );
    let large = |file: &mut Attached| (file.size, file.preview) = (26 << 20, Some(small));
    assert_eq!(picture(&large), Some(small));
}
