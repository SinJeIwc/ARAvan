//! Avatars: drawn ones for those who have not chosen their own, and everything
//! that happens to an uploaded picture.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::{Arc, LazyLock, Mutex};

use aravan_protocol::{MAX_AVATAR_BYTES, UserId};
use gpui_kit::{App, Img, ObjectFit, RenderImage, Styled, StyledImage, Window, img};
use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{FilterType, resize};
use image::{
    AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageError, ImageFormat, ImageReader,
    Limits, Rgba, RgbaImage,
};

/// The largest size on the screen is 96 points, and screens may be doubled.
const SHOWN: u32 = 192;
/// What is sent to friends.
pub(crate) const SENT: u32 = 256;
/// A photo of 50 megapixels.
const MAX_FILE_SIDE: u32 = 12_000;
const MAX_FILE_MEMORY: u64 = 256 * 1024 * 1024;

/// A picture of a person in every size that it has been shown at. The video
/// card reads only four dots of it for each one on the screen, so a face larger
/// than its place would come out ragged.
#[derive(Clone, Debug)]
pub struct Face(Arc<Sizes>);

#[derive(Debug)]
struct Sizes {
    whole: Arc<RenderImage>,
    /// By the side in pixels. Each is made of the whole one.
    smaller: Mutex<BTreeMap<u32, Arc<RenderImage>>>,
}

impl Face {
    fn new(picture: RgbaImage) -> Face {
        Face(Arc::new(Sizes {
            whole: shown(picture),
            smaller: Default::default(),
        }))
    }

    /// As large as its place, in pixels of the monitor.
    pub fn fit(&self, side: f32) -> Arc<RenderImage> {
        let side = (side.round() as u32).max(1);
        if side >= SHOWN {
            return self.0.whole.clone();
        }
        let mut smaller = self.0.smaller.lock().unwrap();
        let made = smaller.entry(side);
        made.or_insert_with(|| lessen(&self.0.whole, side)).clone()
    }

    /// All that the video card may have.
    pub fn images(&self) -> Vec<Arc<RenderImage>> {
        let smaller = self.0.smaller.lock().unwrap();
        let all = std::iter::once(&self.0.whole).chain(smaller.values());
        all.cloned().collect()
    }
}

/// The same face, not one that looks the same.
impl PartialEq for Face {
    fn eq(&self, other: &Face) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn lessen(whole: &Arc<RenderImage>, side: u32) -> Arc<RenderImage> {
    let size = whole.size(0);
    let (width, height) = (size.width.0 as u32, size.height.0 as u32);
    let bytes = whole.as_bytes(0).map(<[u8]>::to_vec);
    let Some(picture) = bytes.and_then(|bytes| RgbaImage::from_raw(width, height, bytes)) else {
        return whole.clone();
    };
    let small = resize(&picture, side, side, FilterType::CatmullRom);
    Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(small)]))
}

static DRAWN: LazyLock<Vec<(&str, Face)>> = LazyLock::new(|| {
    macro_rules! faces {
        ($($name:literal)*) => {
            vec![$((
                $name,
                Face::new(drawn_by_us(include_bytes!(concat!("../../assets/faces/", $name, ".png")))),
            )),*]
        };
    }
    faces!["balloon" "cactus" "cat" "daisy" "egg" "fox" "ghost" "melon"
           "moon" "mountains" "mushroom" "planet" "robot" "shades" "sunset" "whale"]
});

/// Why a file will not do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unfit {
    NotAPicture,
    TooLarge,
}

/// A round picture of a person.
pub fn face(picture: Face, points: f32) -> Img {
    let place = super::dp(points);
    let fitting = move |window: &mut Window, _: &mut App| {
        let side = place.to_pixels(window.rem_size()) * window.scale_factor();
        Some(Ok(picture.fit(side.into())))
    };
    img(fitting)
        .size(place)
        .flex_none()
        .rounded_full()
        .object_fit(ObjectFit::Cover)
}

/// A drawn picture by the name of its file.
pub fn drawn(name: &str) -> Face {
    let found = DRAWN.iter().find(|(known, _)| *known == name);
    found.unwrap_or(&DRAWN[0]).1.clone()
}

