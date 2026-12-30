//! The dialog where a picture is cut.

mod common;

use aravan_ui::link::Command;
use common::{Desk, open_group};
use gpui_kit::TestAppContext;
use image::{Rgba, RgbaImage};

const RED: Rgba<u8> = Rgba([220, 30, 30, 255]);
const GREEN: Rgba<u8> = Rgba([30, 200, 30, 255]);
const BLUE: Rgba<u8> = Rgba([30, 30, 220, 255]);

/// Three squares side by side.
fn flag(folder: &std::path::Path) -> std::path::PathBuf {
    let photo = folder.join("флаг.png");
    let colour = |x, _| [RED, GREEN, BLUE][x as usize / 300];
    RgbaImage::from_fn(900, 300, colour).save(&photo).unwrap();
    photo
}

/// The dialog is open, and the middle of the flag is in the frame.
fn open_crop(cx: &mut TestAppContext) -> Desk<'_> {
    let mut desk = open_group(cx);
    desk.resize(1200., 1600.);
    desk.click("myself");
    desk.click_label("Как меня видят");
    desk.settle();
    let folder = tempfile::tempdir().unwrap();
    let file = flag(folder.path());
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
fn picture_goes_with_the_hand(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    let area = desk.see("crop").unwrap().bounds();
    // Farther than the picture goes, and out of the dialog.
    desk.pull(area.center(), 500.);
    desk.click("done");
    assert!(shows(&saved(&mut desk), [RED; 3]));
}

#[gpui_kit::test]
fn half_of_the_way_is_half_of_the_picture(cx: &mut TestAppContext) {
    let mut desk = open_crop(cx);
    let area = desk.see("crop").unwrap().bounds();
    let frame = f32::from(area.size.height) - 28.;
    desk.pull(area.center(), -frame / 2.);
    // The hand has let it go.
    desk.hover("done");
    desk.click("done");
    let picture = saved(&mut desk);
    assert!(is(&picture, [100, 128], GREEN));
    assert!(is(&picture, [156, 128], BLUE));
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
    let area = desk.see("crop").unwrap().bounds();
    let frame = f32::from(area.size.height) - 28.;
    // Now a quarter of the frame is red.
    desk.pull(area.center(), frame / 4.);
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
