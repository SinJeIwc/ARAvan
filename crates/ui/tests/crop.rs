//! The dialog where a picture is cut.

mod common;

use aravan_ui::link::Command;
use common::{Desk, open_group};
use gpui_kit::{Pixels, Point, TestAppContext, point};
use image::{Rgba, RgbaImage};

const RED: Rgba<u8> = Rgba([220, 30, 30, 255]);
const GREEN: Rgba<u8> = Rgba([30, 200, 30, 255]);
const BLUE: Rgba<u8> = Rgba([30, 30, 220, 255]);
const WHITE: Rgba<u8> = Rgba([240, 240, 240, 255]);

/// Three squares side by side.
fn flag() -> RgbaImage {
    RgbaImage::from_fn(900, 300, |x, _| [RED, GREEN, BLUE][x as usize / 300])
}

/// Two above and two below. All of it is in the frame at first.
fn quarters() -> RgbaImage {
    let colours = [[RED, GREEN], [BLUE, WHITE]];
    RgbaImage::from_fn(400, 400, |x, y| colours[y as usize / 200][x as usize / 200])
}

/// The dialog is open, and the middle of the flag is in the frame.
fn open_crop(cx: &mut TestAppContext) -> Desk<'_> {
    open_with(cx, flag())
}

fn open_with(cx: &mut TestAppContext, picture: RgbaImage) -> Desk<'_> {
    let mut desk = open_group(cx);
    desk.resize(1200., 1600.);
    desk.click("myself");
    desk.click_label("Как меня видят");
    desk.settle();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("картинка.png");
    picture.save(&file).unwrap();
    desk.click("choose-picture");
    desk.cx.simulate_path_prompt_response(|_| Some(vec![file]));
    desk.settle();
    assert!(desk.see("crop").is_some());
    desk.orders();
    desk
}

/// What the friends get.
fn saved(desk: &mut Desk) -> RgbaImage {
    desk.settle();
    desk.click("save");
    let orders = desk.orders();
    let [Command::Avatar(Some(picture))] = &orders[..] else {
        panic!("not a picture");
    };
    image::load_from_memory(picture).unwrap().into_rgba8()
}

/// JPEG is not exact.
fn is(picture: &RgbaImage, [x, y]: [u32; 2], colour: Rgba<u8>) -> bool {
    let dot = picture.get_pixel(x, y);
    (0..3).all(|k| dot.0[k].abs_diff(colour.0[k]) < 40)
}

fn zoom(desk: &mut Desk) -> String {
    let label = desk.label("crop").unwrap();
    label.rsplit_once(", ").unwrap().1.into()
}

const ENDS: [[u32; 2]; 3] = [[12, 128], [128, 128], [243, 128]];

fn shows(picture: &RgbaImage, colours: [Rgba<u8>; 3]) -> bool {
    let mut both = ENDS.into_iter().zip(colours);
    both.all(|(place, colour)| is(picture, place, colour))
}

#[gpui_kit::test]
fn middle_is_taken_if_nothing_is_changed(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    desk.click("done");
    desk.settle();
    assert!(desk.see("crop").is_none());
    let picture = saved(&mut desk);
    assert_eq!(picture.dimensions(), (256, 256));
    assert!(shows(&picture, [GREEN; 3]));
}

#[gpui_kit::test]
fn frame_goes_with_the_hand(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    let area = desk.see("crop").unwrap().bounds();
    // Farther than the picture goes, and out of the dialog.
    desk.pull(area.center(), 500.);
    // The hand has let it go.
    desk.hover("done");
    desk.click("done");
    assert!(shows(&saved(&mut desk), [BLUE; 3]));
}

/// Where the middles of the four quarters are, and the right lower corner.
fn places(desk: &mut Desk) -> ([Point<Pixels>; 4], Point<Pixels>) {
    let area = desk.see("crop").unwrap().bounds();
    let side = area.size.width.min(area.size.height) - gpui_kit::px(28.);
    let at = |x: f32, y: f32| area.center() + point(side * x, side * y);
    let middles = [
        at(-0.25, -0.25),
        at(0.25, -0.25),
        at(-0.25, 0.25),
        at(0.25, 0.25),
    ];
    (middles, at(0.5, 0.5))
}

fn is_all(picture: &RgbaImage, colour: Rgba<u8>) -> bool {
    let places = [[12, 12], [243, 12], [128, 128], [12, 243], [243, 243]];
    places.into_iter().all(|place| is(picture, place, colour))
}

#[gpui_kit::test]
fn frame_is_pulled_by_its_corner(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, quarters());
    let ([first, second, ..], corner) = places(&mut desk);
    let middle = desk.see("crop").unwrap().bounds().center();
    desk.drag(corner, middle);
    assert_eq!(zoom(&mut desk), "×2,0");
    // The opposite corner has not moved, and now the frame goes to the right.
    desk.drag(first, second);
    desk.click("done");
    assert!(is_all(&saved(&mut desk), GREEN));
}

#[gpui_kit::test]
fn corner_can_be_pulled_back(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, quarters());
    let (_, corner) = places(&mut desk);
    let middle = desk.see("crop").unwrap().bounds().center();
    desk.drag(corner, middle);
    assert_eq!(zoom(&mut desk), "×2,0");
    // Farther than the picture goes.
    desk.drag(
        middle,
        corner + point(gpui_kit::px(300.), gpui_kit::px(300.)),
    );
    assert_eq!(zoom(&mut desk), "×1,0");
}