/// Which drawn picture everyone gets. All friends see the same, and no two are
/// alike while there are enough of them.
pub fn hand_out(people: &[UserId]) -> BTreeMap<UserId, Face> {
    let mut people = people.to_vec();
    people.sort();
    let mut taken = vec![false; DRAWN.len()];
    let mut handed = BTreeMap::new();
    for user in people {
        let first = usize::from(user.0[0]) % DRAWN.len();
        let mut order = (first..DRAWN.len()).chain(0..first);
        let free = order.find(|&i| !taken[i]).unwrap_or(first);
        taken[free] = true;
        handed.insert(user, DRAWN[free].1.clone());
    }
    handed
}

/// Reads an avatar that a friend has sent. It may be anything at all.
pub fn read(bytes: &[u8]) -> Option<Face> {
    let picture = decode(bytes, &[ImageFormat::Png, ImageFormat::Jpeg], 1024).ok()?;
    Some(Face::new(square(picture, SHOWN)))
}

/// Twice as large as the largest frame in the chat.
const IN_CHAT: [u32; 2] = [800, 640];
/// Of a picture over the field for messages.
const SMALL: u32 = 68;
const IN_TILE: u32 = 132;
/// Of a picture over the whole window.
const IN_VIEW: u32 = 2560;
/// All that moves in one GIF.
const FILM_MEMORY: usize = 128 * 1024 * 1024;
const FILM_FRAMES: usize = 5_000;

/// Reads a picture that a friend has sent, to be shown among the messages. It
/// may be anything at all. A very long one is cut to these proportions.
pub(crate) fn in_chat(bytes: &[u8], [tall, wide]: [f32; 2]) -> Option<Arc<RenderImage>> {
    let mut picture = open(bytes).ok()?;
    let (width, height) = (picture.width(), picture.height());
    let widest = ((height as f32 * wide) as u32).clamp(1, width);
    let highest = ((width as f32 / tall) as u32).clamp(1, height);
    if (widest, highest) != (width, height) {
        let (x, y) = ((width - widest) / 2, (height - highest) / 2);
        picture = picture.crop_imm(x, y, widest, highest);
    }
    let [width, height] = IN_CHAT;
    if picture.width() > width || picture.height() > height {
        picture = picture.thumbnail(width, height);
    }
    Some(shown(picture.into_rgba8()))
}

/// A picture that the person is about to send.
pub(crate) fn small(file: &[u8]) -> Result<Arc<RenderImage>, Unfit> {
    Ok(shown(square(open(file)?, SMALL)))
}

/// Of a picture among many others, sharp on a dense monitor as well.
pub(crate) fn tile(file: &[u8]) -> Option<Arc<RenderImage>> {
    Some(shown(square(open(file).ok()?, IN_TILE)))
}

/// Makes a PNG of what was copied to the clipboard, and a small picture of it.
pub(crate) fn snapshot(copied: &[u8]) -> Result<(Vec<u8>, Arc<RenderImage>), Unfit> {
    use ImageFormat::{Bmp, Gif, Jpeg, Png, WebP};
    let picture = decode(copied, &[Bmp, Png, Jpeg, WebP, Gif], MAX_FILE_SIDE)?;
    let mut png = vec![];
    let written = picture.write_to(&mut Cursor::new(&mut png), Png);
    written.map_err(|_| Unfit::NotAPicture)?;
    Ok((png, shown(square(picture, SMALL))))
}

/// The same for the whole window. What moves comes with all its frames if they
/// fit into the memory, or only with the first one.
pub(crate) fn film(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let picture = open(bytes).ok()?;
    if let Some(film) = frames(bytes, FILM_MEMORY) {
        return Some(film);
    }
    let picture = match picture.width().max(picture.height()) > IN_VIEW {
        true => picture.thumbnail(IN_VIEW, IN_VIEW),
        false => picture,
    };
    Some(shown(picture.into_rgba8()))
}

fn frames(bytes: &[u8], memory: usize) -> Option<Arc<RenderImage>> {
    if image::guess_format(bytes).ok()? != ImageFormat::Gif {
        return None;
    }
    let decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    let one = width as usize * height as usize * 4;
    let most = (memory / one.max(1)).min(FILM_FRAMES);
    let mut frames = smallvec::SmallVec::new();
    for frame in decoder.into_frames() {
        if frames.len() == most {
            return None;
        }
        let frame = frame.ok()?;
        let delay = frame.delay();
        frames.push(Frame::from_parts(
            blue_first(frame.into_buffer()),
            0,
            0,
            delay,
        ));
    }
    (frames.len() > 1).then(|| Arc::new(RenderImage::new(frames)))
}

