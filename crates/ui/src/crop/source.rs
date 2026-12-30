//! A picture that is being cut.

use std::sync::Arc;

use gpui_kit::RenderImage;
use image::imageops::{FilterType, crop_imm, resize, rotate90, thumbnail};
use image::{Frame, ImageBuffer, Rgba, RgbaImage};

use super::cut::Cut;
use crate::look::face::{Unfit, blue_first, open};

/// Enough for the picture to be cut sharp, and little enough to turn it at once.
const LARGEST: u32 = 2048;
const SMALLEST: u32 = 32;

/// All sizes that it is shown at. The video card reads only four dots of a
/// picture for each one on the screen, so what is seen small has to be small.
#[derive(Clone)]
pub struct Source {
    /// The first is the whole one, each next is half as large.
    sizes: Vec<Arc<RenderImage>>,
    /// Nothing but its colours.
    haze: Arc<RenderImage>,
}

impl Source {
    pub fn open(file: &[u8]) -> Result<Source, Unfit> {
        let mut picture = open(file)?;
        if picture.width().max(picture.height()) > LARGEST {
            picture = picture.resize(LARGEST, LARGEST, FilterType::CatmullRom);
        }
        Ok(Source::new(blue_first(picture.into_rgba8())))
    }

    /// Of one that is on the screen already.
    pub fn of(image: &RenderImage) -> Option<Source> {
        let [width, height] = size_of(image);
        let picture = RgbaImage::from_raw(width, height, image.as_bytes(0)?.to_vec())?;
        Some(Source::new(picture))
    }

    fn new(picture: RgbaImage) -> Source {
        let mut all = vec![picture];
        while let Some(last) = all.last()
            && last.width().max(last.height()) / 2 >= SMALLEST
        {
            let half = |side: u32| (side / 2).max(1);
            all.push(thumbnail(last, half(last.width()), half(last.height())));
        }
        let colours = resize(&all[all.len() - 1], 6, 6, FilterType::Triangle);
        let haze = resize(&colours, 96, 96, FilterType::CatmullRom);
        let shown = |picture| Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(picture)]));
        Source {
            sizes: all.into_iter().map(shown).collect(),
            haze: shown(haze),
        }
    }

    pub fn haze(&self) -> Arc<RenderImage> {
        self.haze.clone()
    }

    pub fn size(&self) -> [u32; 2] {
        size_of(&self.sizes[0])
    }

    /// How many times wider than high.
    pub fn shape(&self) -> f32 {
        let [width, height] = self.size();
        width as f32 / height as f32
    }

    /// The smallest one that is not smaller than `wide` pixels.
    pub fn at(&self, wide: f32) -> Arc<RenderImage> {
        let enough = |image: &&Arc<RenderImage>| size_of(image)[0] as f32 >= wide;
        let found = self.sizes.iter().rev().find(enough);
        found.unwrap_or(&self.sizes[0]).clone()
    }

    /// All that the video card may have.
    pub fn images(self) -> impl Iterator<Item = Arc<RenderImage>> {
        self.sizes.into_iter().chain([self.haze])
    }

    /// By a quarter to the right.
    pub fn turned(&self) -> Source {
        match self.whole() {
            Some(whole) => Source::new(rotate90(&whole)),
            None => self.clone(),
        }
    }

    /// What is inside a frame of this shape, so many pixels wide.
    pub fn cut(&self, cut: &Cut, frame: f32, wide: u32) -> Option<RgbaImage> {
        let ([left, top], [width, height]) = cut.pixels(self.size(), frame);
        let whole = self.whole()?;
        let inside = crop_imm(&whole, left, top, width, height);
        let high = ((wide as f32 / frame).round() as u32).max(1);
        let picture = resize(&*inside, wide, high, FilterType::CatmullRom);
        // Twice is as if never.
        Some(blue_first(picture))
    }

    fn whole(&self) -> Option<ImageBuffer<Rgba<u8>, &[u8]>> {
        let [width, height] = self.size();
        ImageBuffer::from_raw(width, height, self.sizes[0].as_bytes(0)?)
    }
}

fn size_of(image: &RenderImage) -> [u32; 2] {
    let size = image.size(0);
    [size.width.0, size.height.0].map(|side| side.max(1) as u32)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::ImageFormat;

    use super::super::cut::Shapes;
    use super::*;

    const RED: Rgba<u8> = Rgba([220, 30, 30, 255]);
    const BLUE: Rgba<u8> = Rgba([30, 30, 220, 255]);

    /// Red on the left and blue on the right.
    fn flag(width: u32, height: u32) -> Source {
        let picture =
            RgbaImage::from_fn(width, height, |x, _| if x < width / 2 { RED } else { BLUE });
        let mut file = Cursor::new(vec![]);
        picture.write_to(&mut file, ImageFormat::Png).unwrap();
        Source::open(&file.into_inner()).unwrap()
    }

    #[test]
    fn cut_picture_has_what_is_in_the_frame() {
        let source = flag(400, 300);
        let whole = source.cut(&Cut::whole(), 1., 256).unwrap();
        assert_eq!(whole.dimensions(), (256, 256));
        let ends = [whole.get_pixel(5, 128), whole.get_pixel(250, 128)];
        assert_eq!(ends, [&RED, &BLUE]);

        let shapes = Shapes {
            picture: source.shape(),
            frame: 1.,
        };
        let left = Cut::whole().zoomed(3., [-0.5, 0.], shapes);
        let left = source.cut(&left, 1., 256).unwrap();
        assert!(left.pixels().all(|dot| *dot == RED));
    }

    #[test]
    fn turned_picture_stands_on_its_side() {
        let turned = flag(400, 300).turned();
        assert_eq!(turned.size(), [300, 400]);
        let turned = turned.cut(&Cut::whole(), 0.75, 300).unwrap();
        assert_eq!(turned.get_pixel(150, 5), &RED, "the left side is on top");
        assert_eq!(turned.get_pixel(150, 395), &BLUE);
    }

    #[test]
    fn large_picture_is_shown_at_the_size_of_its_place() {
        let source = flag(3000, 1500);
        assert_eq!(source.size(), [2048, 1024]);
        let wide = |wide| size_of(&source.at(wide))[0];
        assert_eq!([wide(9_000.), wide(2_048.)], [2048; 2]);
        assert_eq!(
            [wide(1_100.), wide(1_024.), wide(1_000.)],
            [2048, 1024, 1024]
        );
        assert_eq!([wide(300.), wide(50.), wide(10.)], [512, 64, 32]);
        assert_eq!(size_of(&flag(8, 8).at(400.)), [8, 8]);
    }
}