#[gpui_kit::test]
fn frame_comes_where_the_person_presses(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, quarters());
    let ([.., third, _], corner) = places(&mut desk);
    let middle = desk.see("crop").unwrap().bounds().center();
    desk.drag(corner, middle);
    desk.drag(third, third);
    desk.click("done");
    assert!(is_all(&saved(&mut desk), BLUE));
}

#[gpui_kit::test]
fn frame_that_has_come_is_in_the_hand(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, quarters());
    let ([_, second, third, _], corner) = places(&mut desk);
    let middle = desk.see("crop").unwrap().bounds().center();
    desk.drag(corner, middle);
    desk.drag(third, third);
    desk.drag(second + (third - second) * 0.1, second);
    desk.click("done");
    assert!(is_all(&saved(&mut desk), GREEN));
}

#[gpui_kit::test]
fn everything_can_be_put_back(cx: &mut TestAppContext) {
    let mut desk = open_with(cx, quarters());
    assert_eq!(desk.is_off("put-back"), Some(true));
    desk.click("turn");
    desk.click("nearer");
    desk.press("right");
    assert_eq!(zoom(&mut desk), "×1,2");
    desk.click("put-back");
    assert_eq!(zoom(&mut desk), "×1,0");
    assert_eq!(desk.is_off("put-back"), Some(true));
    desk.click("done");
    let picture = saved(&mut desk);
    assert!(is(&picture, [12, 12], RED), "it stands as it did");
    assert!(is(&picture, [243, 243], WHITE));
}

#[gpui_kit::test]
fn buttons_bring_it_nearer(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    assert_eq!(desk.is_off("farther"), Some(true));
    desk.click("nearer");
    desk.click("nearer");
    assert_eq!(zoom(&mut desk), "×1,4");
    desk.click("farther");
    assert_eq!(zoom(&mut desk), "×1,2");
    for _ in 0..12 {
        desk.click("nearer");
    }
    assert_eq!(zoom(&mut desk), "×5,0");
    assert_eq!(desk.is_off("nearer"), Some(true));
}

/// What friends will see stands beside.
#[gpui_kit::test]
fn sample_is_beside_the_picture(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    let (area, sample) = (desk.see("crop"), desk.see("crop-sample"));
    let (area, sample) = (area.unwrap().bounds(), sample.unwrap().bounds());
    assert!(sample.left() > area.right());
    desk.resize(720., 480.);
    let sample = desk.see("crop-sample").unwrap().bounds();
    assert!(sample.right() < gpui_kit::px(720.));
}

#[gpui_kit::test]
fn arrows_move_the_picture_and_enter_takes_it(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    for _ in 0..40 {
        desk.press("right");
    }
    desk.press("enter");
    desk.settle();
    assert!(desk.see("crop").is_none());
    assert!(shows(&saved(&mut desk), [BLUE; 3]));
}

#[gpui_kit::test]
fn wheel_brings_the_picture_nearer(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    // Now a quarter of the frame is red.
    for _ in 0..8 {
        desk.press("left");
    }
    for _ in 0..4 {
        desk.wheel("crop", 3.);
    }
    assert_eq!(zoom(&mut desk), "×2,1");
    desk.click("done");
    let picture = saved(&mut desk);
    assert!(is(&picture, [12, 128], GREEN), "the red has gone aside");

    desk.click("choose-picture");
    desk.cx.simulate_path_prompt_response(|_| None);
    desk.settle();
    assert!(desk.see("crop").is_none());
}

#[gpui_kit::test]
fn wheel_back_shows_everything_again(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    for lines in [3., 3., 3., -3., -3., -3., -3.] {
        desk.wheel("crop", lines);
    }
    assert_eq!(zoom(&mut desk), "×1,0");
    desk.press("+");
    assert_eq!(zoom(&mut desk), "×1,2");
    desk.press("-");
    assert_eq!(zoom(&mut desk), "×1,0");
}

#[gpui_kit::test]
fn lying_photo_is_put_upright(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    desk.click("turn");
    for _ in 0..12 {
        desk.press("up");
    }
    desk.click("done");
    let picture = saved(&mut desk);
    assert!(is(&picture, [128, 20], RED), "the left side is on top now");
    assert!(is(&picture, [128, 236], GREEN));
}

#[gpui_kit::test]
fn person_may_change_their_mind(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    desk.press("escape");
    desk.settle();
    assert!(desk.see("crop").is_none());
    assert!(desk.see("options").is_some());
    assert!(desk.see("save-bar").is_none());
    assert!(desk.see("crop-picture").is_none());
}

#[gpui_kit::test]
fn picture_can_be_cut_again_until_it_is_saved(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    for _ in 0..40 {
        desk.press("left");
    }
    desk.click("done");
    desk.settle();
    desk.click("crop-picture");
    desk.settle();
    // It begins where it was left.
    for _ in 0..17 {
        desk.press("right");
    }
    desk.click("done");
    desk.settle();
    let picture = saved(&mut desk);
    assert!(is(&picture, [60, 128], RED));
    assert!(is(&picture, [200, 128], GREEN));
    desk.settle();
    assert!(desk.see("crop-picture").is_none());
}
