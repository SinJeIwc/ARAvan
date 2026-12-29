//! From a screen to a picture on another computer, without the network.

#[path = "common/board.rs"]
mod board;
#[cfg(feature = "devices")]
#[path = "../examples/common/film.rs"]
mod film;

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use aravan_media::screen::*;
use board::{Board, number};
use kessel_video::fake::{EncoderFault, FakeConfig};

const LONG: Duration = Duration::from_secs(5);

/// Waits until it is there.
fn eventually<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(start.elapsed() < LONG, "no {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

struct Shown {
    board: Board,
    screens: Screens,
    capture: Capture,
    pictures: Receiver<Picture>,
    ended: Arc<AtomicUsize>,
}

fn show(board: Board, plan: Plan) -> Shown {
    let screens = Screens::over(Arc::new(board.clone()));
    let source = screens.list().unwrap().remove(0);
    let (out, pictures) = channel();
    let ended = Arc::new(AtomicUsize::new(0));
    let count = ended.clone();
    let out = move |picture| {
        let _ = out.send(picture);
    };
    let end = move || {
        count.fetch_add(1, SeqCst);
    };
    let capture = Capture::start(&screens, &source, plan, out, end).unwrap();
    Shown {
        board,
        screens,
        capture,
        pictures,
        ended,
    }
}

impl Shown {
    /// Waits until this number is shown.
    fn comes(&self, expected: u32) -> Picture {
        eventually("number", || {
            let picture = self.pictures.try_recv().ok()?;
            (number(&picture) == Some(expected)).then_some(picture)
        })
    }
}

#[test]
fn screens_and_windows_are_listed() {
    let screens = Screens::over(Arc::new(Board::new(640, 360)));
    let listed = screens.list().unwrap();
    let [board] = &listed[..] else {
        panic!("{listed:?}")
    };
    assert_eq!((&*board.title, board.is_window), ("Доска", true));
    assert_eq!(board.app.as_deref(), Some("draw.exe"));
    assert_eq!((board.width, board.height), (640, 360));
    assert!(Screens::none().list().unwrap().is_empty());
    assert_eq!(Screens::none().codecs(), []);
}

#[test]
fn screen_is_captured_only_while_somebody_watches() {
    let shown = show(Board::new(320, 180), Plan::default());
    shown.board.draw(1);
    std::thread::sleep(Duration::from_millis(100));
    assert!(shown.pictures.try_recv().is_err());
    shown.capture.set_watched(true);
    // Nothing moves on the screen, but the first viewer has to see something.
    let picture = shown.comes(1);
    assert_eq!((picture.width(), picture.height()), (320, 180));
    shown.board.draw(2);
    shown.comes(2);
    shown.capture.set_watched(false);
    eventually("rest", || (!shown.board.is_watched()).then_some(()));
    while shown.pictures.try_recv().is_ok() {}
    shown.board.draw(3);
    std::thread::sleep(Duration::from_millis(100));
    assert!(shown.pictures.try_recv().is_err());
    shown.capture.set_watched(true);
    shown.comes(3);
    let board = shown.board.clone();
    drop(shown);
    assert!(!board.is_watched());
}

#[test]
fn pictures_come_as_often_as_planned_and_the_last_one_always() {
    let plan = Plan {
        look: Look::Sharp,
        lines: 1080,
        fps: 60,
    };
    let shown = show(Board::new(320, 180), plan);
    shown.capture.set_watched(true);
    shown.comes(0);
    let start = Instant::now();
    let mut last = 0;
    while start.elapsed() < Duration::from_secs(1) {
        last += 1;
        shown.board.draw(last);
        std::thread::sleep(Duration::from_millis(3));
    }
    let count = shown.pictures.try_iter().count();
    assert!((20..=33).contains(&count), "{count}");
    shown.comes(last);
    // It is repeated a few times, so that the codec can make it better.
    let more = (0..2).map(|_| shown.pictures.recv_timeout(LONG).unwrap());
    assert!(more.into_iter().all(|more| number(&more) == Some(last)));
    std::thread::sleep(Duration::from_secs(4));
    while shown.pictures.try_recv().is_ok() {}
    std::thread::sleep(Duration::from_secs(1));
    assert!(shown.pictures.try_recv().is_err(), "still going on");

    // One viewer leaves, and at the same moment another one comes. They have
    // seen nothing yet, even if the screen stands still.
    shown.capture.set_watched(false);
    shown.capture.set_watched(true);
    shown.comes(last);
}

#[test]
fn large_screen_becomes_smaller() {
    let plan = Plan {
        lines: 360,
        ..Plan::default()
    };
    let shown = show(Board::new(1280, 720), plan);
    shown.capture.set_watched(true);
    let picture = shown.comes(0);
    assert_eq!((picture.width(), picture.height()), (640, 360));
    shown.board.resize(801, 401);
    let picture = eventually("another size", || {
        let picture = shown.pictures.try_recv().ok()?;
        (picture.width() != 640).then_some(picture)
    });
    assert_eq!((picture.width(), picture.height()), (678, 338));
}

#[test]
fn closed_window_ends_it() {
    for is_watched in [true, false] {
        let shown = show(Board::new(320, 180), Plan::default());
        shown.capture.set_watched(is_watched);
        if is_watched {
            shown.comes(0);
        }
        assert_eq!(shown.ended.load(SeqCst), 0);
        shown.board.close();
        eventually("end", || (shown.ended.load(SeqCst) == 1).then_some(()));
        let gone = shown.screens.list().unwrap();
        assert!(gone.is_empty());
        shown.capture.set_watched(!is_watched);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(shown.ended.load(SeqCst), 1);
    }
    let board = Board::new(320, 180);
    let screens = Screens::over(Arc::new(board.clone()));
    let source = screens.list().unwrap().remove(0);
    board.close();
    let started = Capture::start(&screens, &source, Plan::default(), |_| (), || ());
    assert_eq!(started.err(), Some(ScreenError::Gone));
}

/// One viewer and the network to them.
struct Way {
    painter: Painter,
    viewer: Viewer,
    now: Instant,
    shots: Vec<Shot>,
    seen: Option<Picture>,
    /// How often the encoder has called.
    woken: Arc<AtomicUsize>,
    heard: usize,
}

impl Way {
    fn new(board: Board, plan: Plan, first: &Picture) -> Way {
        let screens = Screens::over(Arc::new(board));
        let now = Instant::now();
        let codecs = screens.codecs();
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        let wake = move || {
            count.fetch_add(1, SeqCst);
        };
        let painter = Painter::new(&screens, &codecs, plan, first, now, wake).unwrap();
        let viewer = Viewer::new(&screens, painter.state().codec, || ()).unwrap();
        Way {
            painter,
            viewer,
            now,
            shots: vec![],
            seen: None,
            woken,
            heard: 0,
        }
    }

    /// The next shot, as it goes to the network. Waits until it is time.
    fn shot(&mut self) -> Shot {
        if let Some(due) = self.painter.due(self.now) {
            self.now = self.now.max(due);
            self.painter.work(self.now).unwrap();
        }
        let shot = eventually("shot", || self.painter.next_shot(self.now));
        shot.unwrap().0
    }

    fn view(&mut self, shot: Shot) -> Result<Seen, Broken> {
        self.viewer.take(shot).unwrap();
        eventually("picture", || self.viewer.next_picture())
    }

    /// Shows it and waits until it is seen, `late` after it was sent.
    fn show(&mut self, picture: &Picture, late: Duration) -> Option<Picture> {
        self.painter.show(picture.clone(), self.now).unwrap();
        if self.painter.due(self.now).is_some_and(|due| due > self.now) {
            return None;
        }
        let shot = self.shot();
        self.shots.push(shot.clone());
        let Seen { count, picture, .. } = self.view(shot).unwrap();
        self.now += late;
        self.painter.seen(count, self.now).unwrap();
        self.seen = Some(picture.clone());
        Some(picture)
    }
}

fn drawn(width: u32, height: u32, code: u32) -> Picture {
    let frame = kessel_video::fake::pattern_frame(width, height, code, 0).unwrap();
    let frame = kessel_video::convert(&frame, width, height, kessel_video::PixelFormat::Bgra);
    let frame = frame.unwrap();
    Picture::from_bgra(width, height, &frame.planes().unwrap().data).unwrap()
}

#[test]
fn viewer_sees_what_was_shown() {
    let first = drawn(640, 360, 0);
    let mut way = Way::new(Board::new(640, 360), Plan::default(), &first);
    for n in 0..30 {
        let picture = way.show(&drawn(640, 360, n), Duration::from_millis(20));
        let picture = picture.unwrap();
        assert_eq!((picture.width(), picture.height()), (640, 360));
        assert_eq!(number(&picture), Some(n));
    }
    // Only the first one is whole, because nothing gets lost.
    let whole: Vec<_> = way.shots.iter().map(|shot| shot.is_whole).collect();
    assert_eq!((whole[0], whole[1..].contains(&true)), (true, false));
    let times: Vec<_> = way.shots.iter().map(|shot| shot.at).collect();
    assert!(times.is_sorted());
    assert!((500..=700).contains(&(times[29] - times[0])), "{times:?}");
    let state = way.painter.state();
    assert_eq!((state.width, state.height, state.fps), (640, 360, 60));
    // Another window size makes a new beginning.
    let picture = way.show(&drawn(320, 180, 77), Duration::from_millis(20));
    assert_eq!(
        picture.map(|p| (p.width(), number(&p))),
        Some((320, Some(77)))
    );
}

#[test]
fn slow_network_makes_the_picture_smaller() {
    let picture = drawn(1280, 720, 5);
    let mut way = Way::new(Board::new(1280, 720), Plan::default(), &picture);
    let before = way.painter.state();
    // Half a megabit goes through, and the rest has to wait.
    let (mut coming, mut free_at) = (VecDeque::new(), way.now);
    for _ in 0..600 {
        way.now += Duration::from_millis(17);
        way.painter.show(picture.clone(), way.now).unwrap();
        std::thread::sleep(Duration::from_millis(1));
        while let Some(shot) = way.painter.next_shot(way.now) {
            let (shot, _) = shot.unwrap();
            let takes = shot.video.len() as f64 * 8.0 / 500_000.0;
            free_at = free_at.max(way.now) + Duration::from_secs_f64(takes);
            coming.push_back((free_at, shot));
        }
        while coming.front().is_some_and(|(at, _)| *at <= way.now) {
            let (_, shot) = coming.pop_front().unwrap();
            let Seen { count, picture, .. } = way.view(shot).unwrap();
            way.painter.seen(count, way.now).unwrap();
            way.seen = Some(picture);
        }
    }
    let after = way.painter.state();
    assert!(after.rate < before.rate, "{after:?}");
    assert!(after.width < before.width, "{after:?}");
    assert_eq!(way.seen.as_ref().map(Picture::width), Some(after.width));
    assert_eq!(number(&way.seen.unwrap()), Some(5));
}

const FAST: Plan = Plan {
    look: Look::Smooth,
    lines: 1440,
    fps: 120,
};

impl Way {
    /// A new picture every time, and a network that does not hold anything up.
    /// Returns how many have come.
    fn play(&mut self, seconds: u32) -> usize {
        let mut come = 0;
        for n in 0..seconds * 120 {
            self.now += Duration::from_micros(8_334);
            self.painter.show(drawn(320, 180, n), self.now).unwrap();
            self.wait_for_the_encoder();
            while let Some(shot) = self.painter.next_shot(self.now) {
                let Seen { count, .. } = self.view(shot.unwrap().0).unwrap();
                self.painter.seen(count, self.now).unwrap();
                come += 1;
            }
        }
        come
    }

    /// If it has taken the picture. The computer may be busy with other tests.
    fn wait_for_the_encoder(&mut self) {
        let start = Instant::now();
        while self.painter.due(self.now).is_none()
            && self.woken.load(SeqCst) == self.heard
            && start.elapsed() < Duration::from_millis(200)
        {
            std::thread::sleep(Duration::from_micros(200));
        }
        self.heard = self.woken.load(SeqCst);
    }
}

#[test]
fn twice_as_many_pictures_come_if_asked() {
    let mut way = Way::new(Board::new(320, 180), FAST, &drawn(320, 180, 0));
    assert_eq!(way.painter.state().fps, 120);
    let come = way.play(3);
    assert!(come > 300, "{come}");
    assert_eq!(way.painter.state().fps, 120);
}

/// A game may need the graphics card more. To and fro would be worse than
/// fewer pictures, so there is no way back until the end of the show.
#[test]
fn encoder_that_cannot_keep_up_gets_sixty() {
    let mut slow = FakeConfig::default();
    // It takes every second one, for four seconds.
    slow.encoder_faults = (0..480).map(|n| (n * 2, EncoderFault::Busy)).collect();
    let mut way = Way::new(Board::with(320, 180, slow), FAST, &drawn(320, 180, 0));
    way.play(1);
    assert_eq!(way.painter.state().fps, 120, "that may pass");
    way.play(2);
    assert_eq!(way.painter.state().fps, 60);
    way.play(6);
    assert_eq!(way.painter.state().fps, 60);
}

/// The encoder is busy only once, but with the last picture before the viewer
/// says nothing for a second.
#[test]
fn silence_of_the_viewer_is_not_the_fault_of_the_encoder() {
    // Returns how many have come before the end of the silence.
    let play = |refused: Option<u64>| {
        let mut busy = FakeConfig::default();
        busy.encoder_faults = refused
            .map(|n| (n, EncoderFault::Busy))
            .into_iter()
            .collect();
        let mut way = Way::new(Board::with(320, 180, busy), FAST, &drawn(320, 180, 0));
        let mut come = way.play(1) as u64;
        let (mut late, mut is_going) = (0, true);
        for n in 0..120 {
            way.now += Duration::from_micros(8_334);
            way.painter.show(drawn(320, 180, n), way.now).unwrap();
            if is_going {
                way.wait_for_the_encoder();
            }
            is_going = false;
            while let Some(shot) = way.painter.next_shot(way.now) {
                late = way.view(shot.unwrap().0).unwrap().count;
                come += 1;
                is_going = true;
            }
        }
        way.painter.seen(late, way.now).unwrap();
        way.play(2);
        assert_eq!(way.painter.state().fps, 120, "{refused:?}");
        come
    };
    let last = play(None);
    play(Some(last));
}

/// The better codec with fewer pictures is still the better one.
#[test]
fn card_that_refuses_is_asked_for_sixty() {
    let board = Board::new(320, 180);
    board.card_makes_at_most(60);
    let mut way = Way::new(board, FAST, &drawn(320, 180, 0));
    let state = way.painter.state();
    assert_eq!((state.codec, state.fps), (Codec::H264, 60));
    // Another size does not bring them back.
    way.show(&drawn(640, 360, 1), Duration::from_millis(20));
    assert!(way.painter.state().fps <= 60);
}

#[test]
fn skipped_picture_is_sent_as_soon_as_it_can() {
    let mut way = Way::new(Board::new(320, 180), Plan::default(), &drawn(320, 180, 0));
    let mut sent = 0;
    // Nobody answers.
    for n in 0..100 {
        way.now += Duration::from_millis(17);
        way.painter.show(drawn(320, 180, n), way.now).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        while let Some(shot) = way.painter.next_shot(way.now) {
            shot.unwrap();
            sent += 1;
        }
    }
    assert!((3..60).contains(&sent), "{sent}");
    assert_eq!(way.painter.due(way.now), None, "time does not help");
    way.painter.seen(sent, way.now).unwrap();
    let last = way.shot();
    let broken = way.view(last);
    assert_eq!(broken.err(), Some(Broken), "it is not a whole one");
    way.painter.repair(way.now).unwrap();
    let last = way.shot();
    assert!(last.is_whole);
    assert_eq!(number(&way.view(last).unwrap().picture), Some(99));
}

/// With more, the voices have to wait behind the picture. Without our change in
/// `vendor/kessel-video`, the card of NVIDIA makes twice as much for several
/// seconds.
#[cfg(feature = "devices")]
#[test]
#[ignore = "needs a graphics card"]
fn real_encoder_makes_as_much_as_it_is_told() {
    use kessel_video::{
        CodecConfig, EncodeOptions, EncoderConfig, PixelFormat, Planes, Rates, SystemConfig,
        VideoFrame,
    };
    const SIZE: (u32, u32) = (2560, 1440);
    const MEGABITS: [u32; 3] = [4, 12, 6];
    let film = film::Film::new(SIZE.0, SIZE.1);
    let codecs = kessel_video::system(SystemConfig::default()).unwrap();
    let codec = CodecConfig::H264 {
        profile: kessel_video::H264Profile::ConstrainedHigh,
        level: kessel_video::H264Level::for_size(SIZE.0, SIZE.1, 60),
    };
    let mut config = EncoderConfig::new(codec, SIZE.0, SIZE.1, 60, MEGABITS[0] * 1_000_000);
    config.content = kessel_video::ContentHint::Screen;
    let mut encoder = codecs.encoder(config, Arc::new(|| ())).unwrap();
    let start = Instant::now();
    let mut made = [0.0; MEGABITS.len()];
    for n in 0..120 * MEGABITS.len() as u32 {
        let part = n as usize / 120;
        if n % 120 == 0 {
            let rates = Rates::new(MEGABITS[part] * 1_000_000, 60);
            encoder.set_rates(rates).unwrap();
        }
        let planes = Planes::tight(PixelFormat::Bgra, SIZE.0, SIZE.1, film.picture(n));
        let time = u64::from(n) * 16_667 + 1;
        let frame = VideoFrame::from_planes(planes.unwrap(), SIZE.0, SIZE.1, time).unwrap();
        let frame = codecs.convert(&frame, SIZE.0, SIZE.1, PixelFormat::Nv12);
        let due = start + Duration::from_micros(time);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        // It may be open for another rate right now, which takes a moment.
        let _ = encoder.submit(&frame.unwrap(), EncodeOptions::default());
        while let Some(shot) = encoder.poll() {
            let bytes = shot.unwrap().data.len();
            // It has a second to get used to it.
            made[part] += if n % 120 < 60 {
                0.0
            } else {
                bytes as f64 * 8.0 / 1e6
            };
        }
    }
    for (made, told) in made.iter().zip(MEGABITS) {
        let share = made / f64::from(told);
        assert!(
            (0.75..1.25).contains(&share),
            "{made} Mbit instead of {told}"
        );
    }
}

/// Nothing of what it sees is kept.
#[cfg(feature = "devices")]
#[test]
#[ignore = "looks at the real screen"]
fn real_screen_goes_through_the_real_codecs() {
    let screens = Screens::system();
    assert!(screens.codecs().contains(&Codec::H264));
    let all = screens.list().unwrap();
    let screen = all.iter().find(|source| !source.is_window).unwrap();
    let (out, pictures) = channel();
    let show = move |picture| drop(out.send(picture));
    let capture = Capture::start(&screens, screen, Plan::default(), show, || ()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(pictures.try_recv().is_err());
    capture.set_watched(true);
    let first = pictures.recv_timeout(LONG).unwrap();
    let now = Instant::now();
    let codecs = screens.codecs();
    let painter = Painter::new(&screens, &codecs, Plan::default(), &first, now, || ());
    let mut painter = painter.unwrap();
    let mut viewer = Viewer::new(&screens, painter.state().codec, || ()).unwrap();
    painter.show(first.clone(), now).unwrap();
    let seen = eventually("picture", || {
        if let Ok(picture) = pictures.try_recv() {
            painter.show(picture, Instant::now()).unwrap();
        }
        if let Some(shot) = painter.next_shot(Instant::now()) {
            viewer.take(shot.unwrap().0).unwrap();
        }
        viewer.next_picture().map(Result::unwrap)
    });
    let size = |picture: &Picture| (picture.width(), picture.height());
    assert_eq!(size(&seen.picture), size(&first));
    // The same picture, only a bit worse.
    let (sent, came) = (first.to_bgra(), seen.picture.to_bgra());
    let apart = sent
        .iter()
        .zip(&came)
        .map(|(a, b)| u64::from(a.abs_diff(*b)));
    let apart = apart.sum::<u64>() / sent.len() as u64;
    assert!(apart < 12, "{apart}");
}

#[test]
fn garbage_is_only_a_broken_picture() {
    let first = drawn(320, 180, 1);
    let mut way = Way::new(Board::new(320, 180), Plan::default(), &first);
    way.show(&first, Duration::ZERO);
    for _ in 0..2 {
        let garbage = Shot {
            is_whole: true,
            at: 5,
            video: vec![0, 0, 0, 1, 0x65, 1, 2, 3],
        };
        assert_eq!(way.view(garbage).err(), Some(Broken));
    }
    way.painter.repair(way.now).unwrap();
    let whole = way.shot();
    assert_eq!(number(&way.view(whole).unwrap().picture), Some(1));
}

#[test]
fn busy_encoder_loses_nothing_and_a_dead_one_says_so() {
    let mut faults = FakeConfig::default();
    faults.encoder_faults = vec![(2, EncoderFault::Busy), (4, EncoderFault::SessionLost)];
    let first = drawn(320, 180, 1);
    let mut way = Way::new(Board::with(320, 180, faults), Plan::default(), &first);
    way.show(&first, Duration::from_millis(20));
    // The first one was large.
    way.now += Duration::from_secs(1);
    way.painter.show(drawn(320, 180, 2), way.now).unwrap();
    // Not at once, or the computer would do nothing else than ask.
    assert!(way.painter.due(way.now).is_some_and(|due| due > way.now));
    way.now += Duration::from_millis(20);
    way.painter.work(way.now).unwrap();
    let shot = way.shot();
    assert_eq!(number(&way.view(shot).unwrap().picture), Some(2));
    way.now += Duration::from_millis(20);
    let died = eventually("end", || {
        let showed = way.painter.show(drawn(320, 180, 3), way.now);
        showed
            .and_then(|()| way.painter.next_shot(way.now).transpose())
            .err()
    });
    assert!(matches!(died, ScreenError::Broken(_)));
}

/// The graphics card of the viewer hangs for a second. They say nothing until
/// then, and then that the picture is broken.
#[test]
fn viewer_who_was_silent_gets_a_whole_picture() {
    let mut way = Way::new(Board::new(320, 180), Plan::default(), &drawn(320, 180, 0));
    for n in 0..30 {
        way.show(&drawn(320, 180, n), Duration::from_millis(20));
    }
    // A film goes on for a second, and nothing is seen.
    for n in 30..90 {
        way.now += Duration::from_millis(17);
        way.painter.show(drawn(320, 180, n), way.now).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        while let Some(shot) = way.painter.next_shot(way.now) {
            shot.unwrap();
        }
    }
    assert!(way.painter.due(way.now).is_none());
    way.painter.repair(way.now).unwrap();
    assert!(way.shot().is_whole);
}
