//! How long a picture goes from the screen of one friend to the eyes of
//! another, without the network. The picture is drawn here, nothing on the
//! real screen is looked at.

use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use aravan_media::screen::{Look, Painter, Picture, Plan, Screens, Seen, Viewer};
use film::Film;

#[path = "common/film.rs"]
mod film;

const SECONDS: u32 = 5;

fn main() {
    let screens = Screens::system();
    let start = Instant::now();
    let codecs = screens.codecs();
    println!("can watch {codecs:?}, found out in {:?}", start.elapsed());
    for (look, fps, width, height) in [
        (Look::Smooth, 60, 1920, 1080),
        (Look::Smooth, 60, 2560, 1440),
        (Look::Smooth, 60, 3840, 2160),
        (Look::Smooth, 120, 1920, 1080),
        (Look::Smooth, 120, 2560, 1440),
        (Look::Smooth, 120, 3840, 2160),
        (Look::Sharp, 60, 2560, 1440),
    ] {
        let plan = Plan {
            look,
            lines: height,
            fps,
        };
        measure(&screens, plan, width, height);
    }
}

enum Heard {
    Shown(Picture),
    Ready,
}

fn measure(screens: &Screens, plan: Plan, width: u32, height: u32) {
    let film = Film::new(width, height);
    let first = Picture::from_bgra(width, height, &film.picture(0)).unwrap();
    let (tell, heard) = channel();
    let ready = |tell: Sender<Heard>| {
        move || {
            let _ = tell.send(Heard::Ready);
        }
    };
    let begin = Instant::now();
    let codecs = screens.codecs();
    let painter = Painter::new(screens, &codecs, plan, &first, begin, ready(tell.clone()));
    let mut painter = painter.unwrap();
    let viewer = Viewer::new(screens, painter.state().codec, ready(tell.clone()));
    let mut viewer = viewer.unwrap();
    let opened = begin.elapsed();

    let count = painter.state().fps * SECONDS;
    let screen = std::thread::spawn(move || {
        let pause = Duration::from_secs(SECONDS.into()) / count;
        let start = Instant::now();
        let mut converting = Duration::ZERO;
        for n in 0..count {
            let next = start + pause * n;
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            let bgra = film.picture(n);
            let now = Instant::now();
            let picture = Picture::from_bgra(width, height, &bgra);
            converting += now.elapsed();
            let _ = tell.send(Heard::Shown(picture.unwrap()));
        }
        converting.as_secs_f64() * 1e3 / f64::from(count)
    });
    let (mut sent, mut bytes, mut took) = (0, 0, vec![]);
    let mut waiting = None;
    while !screen.is_finished() {
        let now = Instant::now();
        let due = painter
            .due(now)
            .map(|due| due.saturating_duration_since(now));
        match heard.recv_timeout(due.unwrap_or(Duration::from_millis(100))) {
            Ok(Heard::Shown(picture)) => painter.show(picture, Instant::now()).unwrap(),
            _ => painter.work(Instant::now()).unwrap(),
        }
        loop {
            if waiting.is_none() {
                let shot = painter.next_shot(Instant::now());
                waiting = shot.map(|shot| shot.unwrap().0);
                let Some(shot) = &waiting else { break };
                sent += 1;
                bytes += shot.video.len();
            }
            waiting = waiting.and_then(|shot| viewer.take(shot).err());
            if waiting.is_some() {
                break;
            }
        }
        while let Some(picture) = viewer.next_picture() {
            let Seen { count, at, .. } = picture.unwrap();
            let now = Instant::now();
            painter.seen(count, now).unwrap();
            took.push(now.duration_since(begin).as_secs_f64() * 1e3 - f64::from(at));
        }
    }
    took.sort_by(f64::total_cmp);
    let state = painter.state();
    println!(
        "{width}x{height} {:?}: {}x{} at {} with {:?}{}, opened in {} ms, {count} pictures, \
         {sent} sent, {} seen, {:.0} ms on the way (99 of 100 in {:.0}), {:.1} Mbit/s, \
         colours {:.1} ms",
        plan.look,
        state.width,
        state.height,
        state.fps,
        state.codec,
        if state.is_hardware {
            " on the card"
        } else {
            ""
        },
        opened.as_millis(),
        took.len(),
        took[took.len() / 2],
        took[took.len() * 99 / 100],
        (bytes * 8) as f64 / 1e6 / f64::from(SECONDS),
        screen.join().unwrap(),
    );
}