/// What is sent to friends, made of a small square. The place and the time that
/// phones write into photos are not there.
pub fn avatar(picture: RgbaImage) -> Option<Vec<u8>> {
    if picture.pixels().any(|dot| dot.0[3] < 255) {
        let mut png = vec![];
        let written = picture.write_to(&mut Cursor::new(&mut png), ImageFormat::Png);
        if written.is_ok() && png.len() <= MAX_AVATAR_BYTES {
            return Some(png);
        }
    }
    let mut jpeg = vec![];
    let opaque = DynamicImage::ImageRgba8(picture).into_rgb8();
    let encoder = JpegEncoder::new_with_quality(&mut jpeg, 88);
    opaque.write_with_encoder(encoder).ok()?;
    Some(jpeg)
}

/// Opens a file that the person has chosen.
pub(crate) fn open(file: &[u8]) -> Result<DynamicImage, Unfit> {
    use ImageFormat::{Gif, Jpeg, Png, WebP};
    decode(file, &[Png, Jpeg, WebP, Gif], MAX_FILE_SIDE)
}

pub(crate) fn decode(
    bytes: &[u8],
    formats: &[ImageFormat],
    side: u32,
) -> Result<DynamicImage, Unfit> {
    let unfit = |why| match why {
        ImageError::Limits(_) => Unfit::TooLarge,
        _ => Unfit::NotAPicture,
    };
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| Unfit::NotAPicture)?;
    if !reader
        .format()
        .is_some_and(|format| formats.contains(&format))
    {
        return Err(Unfit::NotAPicture);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(MAX_FILE_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(unfit)?;
    // The limit above is only for what the decoder needs for itself.
    if decoder.total_bytes() > MAX_FILE_MEMORY {
        return Err(Unfit::TooLarge);
    }
    // A GIF may have no width, and there is no way to cut or scale that.
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 {
        return Err(Unfit::NotAPicture);
    }
    // Phones store photos lying on their side and say how to turn them.
    let orientation = decoder.orientation().map_err(unfit)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(unfit)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// The middle of the picture.
fn square(picture: DynamicImage, side: u32) -> RgbaImage {
    picture
        .resize_to_fill(side, side, FilterType::CatmullRom)
        .into_rgba8()
}

pub(super) fn drawn_by_us(png: &[u8]) -> RgbaImage {
    let picture = image::load_from_memory(png).expect("our own picture is fine");
    picture.into_rgba8()
}

pub(crate) fn shown(picture: RgbaImage) -> Arc<RenderImage> {
    let frame = Frame::new(blue_first(picture));
    Arc::new(RenderImage::new(smallvec::smallvec![frame]))
}

/// That is how GPUI wants it.
pub(crate) fn blue_first(mut picture: RgbaImage) -> RgbaImage {
    for Rgba([r, _, b, _]) in picture.pixels_mut() {
        std::mem::swap(r, b);
    }
    picture
}

#[cfg(test)]
pub(crate) mod tests {
    use image::ExtendedColorType::Rgb8;
    use image::ImageEncoder;

    use super::*;
    use crate::crop::{Piece, Source};

    const RED: Rgba<u8> = Rgba([220, 30, 30, 255]);
    const BLUE: Rgba<u8> = Rgba([30, 30, 220, 255]);

    fn encoded(picture: &RgbaImage, format: ImageFormat) -> Vec<u8> {
        let mut bytes = vec![];
        let picture = DynamicImage::ImageRgba8(picture.clone());
        let picture = match format {
            ImageFormat::Jpeg => picture.into_rgb8().into(),
            _ => picture,
        };
        picture
            .write_to(&mut Cursor::new(&mut bytes), format)
            .unwrap();
        bytes
    }

    fn user(first: u8) -> UserId {
        let mut id = [0; 32];
        id[0] = first;
        UserId(id)
    }

    #[test]
    fn drawn_faces_differ_while_there_are_enough() {
        // All of them want the same picture.
        let people: Vec<_> = (0..DRAWN.len() as u8).map(|n| user(n * 16)).collect();
        let faces = hand_out(&people);
        let mut ids: Vec<_> = faces.values().map(|face| face.fit(192.).id).collect();
        ids.sort_by_key(|id| id.0);
        ids.dedup();
        assert_eq!(ids.len(), DRAWN.len());
        let mut reversed = people.clone();
        reversed.reverse();
        let same = hand_out(&reversed);
        assert!(people.iter().all(|who| same[who] == faces[who]));
        let crowd: Vec<_> = (0..40).map(user).collect();
        assert_eq!(hand_out(&crowd).len(), 40);
    }

    /// The finest there is: a white dot beside a black one. From afar it is
    /// grey, and whoever takes only some of the dots sees black or white.
    #[test]
    fn small_face_is_made_of_all_the_dots() {
        let (black, white) = (Rgba([0, 0, 0, 255]), Rgba([255, 255, 255, 255]));
        let dots = |x: u32, y: u32| [black, white][((x + y) % 2) as usize];
        let face = Face::new(RgbaImage::from_fn(SHOWN, SHOWN, dots));
        let width = |side: f32| i32::from(face.fit(side).size(0).width);
        for side in [24., 34., 64., 96.] {
            assert_eq!(width(side), side as i32, "the video card only copies it");
            let small = face.fit(side);
            let grey = |part: &u8| (120..=135).contains(part);
            let mut dots = small.as_bytes(0).unwrap().chunks(4);
            assert!(dots.all(|dot| dot[..3].iter().all(grey) && dot[3] == 255));
        }
        assert_eq!((width(0.), width(500.)), (1, 192));
        assert_eq!(face.fit(33.9).id, face.fit(34.).id, "it is made only once");
        assert_eq!(face.images().len(), 6);
    }

    /// As if the person has chosen a file and changed nothing.
    fn prepare(file: &[u8]) -> Result<Vec<u8>, Unfit> {
        let whole = Piece::new(Source::open(file)?);
        Ok(avatar(whole.picture(crate::crop::Frame::Round).unwrap()).unwrap())
    }

    #[test]
    fn photo_becomes_a_small_square() {
        let photo = RgbaImage::from_fn(1_600, 900, |x, _| if x < 800 { RED } else { BLUE });
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            let avatar = prepare(&encoded(&photo, format)).unwrap();
            assert!(avatar.len() < 20_000, "{}", avatar.len());
            let picture = image::load_from_memory(&avatar).unwrap().into_rgba8();
            assert_eq!(picture.dimensions(), (SENT, SENT));
            assert!(picture.get_pixel(10, 128).0[0] > 180);
            assert!(picture.get_pixel(246, 128).0[2] > 180);
            assert!(read(&avatar).is_some());
        }
    }

    #[test]
    fn transparent_picture_stays_transparent() {
        let mut picture = RgbaImage::new(64, 64);
        picture.put_pixel(32, 32, RED);
        let avatar = prepare(&encoded(&picture, ImageFormat::Png)).unwrap();
        let avatar = image::load_from_memory(&avatar).unwrap().into_rgba8();
        assert_eq!(avatar.get_pixel(0, 0).0[3], 0);
    }

    /// A phone held upright: the picture lies on its side, and a note says so.
    #[test]
    fn photo_is_turned_upright_and_loses_its_notes() {
        let lying = RgbaImage::from_fn(200, 200, |x, _| if x < 100 { RED } else { BLUE });
        let lying = DynamicImage::ImageRgba8(lying).into_rgb8();
        // TIFF with one entry: orientation 6, turn clockwise. Then a secret.
        let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        exif.extend(b"home address");
        let mut photo = vec![];
        let mut encoder = JpegEncoder::new(&mut photo);
        encoder.set_exif_metadata(exif).unwrap();
        encoder.write_image(&lying, 200, 200, Rgb8).unwrap();
        let has_secret = |bytes: &[u8]| bytes.windows(12).any(|part| part == b"home address");
        assert!(has_secret(&photo));

        let avatar = prepare(&photo).unwrap();
        assert!(!has_secret(&avatar));
        let picture = image::load_from_memory(&avatar).unwrap().into_rgba8();
        assert!(picture.get_pixel(128, 10).0[0] > 180, "red is on top now");
        assert!(picture.get_pixel(128, 246).0[2] > 180);
    }

    /// Its sides are within the limits, and the file itself is tiny.
    #[test]
    fn photo_too_large_for_the_memory_is_not_opened() {
        assert_eq!(prepare(&bomb(9_000)), Err(Unfit::TooLarge));
    }

    /// A tiny PNG that says how large it is, and lies.
    pub fn bomb(side: u32) -> Vec<u8> {
        let mut bomb = encoded(&RgbaImage::new(8, 8), ImageFormat::Png);
        // The size is right after the signature and the name of the chunk.
        for at in [16, 20] {
            bomb[at..at + 4].copy_from_slice(&side.to_be_bytes());
        }
        let header = crc(&bomb[12..29]).to_be_bytes();
        bomb[29..33].copy_from_slice(&header);
        bomb
    }

    /// The sum that PNG checks its parts with.
    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0, |sum, byte| {
            (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
                (sum >> 1) ^ (0xedb8_8320 & (sum & 1).wrapping_neg())
            })
        })
    }

    fn gif(side: u32, frames: usize) -> Vec<u8> {
        let mut gif = vec![];
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
        for n in 0..frames {
            let colour = if n % 2 == 0 { RED } else { BLUE };
            let picture = RgbaImage::from_pixel(side, side, colour);
            encoder.encode_frame(Frame::new(picture)).unwrap();
        }
        drop(encoder);
        gif
    }

    #[test]
    fn endless_gif_is_cut() {
        const FRAME: usize = 50 * 50 * 4;
        let film = gif(50, 12);
        assert_eq!(frames(&film, 12 * FRAME).unwrap().frame_count(), 12);
        assert!(frames(&film, 12 * FRAME - 1).is_none());
        assert!(frames(&gif(1, FILM_FRAMES + 1), FILM_MEMORY).is_none());
        // Cut somewhere in the middle, so nobody knows how it ends.
        assert!(frames(&film[..film.len() / 2], usize::MAX).is_none());
        for (gif, count) in [(film, 12), (gif(50, 1), 1), (gif(1, FILM_FRAMES + 1), 1)] {
            assert_eq!(super::film(&gif).unwrap().frame_count(), count);
        }
    }

    #[test]
    fn strange_pictures_are_cut_for_the_chat() {
        let size = |width, height| {
            let picture = encoded(&RgbaImage::new(width, height), ImageFormat::Png);
            let shown = in_chat(&picture, [1. / 3., 4.]).unwrap().size(0);
            (i32::from(shown.width), i32::from(shown.height))
        };
        assert_eq!(size(300, 200), (300, 200));
        assert_eq!(size(1600, 1280), (800, 640));
        assert_eq!(size(4000, 10), (40, 10));
        assert_eq!(size(10, 4000), (10, 30));
        assert_eq!(size(1, 1), (1, 1));
        assert!(in_chat(&bomb(9_000), [1. / 3., 4.]).is_none());
        assert!(super::film(&bomb(9_000)).is_none());
    }

    /// Its only frame has a dot, but the picture itself has no width or height.
    fn empty_gif(width: u8, height: u8) -> Vec<u8> {
        let mut gif = b"GIF89a".to_vec();
        gif.extend([width, 0, height, 0, 0x80, 0, 0]);
        gif.extend([200, 90, 40, 0, 0, 0]);
        gif.extend([0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        gif.extend([2, 2, 0x44, 1, 0, 0x3b]);
        gif
    }

    #[test]
    fn picture_without_a_side_is_not_a_picture() {
        assert!(open(&empty_gif(1, 1)).is_ok());
        for (width, height) in [(0, 0), (0, 5), (5, 0)] {
            let gif = empty_gif(width, height);
            assert!(in_chat(&gif, [1. / 3., 4.]).is_none());
            assert!(super::film(&gif).is_none());
            assert_eq!(small(&gif).err(), Some(Unfit::NotAPicture));
            assert_eq!(snapshot(&gif).err(), Some(Unfit::NotAPicture));
            assert_eq!(prepare(&gif), Err(Unfit::NotAPicture));
        }
    }

    #[test]
    fn anything_else_is_refused() {
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><script/></svg>";
        let png = encoded(&RgbaImage::new(8, 8), ImageFormat::Png);
        for bytes in [&svg[..], b"", b"MZ\x90", &png[..20]] {
            assert_eq!(prepare(bytes), Err(Unfit::NotAPicture));
            assert!(read(bytes).is_none());
        }
        // A few kilobytes that would take gigabytes when opened.
        let bomb = encoded(&RgbaImage::new(3_000, 3_000), ImageFormat::Png);
        assert!(bomb.len() < MAX_AVATAR_BYTES);
        assert!(read(&bomb).is_none());
        let gif = encoded(&RgbaImage::new(8, 8), ImageFormat::Gif);
        assert!(read(&gif).is_none(), "friends send only PNG and JPEG");
    }
}
